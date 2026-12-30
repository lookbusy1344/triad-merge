//! `Repository` for git, through gix. Pinned to the gix version jj-lib uses, so the build holds one copy.

mod last_change;
pub mod select;
pub mod split;
#[cfg(feature = "testing")]
pub mod testing;
pub mod tool_config;

use std::collections::BTreeSet;
use std::error::Error;
use std::sync::{Arc, Mutex, PoisonError};

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};
use gix::bstr::{BStr, BString};
use gix::index::entry::Stage;
use merge_content::ByteLimit;
use vcs::{
    Annotation, ChangeInfo, CommitId, Conflict, ConflictStyle, ConflictTerm, EntryKind, LineOrigin,
    MergeCandidates, Parent, Pinned, Recorded, RepoKind, Repository, RevSpec, Term, TermContent,
    Timestamp, VcsError, WriteQueue,
};

const HEAD: &str = "HEAD";
const CONFLICT_STYLE_KEY: &str = "merge.conflictStyle";
/// Whether git trusts the file system's executable bit; true when unset.
const FILE_MODE_KEY: &str = "core.fileMode";
const INDEX_LABEL: &str = "index";

/// The pseudo-refs git leaves when an operation stops on a conflict, in the order triad
/// tries them, with how each gives the base and theirs (spec §7.3).
const PENDING: [(&str, Pending); 4] = [
    ("MERGE_HEAD", Pending::Merge),
    ("CHERRY_PICK_HEAD", Pending::Pick),
    ("REVERT_HEAD", Pending::Revert),
    ("REBASE_HEAD", Pending::Pick),
];

/// How a stopped operation's commit `X` gives the base and theirs, `HEAD` being ours.
#[derive(Debug, Clone, Copy)]
enum Pending {
    /// Theirs `X`; the base the merge base of `HEAD` and `X`.
    Merge,
    /// Theirs `X`; the base `X`'s first parent. A cherry-pick, or a commit a rebase replays.
    Pick,
    /// Theirs `X`'s first parent; the base `X`.
    Revert,
}

/// A git repository, opened through gix.
pub struct GitRepository {
    repo: gix::Repository,
    root: Utf8PathBuf,
    /// The most bytes a blob or a filter's output may hold.
    limit: ByteLimit,
    /// Where each write waits for its turn; none to write immediately.
    write_queue: Option<Arc<dyn WriteQueue>>,
}

/// The git operation a conflict belongs to: `HEAD`'s commit and the target of each of
/// [`PENDING`]. `git merge --abort`, `git commit` and each step of a rebase change it.
#[derive(Debug, PartialEq, Eq)]
struct Operation {
    head: Option<gix::ObjectId>,
    pending: [Option<gix::ObjectId>; PENDING.len()],
}

/// The original index stages, without their blob contents, for all saves of one merge, the
/// operation that left them, and the stage-0 blob the last resolved save wrote. A save
/// touches the index only while the repository is in that operation and the index holds
/// those stages or that blob.
#[derive(Debug)]
struct ConflictSave {
    root: Utf8PathBuf,
    path: Utf8PathBuf,
    limit: ByteLimit,
    write_queue: Option<Arc<dyn WriteQueue>>,
    entries: Vec<gix::index::Entry>,
    operation: Operation,
    staged: Mutex<Option<Staged>>,
}

impl vcs::ConflictSave for ConflictSave {
    fn save(&self, resolved: bool) -> Result<vcs::SaveRecord, VcsError> {
        // A panic in another save leaves the last value written, which is still accurate.
        let mut staged = self.staged.lock().unwrap_or_else(PoisonError::into_inner);
        let _turn = self.write_queue.as_ref().map(|queue| queue.wait(self.root.as_std_path()));
        let staging = GitRepository::open(&self.root)?.with_limit(self.limit).stage_save(
            &self.path,
            resolved,
            Some(Owner { original: &self.entries, operation: &self.operation, staged: *staged }),
        )?;
        let (now_staged, record) = match staging {
            Staging::Done(now_staged) => (now_staged, vcs::SaveRecord::Recorded),
            Staging::LeftAlone => (None, vcs::SaveRecord::LeftAlone),
        };
        *staged = now_staged;
        Ok(record)
    }

    fn prepare_removal(&self, as_written: bool) -> Result<(), VcsError> {
        let staged = *self.staged.lock().unwrap_or_else(PoisonError::into_inner);
        let owner = Owner { original: &self.entries, operation: &self.operation, staged };
        let repo = GitRepository::open(&self.root)?.with_limit(self.limit);
        let index = repo.repo.open_index().map_err(backend("reading the index"))?;
        if !repo.holds(&index, git_path(&self.path).as_ref(), owner)? {
            return Err(VcsError::ConflictMoved);
        }
        if as_written || repo.has_stored(&self.path, &index, owner)? {
            Ok(())
        } else {
            Err(VcsError::UnstoredFile)
        }
    }
}

/// What a resolved save left in the index at its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Staged {
    /// A stage-0 entry with this blob and mode.
    Entry(gix::ObjectId, gix::index::entry::Mode),
    /// No entry: the save deleted the file.
    Deleted,
}

/// What [`GitRepository::stage_save`] did with the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Staging {
    /// The index holds the save, in this form after a resolved one.
    Done(Option<Staged>),
    /// The index holds no conflict of the save's at the path, and is left as it is.
    LeftAlone,
}

/// What a [`ConflictSave`] holds for one save: the conflict it loaded and what its last
/// resolved save staged.
#[derive(Debug, Clone, Copy)]
struct Owner<'a> {
    original: &'a [gix::index::Entry],
    operation: &'a Operation,
    staged: Option<Staged>,
}

/// The stages a conflict's mode comes from, in the order `git add` takes it.
const CONFLICT_STAGES: [Stage; 3] = [Stage::Ours, Stage::Theirs, Stage::Base];

/// Whether `index` holds a conflict stage at `path`.
fn is_conflicted(index: &gix::index::File, path: &BStr) -> bool {
    CONFLICT_STAGES.iter().any(|&stage| index.entry_by_path_and_stage(path, stage).is_some())
}

impl GitRepository {
    /// The repository holding `start`, searching up from it.
    ///
    /// # Errors
    ///
    /// [`VcsError::NotARepository`] when no ancestor is a git repository,
    /// [`VcsError::NoWorkingCopy`] for a bare repository, and [`VcsError::NotUtf8`] when the
    /// working copy's path is not UTF-8.
    pub fn discover(start: &Utf8Path) -> Result<Self, VcsError> {
        let repo = gix::discover(start).map_err(|error| {
            if error.classify().is_not_found() {
                VcsError::NotARepository(start.to_owned())
            } else {
                backend("opening the repository")(error)
            }
        })?;
        Self::with_working_tree(repo)
    }

    /// The repository whose working tree is `root`, without searching up from it.
    ///
    /// # Errors
    ///
    /// [`VcsError::NotARepository`] when `root` holds no git repository, though a parent may,
    /// [`VcsError::NoWorkingCopy`] for a bare repository, and [`VcsError::NotUtf8`] when the
    /// working copy's path is not UTF-8.
    pub fn open(root: &Utf8Path) -> Result<Self, VcsError> {
        let repo = gix::open(root).map_err(|error| {
            if error.classify().is_not_found() {
                VcsError::NotARepository(root.to_owned())
            } else {
                backend("opening the repository")(error)
            }
        })?;
        Self::with_working_tree(repo)
    }

    /// `repo`, which must have a working tree.
    fn with_working_tree(repo: gix::Repository) -> Result<Self, VcsError> {
        let Some(workdir) = repo.workdir() else {
            let git_dir = Utf8Path::from_path(repo.path())
                .ok_or_else(|| VcsError::NotUtf8(repo.path().to_owned()))?;
            return Err(VcsError::NoWorkingCopy(git_dir.to_owned()));
        };
        let root = Utf8PathBuf::from_path_buf(workdir.to_owned()).map_err(VcsError::NotUtf8)?;
        Ok(Self { repo, root, limit: ByteLimit::DEFAULT, write_queue: None })
    }

    /// The repository reading at most `limit` bytes of a blob or a filter's output.
    #[must_use]
    pub fn with_limit(self, limit: ByteLimit) -> Self {
        Self { limit, ..self }
    }

    /// The repository with each write waiting for its turn in `queue`.
    #[must_use]
    pub fn with_write_queue(self, queue: Option<Arc<dyn WriteQueue>>) -> Self {
        Self { write_queue: queue, ..self }
    }

    fn blob(&self, id: impl Into<gix::ObjectId>) -> Result<Vec<u8>, VcsError> {
        let id = id.into();
        let header = self.repo.find_header(id).map_err(backend("reading a blob header"))?;
        self.limit.check(header.size())?;
        let object = self.repo.find_object(id).map_err(backend("reading a blob"))?;
        Ok(object.detach().data)
    }

    fn committed(
        &self,
        path: &Utf8Path,
        commit: gix::ObjectId,
    ) -> Result<Option<Vec<u8>>, VcsError> {
        self.entry(path, commit)?.map(|blob| self.blob(blob)).transpose()
    }

    /// The commit `id` names: the full ID of a commit the repository holds. No expression is
    /// parsed, so a ref whose name looks like an ID does not stand in for it.
    fn commit_by_id(&self, id: &CommitId) -> Result<gix::ObjectId, VcsError> {
        let unknown = || VcsError::UnknownRevision(id.to_string());
        let object = gix::ObjectId::from_hex(id.as_str().as_bytes()).map_err(|_| unknown())?;
        match self.repo.try_find_header(object).map_err(backend("reading a commit"))? {
            Some(header) if header.kind() == gix::object::Kind::Commit => Ok(object),
            _ => Err(unknown()),
        }
    }

    /// The object `expr` names.
    fn revision(&self, expr: &str) -> Result<gix::ObjectId, VcsError> {
        self.repo.rev_parse_single(expr).map(gix::Id::detach).map_err(|error| {
            if error.classify().is_not_found() {
                VcsError::UnknownRevision(expr.to_owned())
            } else {
                backend("resolving a revision")(error)
            }
        })
    }

    /// The commit `expr` names, peeling a tag. An expression naming a tree or a blob names no
    /// commit.
    fn commit(&self, expr: &str) -> Result<gix::ObjectId, VcsError> {
        let id = self.revision(expr)?;
        let object = self.repo.find_object(id).map_err(backend("reading a revision"))?;
        match object.peel_to_kind(gix::object::Kind::Commit) {
            Ok(commit) => Ok(commit.id),
            Err(_) => Err(VcsError::UnknownRevision(expr.to_owned())),
        }
    }

    /// The tree of the commit, tag or tree `revision`.
    fn tree_of(&self, revision: gix::ObjectId) -> Result<gix::Tree<'_>, VcsError> {
        self.repo
            .find_object(revision)
            .and_then(gix::Object::peel_to_tree)
            .map_err(backend("reading a revision's tree"))
    }

    /// The blob `path` has in `revision`'s tree, if it is a file there.
    fn entry(
        &self,
        path: &Utf8Path,
        revision: gix::ObjectId,
    ) -> Result<Option<gix::ObjectId>, VcsError> {
        let tree = self
            .repo
            .find_object(revision)
            .and_then(gix::Object::peel_to_tree)
            .map_err(backend("reading a revision's tree"))?;
        let entry = tree
            .lookup_entry_by_path(path.as_std_path())
            .map_err(backend("finding a path in a tree"))?;
        Ok(entry.filter(|entry| entry.mode().is_blob()).map(|entry| entry.object_id()))
    }

    /// Commit `id`'s short ID, summary, author and author time.
    fn origin(&self, id: gix::ObjectId) -> Result<LineOrigin, VcsError> {
        let commit = self.repo.find_commit(id).map_err(backend("reading a commit"))?;
        let author = commit.author().map_err(backend("reading a commit's author"))?;
        let time = author.time().map_err(backend("reading a commit's time"))?;
        Ok(LineOrigin {
            change: change_info(&commit)?,
            description: commit
                .message_raw()
                .map_err(backend("reading a commit's message"))?
                .to_string(),
            author: author.name.to_string(),
            time: Timestamp { seconds: time.seconds, offset_seconds: time.offset },
            working_copy: false,
            divergence: None,
            hidden: false,
        })
    }

    /// The base's, ours and theirs terms of the operation that stopped on a conflict, as
    /// [`GitRepository::stopped`] gives their commits. Ours is titled by `HEAD`'s branch.
    fn stopped_terms(&self) -> Result<[Term; 3], VcsError> {
        let [base, _, theirs] = self.stopped()?;
        let ours = match self.head_commit()? {
            Some(head) => self.head_term(&head)?,
            None => Term::default(),
        };
        Ok([self.commit_term(base)?, ours, self.commit_term(theirs)?])
    }

    /// The base's, ours and theirs commits of the operation that stopped on a conflict. Ours
    /// is `HEAD`; theirs and the base follow the first of [`PENDING`] that exists, and are
    /// none without one, for a merge without a single merge base, or for a pick of a root
    /// commit.
    fn stopped(&self) -> Result<[Option<gix::ObjectId>; 3], VcsError> {
        let ours = self.head_id()?;
        for (name, pending) in PENDING {
            let commit = match self.commit(name) {
                Ok(commit) => commit,
                Err(VcsError::UnknownRevision(_)) => continue,
                Err(error) => return Err(error),
            };
            let parent = || self.first_parent(commit);
            let (base, theirs) = match pending {
                Pending::Merge => (self.single_merge_base(commit)?, Some(commit)),
                Pending::Pick => (parent()?, Some(commit)),
                Pending::Revert => (Some(commit), parent()?),
            };
            return Ok([base, ours, theirs]);
        }
        Ok([None, ours, None])
    }

    /// The operation the index's conflicts belong to.
    fn operation(&self) -> Result<Operation, VcsError> {
        let target = |name| match self.commit(name) {
            Ok(commit) => Ok(Some(commit)),
            Err(VcsError::UnknownRevision(_)) => Ok(None),
            Err(error) => Err(error),
        };
        let [merge, pick, revert, rebase] = PENDING.map(|(name, _)| target(name));
        Ok(Operation { head: self.head_id()?, pending: [merge?, pick?, revert?, rebase?] })
    }

    /// `HEAD`'s commit ID, or none before the first commit.
    fn head_id(&self) -> Result<Option<gix::ObjectId>, VcsError> {
        Ok(self.head_commit()?.map(|commit| commit.id))
    }

    /// The term of `commit`: its short ID and summary; empty without a commit.
    fn commit_term(&self, commit: Option<gix::ObjectId>) -> Result<Term, VcsError> {
        let Some(commit) = commit else {
            return Ok(Term::default());
        };
        let commit = self.repo.find_commit(commit).map_err(backend("reading a commit"))?;
        Ok(Term { label: None, change: Some(change_info(&commit)?) })
    }

    fn first_parent(&self, commit: gix::ObjectId) -> Result<Option<gix::ObjectId>, VcsError> {
        let commit = self.repo.find_commit(commit).map_err(backend("reading a commit"))?;
        Ok(commit.parent_ids().next().map(gix::Id::detach))
    }

    /// The one merge base of `HEAD` and `commit`; none when there is none, or several.
    fn single_merge_base(&self, commit: gix::ObjectId) -> Result<Option<gix::ObjectId>, VcsError> {
        let Some(head) = self.head_commit()? else {
            return Ok(None);
        };
        let bases = self
            .repo
            .merge_bases_many(head.id, &[commit])
            .map_err(backend("finding a merge base"))?;
        Ok(match bases.as_slice() {
            [base] => Some(base.detach()),
            _ => None,
        })
    }

    /// What a conflict stage holds; `Absent` without an entry.
    fn term_content(&self, entry: Option<&gix::index::Entry>) -> Result<TermContent, VcsError> {
        use gix::index::entry::Mode;
        let Some(entry) = entry else {
            return Ok(TermContent::Absent);
        };
        let file =
            |executable| self.blob(entry.id).map(|bytes| TermContent::File { bytes, executable });
        match entry.mode {
            Mode::FILE => file(false),
            Mode::FILE_EXECUTABLE => file(true),
            Mode::SYMLINK => Ok(TermContent::Other(EntryKind::Symlink)),
            mode if mode.is_submodule() => Ok(TermContent::Other(EntryKind::Submodule)),
            _ => Ok(TermContent::Other(EntryKind::Directory)),
        }
    }

    fn staged(&self, path: &Utf8Path) -> Result<Option<Vec<u8>>, VcsError> {
        self.staged_id(path)?.map(|id| self.blob(id)).transpose()
    }

    /// The blob `path` has in the index, if any.
    fn staged_id(&self, path: &Utf8Path) -> Result<Option<gix::ObjectId>, VcsError> {
        let index = self.repo.index_or_empty().map_err(backend("reading the index"))?;
        Ok(index.entry_by_path(git_path(path).as_ref()).map(|entry| entry.id))
    }

    /// `HEAD`'s commit, or none before the first commit.
    fn head_commit(&self) -> Result<Option<gix::Commit<'_>>, VcsError> {
        let mut head = self.repo.head().map_err(backend("reading HEAD"))?;
        if head.is_unborn() {
            return Ok(None);
        }
        head.peel_to_commit().map(Some).map_err(backend("reading HEAD's commit"))
    }

    /// Replace `path`'s conflict stages with one stage-0 entry for its working-tree file, as
    /// `git add` does: the bytes through git's clean filters, the executable bit from the file
    /// under `core.fileMode`, else from ours, then theirs, and the file's stat. Where a side
    /// deleted the file and the working tree has none, the path leaves the index. Without an
    /// `owner` the save stages any conflict stages it finds, as `git add` does. With one, the
    /// save acts only while the repository is in the owner's operation and the index holds
    /// either the owner's original stages, IDs and modes alike, or the entry its last resolved
    /// save staged, ID and mode, or no entry after a deletion; then a resolved save stages
    /// again and a save with markers puts back the original stages. Any other index left the
    /// conflict outside triad, through `git add`, `git merge --abort`, `git commit`, `git rm`,
    /// `git update-index --chmod` or a new conflict at the path, and is left alone. The index
    /// lock guards the read and write; the tree cache goes, since it may
    /// name the conflict.
    fn stage_save(
        &self,
        path: &Utf8Path,
        resolved: bool,
        owner: Option<Owner<'_>>,
    ) -> Result<Staging, VcsError> {
        use gix::index::entry::Flags;
        let git_path = git_path(path);
        let lock = self.lock_index()?;
        let mut index = self.repo.open_index().map_err(backend("reading the index"))?;
        let conflicted = is_conflicted(&index, git_path.as_ref());
        let original = owner.map_or(&[][..], |owner| owner.original);
        let ours = match owner {
            None => conflicted,
            Some(owner) => self.holds(&index, git_path.as_ref(), owner)?,
        };
        if !ours {
            return Ok(Staging::LeftAlone);
        }
        let staged_mode = |stage| {
            index
                .entry_by_path_and_stage(git_path.as_ref(), stage)
                .or_else(|| original.iter().find(|entry| entry.stage() == stage))
                .map(|entry| entry.mode)
        };
        let Some(conflict_mode) = CONFLICT_STAGES.into_iter().find_map(staged_mode) else {
            return Ok(Staging::Done(None));
        };
        let now_staged = if resolved {
            let has_deleted_side =
                [Stage::Ours, Stage::Theirs].into_iter().any(|side| staged_mode(side).is_none());
            if has_deleted_side && self.is_missing(path)? {
                index.remove_entries(|_, entry_path, _| entry_path == git_path);
                Some(Staged::Deleted)
            } else {
                let (stat, id, mode) = self.resolved_entry(path, conflict_mode, &index)?;
                index.remove_entries(|_, entry_path, _| entry_path == git_path);
                index.dangerously_push_entry(stat, id, Flags::empty(), mode, git_path.as_ref());
                Some(Staged::Entry(id, mode))
            }
        } else {
            if conflicted {
                return Ok(Staging::Done(None));
            }
            index.remove_entries(|_, entry_path, _| entry_path == git_path);
            for entry in original {
                index.dangerously_push_entry(
                    entry.stat,
                    entry.id,
                    entry.flags,
                    entry.mode,
                    git_path.as_ref(),
                );
            }
            None
        };
        self.write_index(index, lock)?;
        Ok(Staging::Done(now_staged))
    }

    /// Whether the repository is in the operation of `owner`, and `index` holds at `path` its
    /// original stages or what its last resolved save left.
    fn holds(
        &self,
        index: &gix::index::File,
        path: &BStr,
        owner: Owner<'_>,
    ) -> Result<bool, VcsError> {
        /// The ID and mode of each conflict stage `entry_at` finds.
        fn terms<'a>(
            entry_at: impl Fn(Stage) -> Option<&'a gix::index::Entry>,
        ) -> [Option<(gix::ObjectId, gix::index::entry::Mode)>; CONFLICT_STAGES.len()] {
            CONFLICT_STAGES.map(|stage| entry_at(stage).map(|entry| (entry.id, entry.mode)))
        }
        let holds_ours = if is_conflicted(index, path) {
            terms(|stage| index.entry_by_path_and_stage(path, stage))
                == terms(|stage| owner.original.iter().find(|entry| entry.stage() == stage))
        } else {
            let now = index
                .entry_by_path_and_stage(path, Stage::Unconflicted)
                .map_or(Staged::Deleted, |entry| Staged::Entry(entry.id, entry.mode));
            owner.staged == Some(now)
        };
        Ok(holds_ours && self.operation()? == *owner.operation)
    }

    /// Whether the file at `path` holds the content of an original stage of `owner` or of its
    /// last resolved save: the bytes of the blob, or the bytes that a checkout writes for it. A
    /// clean filter can drop an edit, so a match of the cleaned file alone proves nothing.
    fn has_stored(
        &self,
        path: &Utf8Path,
        index: &gix::index::State,
        owner: Owner<'_>,
    ) -> Result<bool, VcsError> {
        let file = self.root.join(path);
        let metadata =
            std::fs::symlink_metadata(&file).map_err(backend("reading a file's metadata"))?;
        if !metadata.is_file() {
            return Ok(false);
        }
        let stored_as = |bytes: &[u8]| -> Result<Option<gix::ObjectId>, VcsError> {
            let id =
                gix::objs::compute_hash(self.repo.object_hash(), gix::object::Kind::Blob, bytes)
                    .map_err(backend("hashing a blob"))?;
            let is_staged = matches!(owner.staged, Some(Staged::Entry(staged, _)) if staged == id);
            let is_stored = is_staged || owner.original.iter().any(|entry| entry.id == id);
            Ok(is_stored.then_some(id))
        };
        let bytes = self
            .limit
            .read_file(file.as_std_path())
            .map_err(backend("reading the working-tree file"))?;
        if stored_as(&bytes)?.is_some() {
            return Ok(true);
        }
        let Some(id) = stored_as(&self.clean(path, &bytes, index)?)? else {
            return Ok(false);
        };
        Ok(self.smudge(path, &self.blob(id)?)? == bytes)
    }

    /// Whether the working tree has nothing at `path`.
    fn is_missing(&self, path: &Utf8Path) -> Result<bool, VcsError> {
        match std::fs::symlink_metadata(self.root.join(path)) {
            Ok(_) => Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(error) => Err(backend("reading a file's metadata")(error)),
        }
    }

    /// The index's lock, which another program may hold.
    fn lock_index(&self) -> Result<gix::lock::File, VcsError> {
        /// The mode bits `core.sharedRepository` would add; gix's own index write adds none.
        const NO_SHARED_PERMISSIONS: i32 = 0;
        gix::lock::File::acquire_to_update_resource(
            self.repo.index_path(),
            gix::lock::acquire::Fail::Immediately,
            None,
            NO_SHARED_PERMISSIONS,
        )
        .map_err(backend("writing the index"))
    }

    /// The index as the file holds it now; empty when there is none yet.
    fn fresh_index(&self) -> Result<gix::index::File, VcsError> {
        let path = self.repo.index_path();
        if path.try_exists().map_err(backend("reading the index"))? {
            return self.repo.open_index().map_err(backend("reading the index"));
        }
        let empty = gix::index::State::new(self.repo.object_hash());
        Ok(gix::index::File::from_state(empty, path))
    }

    /// Write `index`, read from the index file, through its `lock`, its entries sorted. The
    /// tree cache goes: it may name entries that changed.
    fn write_index(&self, index: gix::index::File, lock: gix::lock::File) -> Result<(), VcsError> {
        install_index(self.fill_lock(index, lock)?)
    }

    /// Write `index` into its `lock` file, and give back the lock for [`install_index`].
    fn fill_lock(
        &self,
        mut index: gix::index::File,
        lock: gix::lock::File,
    ) -> Result<gix::lock::File, VcsError> {
        self.mark_hidden_edits(&mut index)?;
        index.sort_entries();
        index.remove_tree();
        let mut out = std::io::BufWriter::new(lock);
        index
            .write_to(&mut out, gix::index::write::Options::default())
            .map_err(backend("writing the index"))?;
        out.into_inner().map_err(|e| backend("writing the index")(e.into_error()))
    }

    /// Set the size of each entry to 0 whose file changed without a change of its size and
    /// times, as git does before it writes an index. Such an edit is in the second of the
    /// index or later, so git compares the content while the index is that old. git trusts
    /// the size and times under a newer index, and size 0 makes it compare the content.
    fn mark_hidden_edits(&self, index: &mut gix::index::File) -> Result<(), VcsError> {
        /// The size of an entry that git compares by content.
        const COMPARE_CONTENT: u32 = 0;
        let options = self.repo.stat_options().map_err(backend("reading git's config"))?;
        let written = index.timestamp();
        let recent: Vec<usize> = index
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.stat.is_racy(written, options))
            .map(|(ix, _)| ix)
            .collect();
        if recent.is_empty() {
            return Ok(());
        }
        let mut filters = self.filters()?;
        let hidden: Vec<usize> = recent
            .into_iter()
            .filter(|&ix| self.hides_edit(&index.entries()[ix], index, options, &mut filters))
            .collect();
        for ix in hidden {
            index.entries_mut()[ix].stat.size = COMPARE_CONTENT;
        }
        Ok(())
    }

    /// Whether the file of `entry` has the size and times of the entry, and other content.
    fn hides_edit(
        &self,
        entry: &gix::index::Entry,
        index: &gix::index::State,
        options: gix::index::entry::stat::Options,
        filters: &mut gix::filter::Pipeline<'_>,
    ) -> bool {
        use gix::index::entry::{Mode, Stat};
        if !matches!(entry.mode, Mode::FILE | Mode::FILE_EXECUTABLE | Mode::SYMLINK) {
            return false;
        }
        // git compares a file that triad cannot name.
        let Ok(path) = std::str::from_utf8(entry.path(index)).map(Utf8Path::new) else {
            return true;
        };
        let file = self.root.join(path);
        let same_stat = gix::index::fs::Metadata::from_path_no_follow(file.as_std_path())
            .ok()
            .and_then(|metadata| Stat::from_fs(&metadata).ok())
            .is_some_and(|stat| entry.stat.matches(&stat, options));
        same_stat
            && match self.holds_blob(path, entry, index, filters) {
                Ok(holds) => !holds,
                // git makes the comparison that triad cannot make, and reports its error.
                Err(_) => true,
            }
    }

    /// Whether `git add` of the file at `path` would store the blob of `entry`. A file with
    /// the bytes of the blob can still differ: `filters` can change them.
    fn holds_blob(
        &self,
        path: &Utf8Path,
        entry: &gix::index::Entry,
        index: &gix::index::State,
        filters: &mut gix::filter::Pipeline<'_>,
    ) -> Result<bool, VcsError> {
        let is_blob = |bytes: &[u8]| {
            gix::objs::compute_hash(self.repo.object_hash(), gix::object::Kind::Blob, bytes)
                .map(|id| id == entry.id)
                .map_err(backend("hashing a blob"))
        };
        let file = self.root.join(path);
        if entry.mode == gix::index::entry::Mode::SYMLINK {
            let target = std::fs::read_link(&file).map_err(backend("reading a link"))?;
            let target = gix::path::into_bstr(target).map_err(backend("reading a link"))?;
            return is_blob(&target);
        }
        let bytes = self
            .limit
            .read_file(file.as_std_path())
            .map_err(backend("reading the working-tree file"))?;
        is_blob(&self.clean_through(filters, path, &bytes, index)?)
    }

    fn resolved_entry(
        &self,
        path: &Utf8Path,
        conflict_mode: gix::index::entry::Mode,
        index: &gix::index::State,
    ) -> Result<(gix::index::entry::Stat, gix::ObjectId, gix::index::entry::Mode), VcsError> {
        use gix::index::entry::{Mode, Stat};
        let file = self.root.join(path);
        let metadata = gix::index::fs::Metadata::from_path_no_follow(file.as_std_path())
            .map_err(backend("reading a file's metadata"))?;
        let mode = if self.trusts_file_mode() {
            if metadata.is_executable() { Mode::FILE_EXECUTABLE } else { Mode::FILE }
        } else if conflict_mode == Mode::FILE_EXECUTABLE {
            Mode::FILE_EXECUTABLE
        } else {
            Mode::FILE
        };
        let bytes = self
            .limit
            .read_file(file.as_std_path())
            .map_err(backend("reading the resolved file"))?;
        let blob = self.clean(path, &bytes, index)?;
        let id = self.repo.write_blob(blob).map_err(backend("writing the resolved file"))?.detach();
        let stat = Stat::from_fs(&metadata).map_err(backend("reading a file's times"))?;
        Ok((stat, id, mode))
    }

    /// `bytes`, the working-tree file at `path`, as `git add` stores them: through the
    /// clean filters and line-ending conversion the attributes and config ask for.
    fn clean(
        &self,
        path: &Utf8Path,
        bytes: &[u8],
        index: &gix::index::State,
    ) -> Result<Vec<u8>, VcsError> {
        self.clean_through(&mut self.filters()?, path, bytes, index)
    }

    /// git's filters, as the attributes and config give them.
    fn filters(&self) -> Result<gix::filter::Pipeline<'_>, VcsError> {
        let (filters, _) =
            self.repo.filter_pipeline(None).map_err(backend("loading git's filters"))?;
        Ok(filters)
    }

    /// As [`Self::clean`], through `filters` that are loaded one time for many files.
    fn clean_through(
        &self,
        filters: &mut gix::filter::Pipeline<'_>,
        path: &Utf8Path,
        bytes: &[u8],
        index: &gix::index::State,
    ) -> Result<Vec<u8>, VcsError> {
        use gix::filter::plumbing::pipeline::convert::ToGitOutcome;
        let outcome = filters
            .convert_to_git(bytes, path.as_std_path(), index)
            .map_err(backend("running git's clean filters"))?;
        Ok(match outcome {
            ToGitOutcome::Unchanged(_) => bytes.to_vec(),
            ToGitOutcome::Buffer(converted) => converted.to_vec(),
            // A filter is an external process: its output is bounded as a pipe's is.
            ToGitOutcome::Process(reader) => {
                self.limit.read(reader).map_err(backend("running git's clean filters"))?
            }
        })
    }

    fn trusts_file_mode(&self) -> bool {
        self.repo.config_snapshot().boolean(FILE_MODE_KEY).unwrap_or(true)
    }

    fn head_term(&self, commit: &gix::Commit<'_>) -> Result<Term, VcsError> {
        let label = self
            .repo
            .head_name()
            .map_err(backend("reading HEAD's branch"))?
            .map(|name| name.shorten().to_string());
        Ok(Term { label, change: Some(change_info(commit)?) })
    }
}

/// Rename the filled `lock` into the place of the index.
fn install_index(lock: gix::lock::File) -> Result<(), VcsError> {
    lock.commit().map_err(|e| backend("writing the index")(e.error))?;
    Ok(())
}

/// `id` as the `vcs` crate names a commit: its full hex.
fn commit_id(id: &gix::ObjectId) -> CommitId {
    CommitId::new(id.to_string())
}

/// `commit`'s short and full IDs and its summary.
fn change_info(commit: &gix::Commit<'_>) -> Result<ChangeInfo, VcsError> {
    let summary =
        commit.message().map_err(backend("reading a commit's message"))?.summary().to_string();
    let short = commit.id().shorten().map_err(backend("shortening a commit ID"))?;
    Ok(ChangeInfo {
        commit: short.to_string(),
        change_id: None,
        full: vcs::FullIds { commit: commit.id().to_string(), change: None },
        summary: Some(summary),
        unique: vcs::UniquePrefixes::default(),
    })
}

/// The refusal of a [`RevSpec::Merge`], which only jj gives.
fn no_merge(rev: &RevSpec) -> VcsError {
    VcsError::UnknownRevision(rev.to_string())
}

/// Refuse a path outside the repository, by the rule of jj (`RepoPathBuf::from_relative_path`):
/// `.` is the root, and each other path holds only named components.
fn check_inside(path: &Utf8Path) -> Result<(), VcsError> {
    let named = |component| matches!(component, Utf8Component::Normal(_));
    if path == "." || path.components().all(named) {
        Ok(())
    } else {
        Err(VcsError::OutsideRepository(path.to_owned()))
    }
}

/// `path` with `/` between its components, as git stores it.
fn git_path(path: &Utf8Path) -> BString {
    path.components().map(|component| component.as_str()).collect::<Vec<_>>().join("/").into()
}

/// What a [`GitTree`] reads.
enum Source<'r> {
    Tree(gix::Tree<'r>),
    Index(gix::worktree::Index),
    Empty,
}

/// A revision's tree, the index or the empty tree, from [`Repository::tree`].
struct GitTree<'r> {
    repo: &'r GitRepository,
    source: Source<'r>,
}

impl vcs::Tree for GitTree<'_> {
    fn entry(&self, path: &Utf8Path) -> Result<TermContent, VcsError> {
        use gix::object::tree::EntryKind as Kind;
        check_inside(path)?;
        let tree = match &self.source {
            Source::Index(index) => {
                return self.repo.term_content(index.entry_by_path(git_path(path).as_ref()));
            }
            Source::Empty => return Ok(TermContent::Absent),
            Source::Tree(tree) => tree,
        };
        let Some(entry) = tree
            .lookup_entry_by_path(path.as_std_path())
            .map_err(backend("finding a path in a tree"))?
        else {
            return Ok(TermContent::Absent);
        };
        let file = |executable| {
            self.repo.blob(entry.object_id()).map(|bytes| TermContent::File { bytes, executable })
        };
        match entry.mode().kind() {
            Kind::Blob => file(false),
            Kind::BlobExecutable => file(true),
            Kind::Link => Ok(TermContent::Other(EntryKind::Symlink)),
            Kind::Commit => Ok(TermContent::Other(EntryKind::Submodule)),
            Kind::Tree => Ok(TermContent::Other(EntryKind::Directory)),
        }
    }
}

/// git's ID of a blob, as git and jj's git backend name a file's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobId(gix::ObjectId);

impl std::fmt::Display for BlobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// The SHA-1 ID git gives a blob holding `bytes`, which jj's git backend uses too.
///
/// # Errors
///
/// [`VcsError::Backend`] when the hash detects a SHA-1 collision attack.
pub fn blob_id(bytes: &[u8]) -> Result<BlobId, VcsError> {
    gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::object::Kind::Blob, bytes)
        .map(BlobId)
        .map_err(backend("hashing a blob"))
}

fn backend<E: Error + Send + Sync + 'static>(context: &'static str) -> impl FnOnce(E) -> VcsError {
    move |error| VcsError::Backend { context, source: Box::new(error) }
}

impl Repository for GitRepository {
    fn kind(&self) -> RepoKind {
        RepoKind::Git
    }

    fn root(&self) -> &Utf8Path {
        &self.root
    }

    /// [`RevSpec::Merge`] is jj's: git names no revision by a merge of trees.
    fn file_at(&self, path: &Utf8Path, rev: &RevSpec) -> Result<Option<Vec<u8>>, VcsError> {
        check_inside(path)?;
        match rev {
            RevSpec::Index => self.staged(path),
            RevSpec::Expr(expr) => self.committed(path, self.revision(expr)?),
            RevSpec::Commit(id) => self.committed(path, self.commit_by_id(id)?),
            RevSpec::Merge(_) => Err(no_merge(rev)),
            RevSpec::Empty => Ok(None),
        }
    }

    fn tree(&self, rev: &RevSpec) -> Result<Box<dyn vcs::Tree + '_>, VcsError> {
        let source = match rev {
            RevSpec::Index => {
                Source::Index(self.repo.index_or_empty().map_err(backend("reading the index"))?)
            }
            RevSpec::Expr(expr) => Source::Tree(self.tree_of(self.revision(expr)?)?),
            RevSpec::Commit(id) => Source::Tree(self.tree_of(self.commit_by_id(id)?)?),
            RevSpec::Merge(_) => return Err(no_merge(rev)),
            RevSpec::Empty => Source::Empty,
        };
        Ok(Box::new(GitTree { repo: self, source }))
    }

    /// The index when `path` has staged changes or there is no commit yet; otherwise `HEAD`.
    fn default_parent(&self, path: &Utf8Path) -> Result<Parent, VcsError> {
        let index = Parent {
            rev: RevSpec::Index,
            term: Term { label: Some(INDEX_LABEL.to_owned()), change: None },
        };
        let Some(commit) = self.head_commit()? else {
            return Ok(index);
        };
        let tree = commit.tree().map_err(backend("reading HEAD's tree"))?;
        let committed = tree
            .lookup_entry_by_path(path.as_std_path())
            .map_err(backend("finding a path in a tree"))?
            .map(|entry| entry.object_id());
        if committed != self.staged_id(path)? {
            return Ok(index);
        }
        Ok(Parent { rev: RevSpec::Expr(HEAD.to_owned()), term: self.head_term(&commit)? })
    }
    fn describe(&self, id: &CommitId) -> Result<LineOrigin, VcsError> {
        self.origin(self.commit_by_id(id)?)
    }

    /// gix's blame, without rename tracking.
    fn annotate(&self, path: &Utf8Path, commit: &CommitId) -> Result<Option<Annotation>, VcsError> {
        check_inside(path)?;
        let commit = self.commit_by_id(commit)?;
        if self.entry(path, commit)?.is_none() {
            return Ok(None);
        }
        let outcome = self
            .repo
            .blame_file(
                git_path(path).as_ref(),
                commit,
                gix::repository::blame_file::Options::default(),
            )
            .map_err(backend("blaming a file"))?;
        let runs =
            outcome.entries.iter().map(|entry| (entry.range_in_blamed_file(), entry.commit_id));
        Annotation::from_runs(runs, |&id| self.origin(id)).map(Some)
    }

    fn commits(&self, rev: &str) -> Result<Vec<vcs::CommitId>, VcsError> {
        Ok(vec![vcs::CommitId::new(self.commit(rev)?.to_string())])
    }

    fn last_changes(&self, path: &Utf8Path) -> Result<Vec<vcs::CommitId>, VcsError> {
        check_inside(path)?;
        let Some(head) = self.head_id()? else {
            return Ok(Vec::new());
        };
        Ok(self.changes_under(path, head)?.iter().map(commit_id).collect())
    }

    fn merge_base(
        &self,
        one: &CommitId,
        two: &CommitId,
    ) -> Result<Option<vcs::CommitId>, VcsError> {
        let bases = self
            .repo
            .merge_bases_many(self.commit_by_id(one)?, &[self.commit_by_id(two)?])
            .map_err(backend("finding a merge base"))?;
        Ok(match bases.as_slice() {
            [base] => Some(vcs::CommitId::new(base.to_string())),
            _ => None,
        })
    }

    fn parents(&self, id: &CommitId) -> Result<Vec<vcs::CommitId>, VcsError> {
        let commit =
            self.repo.find_commit(self.commit_by_id(id)?).map_err(backend("reading a commit"))?;
        Ok(commit.parent_ids().map(|parent| commit_id(&parent.detach())).collect())
    }

    fn name_of(&self, id: &CommitId) -> Result<String, VcsError> {
        Ok(self.origin(self.commit_by_id(id)?)?.change.commit)
    }

    fn before(&self, id: &CommitId) -> Result<Pinned, VcsError> {
        let commit = self.commit_by_id(id)?;
        let parent = self.first_parent(commit)?;
        Ok(Pinned {
            name: format!("{}^", self.name_of(id)?),
            rev: parent
                .as_ref()
                .map_or(RevSpec::Empty, |parent| RevSpec::Commit(commit_id(parent))),
        })
    }

    fn conflicts(&self) -> Result<Vec<Utf8PathBuf>, VcsError> {
        let index = self.repo.index_or_empty().map_err(backend("reading the index"))?;
        let mut stages: Vec<&BStr> = index
            .entries()
            .iter()
            .filter(|entry| entry.stage() != gix::index::entry::Stage::Unconflicted)
            .map(|entry| entry.path(&index))
            .collect();
        // The index sorts its entries by path, so a path's stages lie together.
        stages.dedup();
        let mut paths = stages
            .into_iter()
            .map(|path| {
                let path = gix::path::from_bstr(path).map_err(backend("reading an index path"))?;
                Utf8PathBuf::from_path_buf(path.into_owned()).map_err(VcsError::NotUtf8)
            })
            .collect::<Result<Vec<_>, _>>()?;
        // The index's byte order puts `a.txt` before `a/b.txt`; path order is by component.
        paths.sort();
        Ok(paths)
    }

    fn recorded(&self, path: &Utf8Path) -> Result<Option<Recorded>, VcsError> {
        check_inside(path)?;
        Ok(None)
    }

    /// Stage 1 is the base, stages 2 and 3 are the sides, ours then theirs.
    fn read_conflict(&self, path: &Utf8Path) -> Result<Option<Conflict>, VcsError> {
        check_inside(path)?;
        let index = self.repo.index_or_empty().map_err(backend("reading the index"))?;
        let git_path = git_path(path);
        let entries = [Stage::Base, Stage::Ours, Stage::Theirs]
            .map(|stage| index.entry_by_path_and_stage(git_path.as_ref(), stage));
        if entries.iter().all(Option::is_none) {
            return Ok(None);
        }
        let [base, ours, theirs] = self.stopped_terms()?;
        let [base, ours, theirs] = [(base, entries[0]), (ours, entries[1]), (theirs, entries[2])]
            .map(|(term, entry)| {
                self.term_content(entry).map(|content| ConflictTerm { term, content })
            });
        Ok(Some(Conflict {
            path: path.to_owned(),
            sides: vec![ours?, theirs?],
            bases: vec![base?],
        }))
    }

    fn merge_candidates(&self) -> Result<MergeCandidates, VcsError> {
        let [base, ours, theirs] =
            self.stopped()?.map(|commit| commit.iter().map(commit_id).collect());
        Ok(MergeCandidates { bases: vec![base], sides: vec![ours, theirs], shared: Vec::new() })
    }

    fn copy_candidates(&self) -> Result<Vec<CommitId>, VcsError> {
        Ok(self.head_id()?.iter().map(commit_id).collect())
    }

    fn working_copy_id(&self) -> Result<Option<CommitId>, VcsError> {
        Ok(None)
    }

    fn index_base(&self) -> Result<Option<CommitId>, VcsError> {
        Ok(self.head_id()?.as_ref().map(commit_id))
    }

    /// A git revision names one commit.
    fn pin(&self, rev: &str) -> Result<Pinned, VcsError> {
        let commit = vcs::CommitId::new(self.commit(rev)?.to_string());
        Ok(Pinned { name: rev.to_owned(), rev: RevSpec::Commit(commit) })
    }

    fn default_base(&self) -> Result<Pinned, VcsError> {
        let rev =
            self.head_id()?.as_ref().map_or(RevSpec::Empty, |id| RevSpec::Commit(commit_id(id)));
        Ok(Pinned { name: HEAD.to_owned(), rev })
    }

    fn working_tree(&self) -> Result<Box<dyn vcs::Tree + '_>, VcsError> {
        self.tree(&RevSpec::Index)
    }

    /// gix's status: `rev`'s tree against the index, and the index against the files on disk,
    /// with untracked files, submodules and rename tracking off, so a rename lists both
    /// paths. gix drops an entry whose stat alone went stale.
    fn changed_paths(&self, rev: &RevSpec) -> Result<Vec<Utf8PathBuf>, VcsError> {
        let tree = match rev {
            RevSpec::Index => None,
            RevSpec::Expr(expr) => Some(self.tree_of(self.revision(expr)?)?.id),
            RevSpec::Commit(id) => Some(self.tree_of(self.commit_by_id(id)?)?.id),
            RevSpec::Merge(_) => return Err(no_merge(rev)),
            RevSpec::Empty => Some(gix::ObjectId::empty_tree(gix::hash::Kind::Sha1)),
        };
        let status = self
            .repo
            .status(gix::progress::Discard)
            .map_err(backend("reading the status"))?
            .untracked_files(gix::status::UntrackedFiles::None)
            .index_worktree_submodules(None)
            .tree_index_track_renames(gix::status::tree_index::TrackRenames::Disabled);
        let mut paths = BTreeSet::new();
        let mut add = |path: &BStr| -> Result<(), VcsError> {
            let path = gix::path::from_bstr(path).map_err(backend("reading a status path"))?;
            paths.insert(Utf8PathBuf::from_path_buf(path.into_owned()).map_err(VcsError::NotUtf8)?);
            Ok(())
        };
        if let Some(tree) = tree {
            let items =
                status.head_tree(tree).into_iter(None).map_err(backend("reading the status"))?;
            for item in items {
                match item.map_err(backend("reading the status"))? {
                    gix::status::Item::TreeIndex(change) => add(change.location())?,
                    gix::status::Item::IndexWorktree(item) => add(item.rela_path())?,
                }
            }
        } else {
            let items =
                status.into_index_worktree_iter(None).map_err(backend("reading the status"))?;
            for item in items {
                add(item.map_err(backend("reading the status"))?.rela_path())?;
            }
        }
        Ok(paths.into_iter().collect())
    }

    /// git takes the working tree in at `git add`, never by itself.
    fn snapshot(&mut self) -> Result<(), VcsError> {
        Ok(())
    }

    fn conflict_save(
        &self,
        path: &Utf8Path,
    ) -> Result<Option<Arc<dyn vcs::ConflictSave>>, VcsError> {
        check_inside(path)?;
        let index = self.repo.open_index().map_err(backend("reading the index"))?;
        let git_path = git_path(path);
        let entries: Vec<_> = [Stage::Base, Stage::Ours, Stage::Theirs]
            .into_iter()
            .filter_map(|stage| index.entry_by_path_and_stage(git_path.as_ref(), stage).cloned())
            .collect();
        if entries.is_empty() {
            return Ok(None);
        }
        let operation = self.operation()?;
        Ok(Some(Arc::new(ConflictSave {
            root: self.root.clone(),
            path: path.to_owned(),
            limit: self.limit,
            write_queue: self.write_queue.clone(),
            entries,
            operation,
            staged: Mutex::new(None),
        })))
    }

    fn record_save(&mut self, path: &Utf8Path, resolved: bool) -> Result<(), VcsError> {
        check_inside(path)?;
        if resolved {
            let _turn = self.write_queue.as_ref().map(|queue| queue.wait(self.root.as_std_path()));
            self.stage_save(path, true, None)?;
        }
        Ok(())
    }

    fn conflict_style(&self) -> Result<Option<ConflictStyle>, VcsError> {
        let Some(value) = self.repo.config_snapshot().string(CONFLICT_STYLE_KEY) else {
            return Ok(None);
        };
        let bytes: &[u8] = &value;
        // git compares the value case-sensitively.
        match bytes {
            b"merge" => Ok(Some(ConflictStyle::Merge)),
            b"diff3" => Ok(Some(ConflictStyle::Diff3)),
            b"zdiff3" => Ok(Some(ConflictStyle::Zdiff3)),
            _ => Err(VcsError::BadConfig { key: CONFLICT_STYLE_KEY, value: value.to_string() }),
        }
    }
}
