//! `split` in git: the changes of the files on disk against `HEAD`, divided between new
//! commits on `HEAD` (spec §7.5.6, `DESIGN.md` §I8). The files stay as they are. In the
//! index, each path that the commits change takes its entry in the last commit.

use std::collections::BTreeSet;

use camino::{Utf8Path, Utf8PathBuf};
use gix::object::tree::EntryKind;
use vcs::VcsError;
use vcs::split::{
    BINARY_REASON, ChangeKind, Held, Item, Placement, RangePair, Split, SplitError, SplitRequest,
    SplitState, TOO_MANY_LINES_REASON, choose, describe, has_too_many_lines, is_binary, text_with,
};

use crate::select::{Changes, Skipped, Version, committed, held, utf8};
use crate::{GitRepository, HEAD, backend, change_info, commit_id, git_path};

/// The characters of a listing's state that the report and a refusal show, and the fewest
/// that `listed_at` names it by.
pub const SHORT_ID: usize = 8;

/// git's setting that signs each commit; triad cannot sign.
const SIGNING_KEY: &str = "commit.gpgSign";

/// A refusal of `split` in git, or a write that stopped in part.
#[derive(Debug, thiserror::Error)]
pub enum GitSplitError {
    /// An option that only jj has the data for (spec §1.2).
    #[error("{0} needs a jj repository")]
    NeedsJj(&'static str),
    /// A git command that stopped before it finished: `merge`, `rebase`, `cherry-pick`,
    /// `revert`, `bisect` or `am`.
    #[error("git {0} has not finished; finish it or abort it first")]
    InProgress(&'static str),
    #[error("the index holds conflicts; resolve them first")]
    Conflicted,
    /// A write after the files or `HEAD` changed: the change numbers may name other changes.
    #[error("the working copy changed since listing {0}; list the changes again")]
    Moved(String),
    #[error("commit.gpgsign is on, and triad cannot sign commits")]
    Signing,
    /// git takes the author and committer of a commit from `user.name` and `user.email`.
    #[error("user.name and user.email are not set; git needs them to commit")]
    NoIdentity,
    /// A write that would replace an index entry whose bytes are neither in `HEAD` nor on
    /// disk.
    #[error("{0} has a staged change that is not on disk; stage or unstage it first")]
    StagedOnly(Utf8PathBuf),
    /// The index was not written after `HEAD` moved to `commit`, and `HEAD` did not go back.
    /// The commits of the split stay on the branch, and the index is as it was before them.
    #[error(
        "HEAD moved to commit {commit}, but the index was not written: {index}; HEAD could not \
         go back: {restore}"
    )]
    HeadNotRestored {
        /// The last commit of the split, in full.
        commit: String,
        #[source]
        index: Box<VcsError>,
        restore: Box<VcsError>,
    },
}

/// One side of a changed path: its tree entry kind and object; none where the path has no
/// entry.
type Value = Option<(EntryKind, gix::ObjectId)>;

/// One changed path and what it takes to write any subset of its changes.
struct PathChange {
    path: Utf8PathBuf,
    before: Value,
    after: Value,
    /// For a file that holds text in `HEAD` and on disk, or that a deletion empties: the
    /// text in `HEAD` and on disk.
    text: Option<[Vec<u8>; 2]>,
}

/// The changed paths, their changes, and the paths skipped with the reason.
type Listing = (Vec<PathChange>, Vec<Item>, Vec<(Utf8PathBuf, String)>);

impl GitRepository {
    /// List the changes of the files on disk against `HEAD`, under `request.paths` when it
    /// names any: the files git tracks and the untracked files it does not ignore. With
    /// `request.apply`, write each `request.commits` entry as a commit on `HEAD`, each on the
    /// one before, holding the changes `request.to` and `request.lines` send to it and to
    /// the commits before it. `HEAD` and its branch move to the last commit. In the index, each
    /// path that the commits change takes its entry in the last commit, and each other entry
    /// stays. The files on disk stay.
    ///
    /// The listing writes the files on disk into the object store, as `git stash create`
    /// does, and a commit of them on `HEAD` that no reference names. Its ID is the state
    /// that `request.listed_at` names, in full or by its first [`SHORT_ID`] characters or
    /// more: the same files on the same `HEAD` give the same ID.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`GitSplitError::NeedsJj`] for `request.rev` or
    /// [`Placement::Parallel`], [`GitSplitError::InProgress`] or
    /// [`GitSplitError::Conflicted`] for a repository in the middle of an operation,
    /// [`GitSplitError::Moved`] when the files or `HEAD` moved past `request.listed_at`,
    /// [`GitSplitError::Signing`] for a write that git would sign,
    /// [`GitSplitError::NoIdentity`] for a write without `user.name` and `user.email`,
    /// [`GitSplitError::StagedOnly`] for a write that would drop staged bytes that are neither
    /// in `HEAD` nor on disk, [`GitSplitError::HeadNotRestored`] for a write that moved `HEAD`
    /// and then could not write the index nor move `HEAD` back, and a [`SplitError`] for
    /// a choice that names nothing; and the errors of the reads and writes.
    pub fn split(&mut self, request: &SplitRequest<'_>) -> Result<Split, VcsError> {
        let refuse = |error| backend("splitting the working copy")(error);
        if request.rev.is_some() {
            return Err(refuse(GitSplitError::NeedsJj("split -r")));
        }
        if request.placement == Placement::Parallel {
            return Err(refuse(GitSplitError::NeedsJj("split --parallel")));
        }
        // The turn comes before the reads, so the choice is checked against what they find.
        let _turn = (self.write_queue.as_ref())
            .filter(|_| request.apply)
            .map(|queue| queue.wait(self.root.as_std_path()));
        if let Some(state) = self.repo.state() {
            return Err(refuse(GitSplitError::InProgress(operation_name(&state))));
        }
        // One read of `HEAD` gives the tree of the changes and the parent of the commits, so
        // `move_head` refuses a `HEAD` that moved since.
        let head = self.head_commit()?;
        let head_id = head.as_ref().map(|commit| commit.id);
        let head_tree = head_id.map(|id| self.tree_of(id)).transpose()?;
        let changes = self.working_changes(head_tree, request.paths)?;
        if changes.index().entries().iter().any(|entry| entry.stage_raw() != 0) {
            return Err(refuse(GitSplitError::Conflicted));
        }
        let (paths, mut items, skipped) = self.split_changes(&changes)?;
        let base = changes.head().map_or_else(|| self.repo.empty_tree().id, |tree| tree.id);
        let source = self.snapshot(base, head_id, &paths)?;
        let operation = source.to_string();
        // The listing prints the first `SHORT_ID` characters; fewer could name another state.
        if let Some(listed) = request.listed_at
            && (listed.len() < SHORT_ID || !operation.starts_with(listed))
        {
            let short = listed.chars().take(SHORT_ID).collect();
            return Err(refuse(GitSplitError::Moved(short)));
        }
        choose(&mut items, request).map_err(backend("choosing the changes"))?;
        let mut written = Vec::new();
        if request.apply {
            if self.repo.config_snapshot().boolean(SIGNING_KEY).unwrap_or(false) {
                return Err(refuse(GitSplitError::Signing));
            }
            let identity = [self.repo.author(), self.repo.committer()];
            if !identity.iter().all(|found| found.as_ref().is_some_and(Result::is_ok)) {
                return Err(refuse(GitSplitError::NoIdentity));
            }
            // The index lock comes first, so a locked index refuses before `HEAD` moves.
            let lock = self.lock_index()?;
            let trees = self.split_trees(base, &paths, &items, request.commits.len())?;
            // The index is written before any commit and before `HEAD` moves. Only its
            // rename comes after.
            let filled = match trees.last() {
                Some(last) => {
                    Some(self.fill_index([base, self.tree_of(source)?.id, *last], &paths, lock)?)
                }
                None => None,
            };
            written = self.write_commits(head_id, request.commits, trees)?;
            if let (Some(last), Some(message), Some(filled)) =
                (written.last(), request.commits.last(), filled)
            {
                self.move_head(head_id, *last, message)?;
                if let Err(error) = crate::install_index(filled) {
                    return Err(self.undo_move(*last, head_id, error));
                }
            }
        }
        let listed = describe(&items, request, &|index| {
            let change = &paths[index];
            (change.path.clone(), change.text.as_ref().map(|[l, r]| [&l[..], &r[..]]))
        });
        let parents = head.as_ref().map(change_info).transpose()?.into_iter().collect();
        let (commits, messages) = written
            .iter()
            .map(|id| {
                let commit = self.repo.find_commit(*id).map_err(backend("reading a commit"))?;
                let message =
                    commit.message_raw().map_err(backend("reading a commit's message"))?;
                Ok((change_info(&commit)?, message.to_string()))
            })
            .collect::<Result<(Vec<_>, Vec<_>), VcsError>>()?;
        let snapshot = self.repo.find_commit(source).map_err(backend("reading the snapshot"))?;
        Ok(Split {
            repo: vcs::RepoKind::Git,
            listing: operation.chars().take(SHORT_ID).collect(),
            operation,
            source: change_info(&snapshot)?,
            source_id: commit_id(&source),
            working_copy: true,
            divergence: None,
            parents,
            has_children: false,
            changes: listed,
            skipped,
            commits,
            messages,
            written_source: None,
            relist: None,
            state: SplitState::of(request.apply, false),
        })
    }

    /// Each changed path of `changes` with its items, writing the files on disk into the
    /// object store; and the paths that cannot be split.
    fn split_changes(&self, changes: &Changes<'_>) -> Result<Listing, VcsError> {
        let mut paths = Vec::new();
        let mut items = Vec::new();
        let mut skipped = Vec::new();
        for path in changes.paths() {
            let before = changes.stored(committed(changes.head(), path)?)?;
            let after = changes.cleaned(path, held(changes.index(), path))?;
            let (before, after) = match (before, after) {
                (Ok(before), Ok(after)) => (before, after),
                (Err(reason), _) | (_, Err(reason)) => {
                    skipped.push((path.clone(), skipped_reason(reason).to_owned()));
                    continue;
                }
            };
            let values = [self.value(&before)?, self.value(&after)?];
            if values[0] == values[1] {
                continue;
            }
            let index = paths.len();
            let whole = |kind| Item::whole(index, kind);
            let binary = |version: &Version| matches!(version, Version::File { bytes, .. } if is_binary(bytes));
            if binary(&before) || binary(&after) {
                skipped.push((path.clone(), BINARY_REASON.to_owned()));
                continue;
            }
            let long = |bytes: &[u8]| has_too_many_lines(bytes, self.limit);
            // Only these two go through a line diff.
            let too_long = match (&before, &after) {
                (Version::File { bytes: left, .. }, Version::File { bytes: right, .. }) => {
                    long(left) || long(right)
                }
                (Version::File { bytes, .. }, Version::Absent) => long(bytes),
                _ => false,
            };
            if too_long {
                skipped.push((path.clone(), TOO_MANY_LINES_REASON.to_owned()));
                continue;
            }
            let mut text = None;
            match (before, after) {
                (Version::Absent, Version::Absent) => continue,
                (Version::Absent, _) => items.push(whole(ChangeKind::Added)),
                // A deleted text file is a file with no lines on disk, so that its lines
                // divide as the lines of a changed file do.
                (Version::File { bytes: left, .. }, Version::Absent) if !left.is_empty() => {
                    let right = Vec::new();
                    items.extend(Item::hunks(index, [&left, &right], hunks(&left, &right)));
                    text = Some([left, right]);
                }
                (_, Version::Absent) => items.push(whole(ChangeKind::Deleted)),
                (
                    Version::File { bytes: left, executable: left_exec },
                    Version::File { bytes: right, executable: right_exec },
                ) => {
                    items.extend(Item::hunks(index, [&left, &right], hunks(&left, &right)));
                    if left_exec != right_exec {
                        items.push(whole(ChangeKind::Mode));
                    }
                    text = Some([left, right]);
                }
                _ => items.push(whole(ChangeKind::Other)),
            }
            let [before, after] = values;
            paths.push(PathChange { path: path.clone(), before, after, text });
        }
        Ok((paths, items, skipped))
    }

    /// The tree entry of `version`, writing its blob.
    fn value(&self, version: &Version) -> Result<Value, VcsError> {
        let blob = |bytes: &[u8]| -> Result<gix::ObjectId, VcsError> {
            Ok(self.repo.write_blob(bytes).map_err(backend("writing a file"))?.detach())
        };
        Ok(match version {
            Version::Absent => None,
            Version::File { bytes, executable } => {
                let kind = if *executable { EntryKind::BlobExecutable } else { EntryKind::Blob };
                Some((kind, blob(bytes)?))
            }
            Version::Link(target) => {
                let target =
                    gix::path::into_bstr(target.as_path()).map_err(backend("reading a link"))?;
                let target = gix::path::to_unix_separators_on_windows(target);
                Some((EntryKind::Link, blob(&target)?))
            }
        })
    }

    /// A commit of `base` with each of `paths` at its value on disk, on `head`, with a fixed
    /// author, time and message, so the same files on the same `HEAD` give the same ID. No
    /// reference names it.
    fn snapshot(
        &self,
        base: gix::ObjectId,
        head: Option<gix::ObjectId>,
        paths: &[PathChange],
    ) -> Result<gix::ObjectId, VcsError> {
        let tree =
            self.edited(base, paths.iter().map(|change| (change.path.as_path(), change.after)))?;
        let signature = gix::actor::Signature {
            name: SNAPSHOT_NAME.into(),
            email: SNAPSHOT_EMAIL.into(),
            time: gix::date::Time::new(0, 0),
        };
        let mut time = gix::date::parse::TimeBuf::default();
        let signature = signature.to_ref(&mut time);
        let commit = self
            .repo
            .new_commit_as(signature, signature, "", tree, head)
            .map_err(backend("writing the snapshot"))?;
        Ok(commit.id)
    }

    /// `base` with each path of `values` set to its value, or removed for none.
    fn edited<'p>(
        &self,
        base: gix::ObjectId,
        values: impl IntoIterator<Item = (&'p Utf8Path, Value)>,
    ) -> Result<gix::ObjectId, VcsError> {
        let mut editor = self.repo.edit_tree(base).map_err(backend("editing a tree"))?;
        for (path, value) in values {
            match value {
                Some((kind, id)) => editor.upsert(path.as_str(), kind, id),
                None => editor.remove(path.as_str()),
            }
            .map_err(backend("editing a tree"))?;
        }
        Ok(editor.write().map_err(backend("writing a tree"))?.detach())
    }

    /// The tree of each of `count` commits on `base`. Tree K holds the changes sent to
    /// commits 1 to K.
    fn split_trees(
        &self,
        base: gix::ObjectId,
        paths: &[PathChange],
        items: &[Item],
        count: usize,
    ) -> Result<Vec<gix::ObjectId>, VcsError> {
        (1..=count)
            .map(|commit| {
                let taken = move |to: Option<usize>| to.is_some_and(|k| k <= commit);
                self.tree_with(base, paths, items, &taken)
            })
            .collect()
    }

    /// Write a commit of each of `trees` with its message from `commits`, each on the one
    /// before, the first on `head`, into the object store. No reference moves. The new
    /// commits' IDs.
    fn write_commits(
        &self,
        head: Option<gix::ObjectId>,
        commits: &[String],
        trees: Vec<gix::ObjectId>,
    ) -> Result<Vec<gix::ObjectId>, VcsError> {
        let mut parent = head;
        let mut written = Vec::with_capacity(commits.len());
        for (message, tree) in commits.iter().zip(trees) {
            let id = self
                .repo
                .new_commit(message.as_str(), tree, parent)
                .map_err(backend("writing a commit"))?
                .id;
            written.push(id);
            parent = Some(id);
        }
        Ok(written)
    }

    /// `base` with each path that has a change part `taken` accepts set to `HEAD`'s value
    /// plus the parts `taken` accepts. A path that would change without a part taken refuses
    /// the whole tree.
    fn tree_with(
        &self,
        base: gix::ObjectId,
        paths: &[PathChange],
        items: &[Item],
        taken: &dyn Fn(Option<usize>) -> bool,
    ) -> Result<gix::ObjectId, VcsError> {
        let mut values = Vec::new();
        for (index, change) in paths.iter().enumerate() {
            let mine: Vec<&Item> = items.iter().filter(|item| item.path == index).collect();
            let held: Vec<Held> = mine.iter().map(|item| item.held(taken)).collect();
            if held.iter().all(|h| *h == Held::None) {
                continue;
            }
            let value = match &change.text {
                Some([left, right]) if held.iter().any(|h| *h != Held::All) => {
                    let mode_taken = mine
                        .iter()
                        .zip(&held)
                        .any(|(item, h)| item.kind == ChangeKind::Mode && *h == Held::All);
                    let side = if mode_taken { &change.after } else { &change.before };
                    let kind = side.map_or(EntryKind::Blob, |(kind, _)| kind);
                    let bytes = text_with([left, right], &mine, taken);
                    let id = self.repo.write_blob(bytes).map_err(backend("writing a file"))?;
                    Some((kind, id.detach()))
                }
                _ => change.after,
            };
            values.push((change.path.as_path(), value));
        }
        let chosen: BTreeSet<&Utf8Path> = values.iter().map(|(path, _)| *path).collect();
        let tree = self.edited(base, values)?;
        self.check_confined(base, tree, &chosen)?;
        Ok(tree)
    }

    /// Refuse a `tree` that differs from `base` at a path outside `chosen`. A tree cannot
    /// hold a file and a directory at one path, so a write to one removes the other.
    fn check_confined(
        &self,
        base: gix::ObjectId,
        tree: gix::ObjectId,
        chosen: &BTreeSet<&Utf8Path>,
    ) -> Result<(), VcsError> {
        let find = |id| self.repo.find_tree(id).map_err(backend("reading a tree"));
        let (base, tree) = (find(base)?, find(tree)?);
        let options = gix::diff::Options::default().with_rewrites(None);
        let changed = self
            .repo
            .diff_tree_to_tree(&base, &tree, options)
            .map_err(backend("comparing the trees"))?;
        for change in changed {
            if change.entry_mode().is_tree() {
                continue;
            }
            let path = crate::select::utf8(change.location())?;
            if !chosen.contains(path.as_path()) {
                return Err(backend("choosing the changes")(SplitError::DraggedPath(path)));
            }
        }
        Ok(())
    }

    /// Move `HEAD`, and its branch when it names one, from `from` to `to` in one edit with one
    /// reflog entry, as `git commit` writes for `message`. The edit fails when `HEAD` is not
    /// at `from`.
    fn move_head(
        &self,
        from: Option<gix::ObjectId>,
        to: gix::ObjectId,
        message: &str,
    ) -> Result<(), VcsError> {
        use gix::refs::Target;
        use gix::refs::transaction::{PreviousValue, RefEdit};
        let expected = from.map_or(PreviousValue::MustNotExist, |id| {
            PreviousValue::MustExistAndMatch(Target::Object(id))
        });
        let parents = usize::from(from.is_some());
        let log = gix::reference::log::message("commit", message.into(), parents);
        let name = HEAD.try_into().map_err(backend("moving HEAD"))?;
        let edit = RefEdit::update(name, to, expected, log).with_deref(true);
        self.repo.edit_reference(edit).map_err(backend("moving HEAD"))?;
        Ok(())
    }

    /// Move `HEAD` back from `from` to `to` after the write of the index failed with `index`.
    /// The error to return: `index`, or [`GitSplitError::HeadNotRestored`] with both causes
    /// when `HEAD` stays.
    fn undo_move(
        &self,
        from: gix::ObjectId,
        to: Option<gix::ObjectId>,
        index: VcsError,
    ) -> VcsError {
        match self.restore_head(from, to) {
            Ok(()) => index,
            Err(restore) => backend("splitting the working copy")(GitSplitError::HeadNotRestored {
                commit: from.to_string(),
                index: Box::new(index),
                restore: Box::new(restore),
            }),
        }
    }

    /// Move `HEAD`, and its branch, from `from` back to `to`. Without `to`, remove the branch
    /// that the split made in a repository without a commit.
    fn restore_head(&self, from: gix::ObjectId, to: Option<gix::ObjectId>) -> Result<(), VcsError> {
        use gix::refs::Target;
        use gix::refs::transaction::{PreviousValue, RefEdit};
        let expected = PreviousValue::MustExistAndMatch(Target::Object(from));
        let edit = match to {
            Some(id) => {
                let name = HEAD.try_into().map_err(backend("restoring HEAD"))?;
                RefEdit::update(name, id, expected, "split: restore after a failed index write")
                    .with_deref(true)
            }
            // A deletion does not follow `HEAD`, so it names the branch.
            None => match self.repo.head_name().map_err(backend("restoring HEAD"))? {
                Some(branch) => RefEdit::delete(branch, expected),
                // A detached `HEAD` names a commit, so `to` is set and this arm is not reached.
                None => return Ok(()),
            },
        };
        self.repo.edit_reference(edit).map_err(backend("restoring HEAD"))?;
        Ok(())
    }

    /// Fill `lock` with the index as it is now, where each of `paths` that the last tree of
    /// `trees` changes from `HEAD` takes its entry there, as `git commit -- PATH` leaves it.
    /// `trees` are `HEAD`'s tree, the snapshot of the files on disk and the last tree. Each
    /// other entry stays, with its file times and flags. An entry below a new file, or a
    /// file where a directory of a new file is, goes. The lock goes back for
    /// [`crate::install_index`].
    ///
    /// # Errors
    ///
    /// [`GitSplitError::Conflicted`] for an index with conflicts, and
    /// [`GitSplitError::StagedOnly`] for an entry that would go whose bytes are neither in
    /// `HEAD` nor on disk.
    fn fill_index(
        &self,
        trees: [gix::ObjectId; 3],
        paths: &[PathChange],
        lock: gix::lock::File,
    ) -> Result<gix::lock::File, VcsError> {
        use gix::bstr::{BStr, ByteSlice};
        use gix::index::entry::{Flags, Stat};
        let refuse = |error| backend("writing the index")(error);
        let [head, disk, last] = trees;
        let [head, disk, last] = [self.tree_of(head)?, self.tree_of(disk)?, self.tree_of(last)?];
        // Read under the lock, so a change another program staged since the listing counts.
        let mut index = self.fresh_index()?;
        if index.entries().iter().any(|entry| entry.stage_raw() != 0) {
            return Err(refuse(GitSplitError::Conflicted));
        }
        let mut set = Vec::new();
        for change in paths {
            let now = committed(Some(&last), &change.path)?;
            let staged = held(&index, &change.path);
            let before = committed(Some(&head), &change.path)?;
            if now == before || now == staged {
                continue;
            }
            // A staged deletion has no entry, so the entry check below does not see it.
            if staged.is_none()
                && before.is_some()
                && committed(Some(&disk), &change.path)?.is_some()
            {
                return Err(refuse(GitSplitError::StagedOnly(change.path.clone())));
            }
            set.push((git_path(&change.path), now));
        }
        let replaced: BTreeSet<&BStr> = set.iter().map(|(path, _)| path.as_bstr()).collect();
        let files: BTreeSet<&BStr> =
            set.iter().filter(|(_, now)| now.is_some()).map(|(path, _)| path.as_bstr()).collect();
        let dirs: BTreeSet<&BStr> = files.iter().flat_map(|&file| directories(file)).collect();
        let goes = |path: &BStr| {
            replaced.contains(path)
                || dirs.contains(path)
                || directories(path).any(|dir| files.contains(dir))
        };
        for entry in index.entries() {
            let path = entry.path(&index);
            if !goes(path) || entry.flags.contains(Flags::INTENT_TO_ADD) {
                continue;
            }
            let path = utf8(path)?;
            let value = Some((entry.id, entry.mode));
            if value != committed(Some(&head), &path)? && value != committed(Some(&disk), &path)? {
                return Err(refuse(GitSplitError::StagedOnly(path)));
            }
        }
        index.remove_entries(|_, path, _| goes(path));
        for (path, now) in &set {
            if let Some((id, mode)) = *now {
                index.dangerously_push_entry(
                    Stat::default(),
                    id,
                    Flags::empty(),
                    mode,
                    path.as_ref(),
                );
            }
        }
        self.fill_lock(index, lock)
    }
}

/// The author, committer and message of a snapshot commit.
const SNAPSHOT_NAME: &str = "triad";
const SNAPSHOT_EMAIL: &str = "triad@localhost";

/// The byte ranges of the hunks of git's line diff of `left` and `right`: Myers, as git's
/// default `diff.algorithm`, with git's indent heuristic.
fn hunks(left: &[u8], right: &[u8]) -> Vec<RangePair> {
    use gix::diff::blob::{Algorithm, Diff, InternedInput};
    let input = InternedInput::new(left, right);
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_lines(&input);
    let starts = |text: &[u8]| -> Vec<usize> {
        std::iter::once(0)
            .chain(text.iter().enumerate().filter(|&(_, &b)| b == b'\n').map(|(at, _)| at + 1))
            .chain((!text.ends_with(b"\n") && !text.is_empty()).then_some(text.len()))
            .collect()
    };
    let (left_starts, right_starts) = (starts(left), starts(right));
    let bytes = |starts: &[usize], lines: std::ops::Range<u32>| {
        starts[lines.start as usize]..starts[lines.end as usize]
    };
    diff.hunks()
        .map(|hunk| (bytes(&left_starts, hunk.before), bytes(&right_starts, hunk.after)))
        .collect()
}

/// The directories of the repository path `path`, deepest first.
fn directories(path: &gix::bstr::BStr) -> impl Iterator<Item = &gix::bstr::BStr> {
    use gix::bstr::ByteSlice;
    path.rfind_iter("/").map(move |end| path[..end].as_bstr())
}

/// The git command that started the operation in progress.
fn operation_name(state: &gix::state::InProgress) -> &'static str {
    use gix::state::InProgress;
    match state {
        InProgress::Merge => "merge",
        InProgress::Rebase | InProgress::RebaseInteractive | InProgress::ApplyMailboxRebase => {
            "rebase"
        }
        InProgress::CherryPick | InProgress::CherryPickSequence => "cherry-pick",
        InProgress::Revert | InProgress::RevertSequence => "revert",
        InProgress::Bisect => "bisect",
        InProgress::ApplyMailbox => "am",
    }
}

/// Why a path is left in the working copy.
fn skipped_reason(reason: Skipped) -> &'static str {
    match reason {
        Skipped::Conflict => "conflicted in the index",
        Skipped::Submodule => "a submodule or a repository",
        Skipped::TooLarge => "larger than the size limit",
        Skipped::Link => "a symbolic link where core.symlinks is off",
        Skipped::Special => "not a file, a link or a directory",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Fixture;

    /// Another program moves `HEAD` between the move of the split and its return, so the
    /// return refuses.
    #[test]
    fn a_head_that_cannot_go_back_reports_the_index_error_too() {
        let fixture = Fixture::new();
        let base = fixture.commit("base", &[("a.txt", b"1\n")]);
        let split = fixture.commit("split", &[("a.txt", b"2\n")]);
        let other = fixture.commit("other", &[("a.txt", b"3\n")]);
        let index = backend("writing the index")(std::io::Error::other("disk full"));
        let repo = fixture.open();
        let error = repo.undo_move(split, Some(base), index);
        let VcsError::Backend { context: "splitting the working copy", source } = &error else {
            panic!("a Backend error, got {error:?}");
        };
        let Some(GitSplitError::HeadNotRestored { commit, index, restore }) = source.downcast_ref()
        else {
            panic!("HeadNotRestored, got {source:?}");
        };
        assert_eq!(*commit, split.to_string());
        assert!(index.to_string().contains("disk full"), "{index}");
        assert!(
            matches!(**restore, VcsError::Backend { context: "restoring HEAD", .. }),
            "{restore:?}"
        );
        assert_eq!(repo.head_commit().unwrap().map(|commit| commit.id), Some(other));
    }
}
