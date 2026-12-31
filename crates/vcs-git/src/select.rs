//! The versions `stage`, `unstage` and `discard` choose between, and the write of a selection
//! into the index (spec §7.6). git alone has an index, so these are its own API, outside
//! [`vcs::Repository`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use camino::{Utf8Path, Utf8PathBuf};
use gix::bstr::BString;
use gix::index::Entry;
use gix::index::entry::{Flags, Mode, Stage, Stat};
use gix::status::plumbing::index_as_worktree::traits::{CompareBlobs, FastEq, ReadData};
use merge_content::{ByteLimit, LimitError};
use vcs::{VcsError, WriteQueue, WriteTurn};

use crate::{GitRepository, backend, git_path};

/// Whether git makes symbolic links in the working tree; true when unset.
const SYMLINKS_KEY: &str = "core.symlinks";

/// What a selection does: which two of git's three versions of a path it chooses between, and
/// which of them takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The index against the working tree, into the index.
    Stage,
    /// `HEAD` against the index, into the index.
    Unstage,
    /// The index against the working tree, into the working tree.
    Discard,
}

/// One version of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Version {
    /// No file: nothing, a directory, or a name `git add -N` noted.
    Absent,
    File {
        bytes: Vec<u8>,
        executable: bool,
    },
    /// A symbolic link and the path it holds.
    Link(PathBuf),
}

impl Version {
    /// Whether it is an executable file.
    #[must_use]
    pub fn executable(&self) -> bool {
        matches!(self, Self::File { executable: true, .. })
    }
}

/// What [`Changes::versions`] finds at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Versions {
    /// The versions before and after the change, in the form of where the selection goes:
    /// git's for the index, through the clean filters, the working tree's for a discard.
    Both([Version; 2]),
    Skipped(Skipped),
}

/// Why a path is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skipped {
    /// The index holds a conflict there.
    Conflict,
    /// A submodule, or another repository inside this one.
    Submodule,
    /// A version is past the size limit.
    TooLarge,
    /// A symbolic link where `core.symlinks` is off.
    Link,
    /// A named pipe, a socket or a device on disk, which git stores no version of.
    Special,
}

/// What a selection puts at a path of the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Absent,
    /// A file with the mode of the version on `side`, 0 before the change and 1 after it, or
    /// of the other version when that side has no file.
    File {
        bytes: Vec<u8>,
        side: usize,
    },
    Link(PathBuf),
}

/// An index with directory entries, as `git sparse-checkout set --sparse-index` writes it.
/// gix cannot compare it with a tree or with the files on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("triad cannot read a sparse index; run git sparse-checkout reapply --no-sparse-index")]
pub struct SparseIndex;

#[derive(Debug, thiserror::Error)]
pub enum SelectError {
    #[error(transparent)]
    Vcs(#[from] VcsError),
    /// Another program staged or reset the path since it was read.
    #[error("{0} changed in the index since it was read; nothing is staged")]
    Changed(Utf8PathBuf),
    /// Another program committed the path, or moved `HEAD` to where it differs.
    #[error("{0} changed in HEAD since it was read; nothing is unstaged")]
    HeadChanged(Utf8PathBuf),
    /// The index would hold `file` as a file and as the directory of `below`.
    #[error("cannot keep both {file} and {below}: {file} would be a file and a directory")]
    Overlap { file: Utf8PathBuf, below: Utf8PathBuf },
}

/// A stage-0 entry: its blob and mode.
pub(crate) type Held = (gix::ObjectId, Mode);

/// The paths an [`Action`] has a change for, over one reading of the index.
pub struct Changes<'r> {
    repo: &'r GitRepository,
    action: Action,
    index: gix::worktree::Index,
    /// `HEAD`'s tree; none before the first commit.
    head: Option<gix::Tree<'r>>,
    paths: Vec<Utf8PathBuf>,
}

impl GitRepository {
    /// The paths `action` has a change for, in path order: all of them, or those at or below
    /// one of `within`, relative to the root. A path given also lists the untracked files
    /// there for [`Action::Stage`], as `git add` takes them; an ignored file is never listed.
    /// A file the index holds where a directory of a path listed is comes with it: the index
    /// cannot hold both.
    ///
    /// # Errors
    ///
    /// [`VcsError`] when the index, `HEAD` or the working tree cannot be read.
    pub fn selectable(
        &self,
        action: Action,
        within: &[Utf8PathBuf],
    ) -> Result<Changes<'_>, VcsError> {
        let index = self.listed_index()?;
        let head = self.head_tree()?;
        let mut paths = match action {
            Action::Unstage => self.staged_paths(head.as_ref(), &index)?,
            Action::Stage | Action::Discard => {
                let untracked = action == Action::Stage && !within.is_empty();
                self.unstaged_paths(untracked, patterns(within, &index), &index)?
            }
        };
        if !within.is_empty() {
            paths = narrowed(&paths, within, &index);
        }
        // A discard has no version to bring back for a name without content.
        if action == Action::Discard {
            paths.retain(|path| {
                let entries = index.entry_range(git_path(path).as_ref());
                entries.is_some_and(|range| {
                    !index.entries()[range]
                        .iter()
                        .any(|entry| entry.flags.contains(Flags::INTENT_TO_ADD))
                })
            });
        }
        Ok(Changes { repo: self, action, index, head, paths: paths.into_iter().collect() })
    }

    /// The paths where the files on disk differ from `head`, the tree of `HEAD`'s commit or
    /// none before the first, in path order: those `head` and the index differ at, and those the index and the disk differ at, untracked files
    /// included and ignored files left out. All of them, or those at or below one of
    /// `within`. The changes read the files on disk as [`Action::Stage`] does.
    pub(crate) fn working_changes<'r>(
        &'r self,
        head: Option<gix::Tree<'r>>,
        within: &[Utf8PathBuf],
    ) -> Result<Changes<'r>, VcsError> {
        let index = self.listed_index()?;
        let mut paths = self.staged_paths(head.as_ref(), &index)?;
        paths.extend(self.unstaged_paths(true, patterns(within, &index), &index)?);
        if !within.is_empty() {
            paths = narrowed(&paths, within, &index);
        }
        let paths = paths.into_iter().collect();
        Ok(Changes { repo: self, action: Action::Stage, index, head, paths })
    }

    /// The index that a listing reads.
    ///
    /// # Errors
    ///
    /// [`SparseIndex`] for a sparse index, and the errors of the read.
    fn listed_index(&self) -> Result<gix::worktree::Index, VcsError> {
        let index = self.repo.index_or_empty().map_err(backend("reading the index"))?;
        if index.is_sparse() {
            return Err(backend("reading the index")(SparseIndex));
        }
        Ok(index)
    }

    /// `HEAD`'s tree; none before the first commit.
    pub(crate) fn head_tree(&self) -> Result<Option<gix::Tree<'_>>, VcsError> {
        self.head_commit()?.map(|commit| self.tree_of(commit.id)).transpose()
    }

    /// The paths that differ between `head` and `index`, and those in conflict, which gix's
    /// comparison passes over.
    fn staged_paths(
        &self,
        head: Option<&gix::Tree<'_>>,
        index: &gix::index::State,
    ) -> Result<BTreeSet<Utf8PathBuf>, VcsError> {
        let tree = head.map_or_else(|| self.repo.empty_tree().id, |tree| tree.id);
        let mut found = Vec::new();
        self.repo
            .tree_index_status(
                &tree,
                index,
                None,
                gix::status::tree_index::TrackRenames::Disabled,
                |change, _, _| {
                    found.push(change.location().to_owned());
                    Ok(std::ops::ControlFlow::Continue(()))
                },
            )
            .map_err(backend("comparing HEAD with the index"))?;
        let conflicts = index
            .entries()
            .iter()
            .filter(|entry| entry.stage() != Stage::Unconflicted)
            .map(|entry| entry.path(index));
        found.iter().map(AsRef::as_ref).chain(conflicts).map(utf8).collect()
    }

    /// The paths `patterns` match that differ between the index and the files on disk, and with
    /// `untracked` those git does not track nor ignore.
    fn unstaged_paths(
        &self,
        untracked: bool,
        patterns: Vec<BString>,
        index: &gix::index::State,
    ) -> Result<BTreeSet<Utf8PathBuf>, VcsError> {
        use gix::config::tree::gitoxide::Pathspec;
        use gix::status::index_worktree::{BuiltinSubmoduleStatus, Options};
        use gix::status::plumbing::index_as_worktree_with_renames::Recorder;

        let mut repo = self.repo.clone();
        // The environment's defaults are for pathspecs a user writes. These name files: taken
        // verbatim, `:(top,literal)` would be part of the name, and in any case they would
        // match other files.
        let mut config = repo.config_snapshot_mut();
        for key in [&Pathspec::LITERAL, &Pathspec::ICASE] {
            config.set_value(key, "false").map_err(backend("setting the status pathspec"))?;
        }
        config.commit().map_err(backend("setting the status pathspec"))?;
        let dirwalk_options = if untracked {
            let options = repo.dirwalk_options().map_err(backend("reading the status"))?;
            Some(options.emit_untracked(gix::dir::walk::EmissionMode::Matching))
        } else {
            None
        };
        // A submodule checked out at another commit than the index records is listed, to be
        // named as skipped. Its own files' changes are no change of this repository's.
        let submodules = gix::status::Submodule::Given {
            ignore: gix::submodule::config::Ignore::Dirty,
            check_dirty: false,
        };
        let submodules = BuiltinSubmoduleStatus::new(repo.clone().into_sync(), submodules)
            .map_err(backend("reading the status"))?;
        let mut changes = Recorder { records: Vec::new() };
        repo.index_worktree_status(
            index,
            patterns,
            &mut changes,
            BoundedComparison(self.limit),
            submodules,
            &mut gix::progress::Discard,
            &std::sync::atomic::AtomicBool::default(),
            Options { dirwalk_options, ..Options::default() },
        )
        .map_err(backend("reading the status"))?;
        changes
            .records
            .iter()
            .filter(|item| item.summary().is_some())
            .map(|item| utf8(item.destination_rela_path()))
            .collect()
    }
}

/// Match the given paths and the tracked files that their directories replace.
fn patterns(within: &[Utf8PathBuf], index: &gix::index::State) -> Vec<BString> {
    const FROM_ROOT: &str = ":(top,literal)";
    if within.iter().any(|path| path.as_str().is_empty()) {
        return Vec::new();
    }
    let replaced = within
        .iter()
        .flat_map(|path| path.ancestors().skip(1))
        .filter(|dir| index.entry_range(git_path(dir).as_ref()).is_some());
    within
        .iter()
        .map(Utf8PathBuf::as_path)
        .chain(replaced)
        .map(|path| {
            let mut pattern = BString::from(FROM_ROOT);
            pattern.extend_from_slice(&git_path(path));
            pattern
        })
        .collect()
}

/// git's comparison, which takes a file past the limit for changed, unread, unless it is as long
/// as the index recorded: a copied or touched file is, and only its content tells.
#[derive(Clone)]
struct BoundedComparison(ByteLimit);

impl CompareBlobs for BoundedComparison {
    type Output = ();

    fn compare_blobs<'a, 'b>(
        &mut self,
        entry: &Entry,
        worktree_blob_size: u64,
        data: impl ReadData<'a>,
        buf: &mut Vec<u8>,
    ) -> gix::Result<Option<Self::Output>> {
        let as_recorded = u64::from(entry.stat.size) == worktree_blob_size;
        if !as_recorded && self.0.check(worktree_blob_size).is_err() {
            return Ok(Some(()));
        }
        FastEq.compare_blobs(entry, worktree_blob_size, data, buf)
    }
}

/// The paths of `changed` at or below one of `within`, and the file `index` holds where a
/// directory of theirs is: the index cannot hold both.
fn narrowed(
    changed: &BTreeSet<Utf8PathBuf>,
    within: &[Utf8PathBuf],
    index: &gix::index::State,
) -> BTreeSet<Utf8PathBuf> {
    let asked = || changed.iter().filter(|path| within.iter().any(|dir| path.starts_with(dir)));
    let replaced = asked()
        .flat_map(|path| path.ancestors().skip(1))
        .filter_map(|dir| changed.get(dir))
        .filter(|file| index.entry_range(git_path(file).as_ref()).is_some());
    asked().chain(replaced).cloned().collect()
}

/// A path git gives, whose directories end in `/`.
pub(crate) fn utf8(path: &gix::bstr::BStr) -> Result<Utf8PathBuf, VcsError> {
    let path = gix::path::from_bstr(path).map_err(backend("reading a status path"))?;
    Utf8PathBuf::from_path_buf(path.into_owned()).map_err(VcsError::NotUtf8)
}

/// A version, or why there is none to choose.
pub(crate) type Found = Result<Version, Skipped>;

impl Changes<'_> {
    #[must_use]
    pub fn paths(&self) -> &[Utf8PathBuf] {
        &self.paths
    }

    /// The index the changes read.
    pub(crate) fn index(&self) -> &gix::index::State {
        &self.index
    }

    /// `HEAD`'s tree; none before the first commit.
    pub(crate) fn head(&self) -> Option<&gix::Tree<'_>> {
        self.head.as_ref()
    }

    /// The versions of `path` the action chooses between.
    ///
    /// # Errors
    ///
    /// [`VcsError`] when one cannot be read, or a filter fails.
    pub fn versions(&self, path: &Utf8Path) -> Result<Versions, VcsError> {
        if is_conflicted(&self.index, path) {
            return Ok(Versions::Skipped(Skipped::Conflict));
        }
        let staged = held(&self.index, path);
        let pair = match self.action {
            Action::Unstage => {
                [self.stored(committed(self.head.as_ref(), path)?)?, self.stored(staged)?]
            }
            Action::Stage => [self.stored(staged)?, self.cleaned(path, staged)?],
            Action::Discard => self.working_pair(path, staged)?,
        };
        Ok(match pair {
            [Ok(before), Ok(after)] => Versions::Both([before, after]),
            [Err(skipped), _] | [_, Err(skipped)] => Versions::Skipped(skipped),
        })
    }

    /// What writes a selection among these changes into the index, for [`Action::Stage`] and
    /// [`Action::Unstage`], and for [`Action::Discard`] checks that the index stays as read.
    ///
    /// # Errors
    ///
    /// [`VcsError`] when `HEAD`'s tree or a file's metadata cannot be read.
    pub fn index_save(&self) -> Result<IndexSave, VcsError> {
        let entries = self
            .paths
            .iter()
            .filter(|path| !is_conflicted(&self.index, path))
            .map(|path| {
                let staged = held(&self.index, path);
                let staged_mode = staged.map(|(_, mode)| mode);
                let committed = match self.action {
                    Action::Unstage => committed(self.head.as_ref(), path)?,
                    Action::Stage | Action::Discard => None,
                };
                let modes = match self.action {
                    Action::Unstage => [committed.map(|(_, mode)| mode), staged_mode],
                    Action::Stage | Action::Discard => {
                        [staged_mode, self.working_mode(path, staged)?]
                    }
                };
                Ok((path.clone(), Known { held: staged, committed, modes }))
            })
            .collect::<Result<_, VcsError>>()?;
        Ok(IndexSave {
            root: self.repo.root.clone(),
            limit: self.repo.limit,
            write_queue: self.repo.write_queue.clone(),
            action: self.action,
            entries: Mutex::new(entries),
        })
    }

    /// The version git stores as `entry`.
    pub(crate) fn stored(&self, entry: Option<Held>) -> Result<Found, VcsError> {
        let Some((id, mode)) = entry else {
            return Ok(Ok(Version::Absent));
        };
        if mode.is_submodule() {
            return Ok(Err(Skipped::Submodule));
        }
        let bytes = match self.repo.blob(id) {
            Ok(bytes) => bytes,
            Err(VcsError::Limit(_)) => return Ok(Err(Skipped::TooLarge)),
            Err(error) => return Err(error),
        };
        if mode != Mode::SYMLINK {
            return Ok(Ok(Version::File { bytes, executable: mode == Mode::FILE_EXECUTABLE }));
        }
        if !self.makes_links() {
            return Ok(Err(Skipped::Link));
        }
        let target = gix::path::from_bstring(bytes).map_err(backend("reading a link"))?;
        Ok(Ok(Version::Link(target)))
    }

    /// The file on disk at `path` as `git add` would store it.
    pub(crate) fn cleaned(&self, path: &Utf8Path, staged: Option<Held>) -> Result<Found, VcsError> {
        let version = match self.on_disk(path)? {
            Ok(Version::File { bytes, executable }) => {
                let executable = if self.repo.trusts_file_mode() {
                    executable
                } else {
                    staged.is_some_and(|(_, mode)| mode == Mode::FILE_EXECUTABLE)
                };
                match self.repo.clean(path, &bytes, &self.index) {
                    Ok(bytes) => Version::File { bytes, executable },
                    Err(error) if is_limit(&error) => return Ok(Err(Skipped::TooLarge)),
                    Err(error) => return Err(error),
                }
            }
            found => return Ok(found),
        };
        Ok(Ok(version))
    }

    /// The staged version as git would check it out, and the file on disk. Without
    /// `core.fileMode` the bit on disk means nothing, and both sides take it.
    fn working_pair(&self, path: &Utf8Path, staged: Option<Held>) -> Result<[Found; 2], VcsError> {
        let after = self.on_disk(path)?;
        let before = match self.stored(staged)? {
            Ok(Version::File { bytes, executable }) => {
                let on_disk = match &after {
                    Ok(Version::File { executable, .. }) if !self.repo.trusts_file_mode() => {
                        Some(*executable)
                    }
                    _ => None,
                };
                match self.repo.smudge(path, &bytes) {
                    Ok(bytes) => {
                        Ok(Version::File { bytes, executable: on_disk.unwrap_or(executable) })
                    }
                    Err(error) if is_limit(&error) => Err(Skipped::TooLarge),
                    Err(error) => return Err(error),
                }
            }
            found => found,
        };
        Ok([before, after])
    }

    /// What the working tree holds at `path`. Behind a link there is nothing: the link is the
    /// tree's entry.
    fn on_disk(&self, path: &Utf8Path) -> Result<Found, VcsError> {
        let fail = || backend("reading a file of the working tree");
        let file = self.repo.root.join(path);
        let Some(metadata) = self.metadata(path)? else {
            return Ok(Ok(Version::Absent));
        };
        if metadata.is_symlink() {
            if !self.makes_links() {
                return Ok(Err(Skipped::Link));
            }
            return std::fs::read_link(&file).map(|to| Ok(Version::Link(to))).map_err(fail());
        }
        if metadata.is_dir() {
            // git lists a directory for a repository inside this one, or where the index holds
            // a file, which a repository can have replaced too.
            let nested = held(&self.index, path).is_none() || is_repository(&file);
            return Ok(if nested { Err(Skipped::Submodule) } else { Ok(Version::Absent) });
        }
        // A read of a named pipe would wait for a writer.
        if !metadata.is_file() {
            return Ok(Err(Skipped::Special));
        }
        match self.repo.limit.read_file(file.as_std_path()) {
            Ok(bytes) => Ok(Ok(Version::File { bytes, executable: is_executable(&metadata) })),
            Err(error) if is_over_limit(&error) => Ok(Err(Skipped::TooLarge)),
            Err(error) => Err(fail()(error)),
        }
    }

    /// The metadata of `path` in the working tree, a link's its own; none behind a link.
    fn metadata(&self, path: &Utf8Path) -> Result<Option<std::fs::Metadata>, VcsError> {
        let of = |path: &Utf8Path| match std::fs::symlink_metadata(self.repo.root.join(path)) {
            Ok(metadata) => Ok(Some(metadata)),
            Err(error) => match error.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Ok(None),
                _ => Err(backend("reading a file's metadata")(error)),
            },
        };
        for dir in path.ancestors().skip(1).filter(|dir| !dir.as_str().is_empty()) {
            if of(dir)?.is_some_and(|found| found.is_symlink()) {
                return Ok(None);
            }
        }
        of(path)
    }

    /// The mode `git add` would give the file on disk at `path`.
    fn working_mode(
        &self,
        path: &Utf8Path,
        staged: Option<Held>,
    ) -> Result<Option<Mode>, VcsError> {
        let Some(metadata) = self.metadata(path)?.filter(|found| !found.is_dir()) else {
            return Ok(None);
        };
        Ok(Some(if metadata.is_symlink() {
            Mode::SYMLINK
        } else if !self.repo.trusts_file_mode() {
            staged.map_or(Mode::FILE, |(_, mode)| mode)
        } else if is_executable(&metadata) {
            Mode::FILE_EXECUTABLE
        } else {
            Mode::FILE
        }))
    }

    fn makes_links(&self) -> bool {
        self.repo.repo.config_snapshot().boolean(SYMLINKS_KEY).unwrap_or(true)
    }
}

impl GitRepository {
    /// `bytes`, git's form of the file at `path`, as a checkout writes it.
    pub(crate) fn smudge(&self, path: &Utf8Path, bytes: &[u8]) -> Result<Vec<u8>, VcsError> {
        use gix::filter::plumbing::driver::apply::{Delay, MaybeDelayed};
        use gix::filter::plumbing::pipeline::convert::{ToWorktreeOutcome, to_worktree};
        let (mut pipeline, _) =
            self.repo.filter_pipeline(None).map_err(backend("loading git's filters"))?;
        let options = to_worktree::Options {
            can_delay: Delay::Forbid,
            unknown_encoding: to_worktree::UnknownEncoding::Fail,
        };
        let outcome = pipeline
            .convert_to_worktree(bytes, git_path(path).as_ref(), options)
            .map_err(backend("running git's smudge filters"))?;
        Ok(match outcome {
            ToWorktreeOutcome::Unchanged(_) => bytes.to_vec(),
            ToWorktreeOutcome::Buffer(converted) => converted.to_vec(),
            // A filter is an external process: its output is bounded as a pipe's is.
            ToWorktreeOutcome::Process(MaybeDelayed::Immediate(reader)) => {
                self.limit.read(reader).map_err(backend("running git's smudge filters"))?
            }
            ToWorktreeOutcome::Process(MaybeDelayed::Delayed(_)) => {
                let source = std::io::Error::other("the filter delayed its answer unasked");
                return Err(backend("running git's smudge filters")(source));
            }
        })
    }
}

/// Whether `dir` is the working tree of a repository, one that cannot be opened included. A
/// bare repository is a directory of files to git.
fn is_repository(dir: &Utf8Path) -> bool {
    let opened = GitRepository::open(dir);
    !matches!(opened, Err(VcsError::NotARepository(_) | VcsError::NoWorkingCopy(_)))
}

/// Whether `error` stopped a read at the [`ByteLimit`].
fn is_over_limit(error: &std::io::Error) -> bool {
    error.get_ref().and_then(|source| source.downcast_ref::<LimitError>()).is_some()
}

/// Whether `error` is a filter's output past the [`ByteLimit`].
fn is_limit(error: &VcsError) -> bool {
    match error {
        VcsError::Limit(_) => true,
        VcsError::Backend { source, .. } => {
            source.downcast_ref::<std::io::Error>().is_some_and(is_over_limit)
        }
        _ => false,
    }
}

cfg_select! {
    unix => {
        /// The permission bit that lets the owner execute a file, the one git reads.
        const OWNER_EXECUTES: u32 = 0o100;

        fn is_executable(metadata: &std::fs::Metadata) -> bool {
            use std::os::unix::fs::PermissionsExt as _;
            metadata.permissions().mode() & OWNER_EXECUTES != 0
        }
    }
    _ => {
        /// Windows files hold no executable bit.
        fn is_executable(_: &std::fs::Metadata) -> bool {
            false
        }
    }
}

/// The entry `head`, `HEAD`'s tree, has at `path`; none for a directory.
pub(crate) fn committed(
    head: Option<&gix::Tree<'_>>,
    path: &Utf8Path,
) -> Result<Option<Held>, VcsError> {
    use gix::object::tree::EntryKind;
    let Some(tree) = head else {
        return Ok(None);
    };
    let entry = tree
        .lookup_entry_by_path(path.as_std_path())
        .map_err(backend("finding a path in a tree"))?;
    Ok(entry.and_then(|entry| {
        let mode = match entry.mode().kind() {
            EntryKind::Blob => Mode::FILE,
            EntryKind::BlobExecutable => Mode::FILE_EXECUTABLE,
            EntryKind::Link => Mode::SYMLINK,
            EntryKind::Commit => Mode::COMMIT,
            EntryKind::Tree => return None,
        };
        Some((entry.object_id(), mode))
    }))
}

/// The stage-0 entry at `path` with content; none for a name `git add -N` noted.
pub(crate) fn held(index: &gix::index::State, path: &Utf8Path) -> Option<Held> {
    index
        .entry_by_path_and_stage(git_path(path).as_ref(), Stage::Unconflicted)
        .filter(|entry| !entry.flags.contains(Flags::INTENT_TO_ADD))
        .map(|entry| (entry.id, entry.mode))
}

fn is_conflicted(index: &gix::index::State, path: &Utf8Path) -> bool {
    index.entry_range(git_path(path).as_ref()).is_some_and(|range| {
        index.entries()[range].iter().any(|entry| entry.stage() != Stage::Unconflicted)
    })
}

/// Refuse an `index` that holds `path` beside a file where one of its directories is, or
/// beside an entry below it. git reads no tree from one. Entries in conflict stay beside
/// others, as git leaves them.
fn check_overlap(index: &gix::index::State, path: &Utf8Path) -> Result<(), SelectError> {
    let whole = |path: &Utf8Path| {
        index.entry_by_path_and_stage(git_path(path).as_ref(), Stage::Unconflicted).is_some()
    };
    if let Some(file) =
        path.ancestors().skip(1).filter(|dir| !dir.as_str().is_empty()).find(|dir| whole(dir))
    {
        return Err(SelectError::Overlap { file: file.to_owned(), below: path.to_owned() });
    }
    let mut prefix = git_path(path);
    prefix.push(b'/');
    let below = index
        .prefixed_entries(prefix.as_ref())
        .into_iter()
        .flatten()
        .find(|entry| entry.stage() == Stage::Unconflicted);
    below.map_or(Ok(()), |entry| {
        Err(SelectError::Overlap { file: path.to_owned(), below: utf8(entry.path(index))? })
    })
}

/// What an [`IndexSave`] holds of one path.
#[derive(Debug, Clone, Copy)]
struct Known {
    /// The entry the index should hold: as it was read, then as the last save left it.
    held: Option<Held>,
    /// For [`Action::Unstage`], the entry `HEAD` had when it was read.
    committed: Option<Held>,
    /// The modes of the versions before and after the change.
    modes: [Option<Mode>; 2],
}

impl Known {
    /// The mode of a file that takes `side`'s.
    fn mode(&self, side: usize) -> Mode {
        let files = |mode: &Mode| matches!(*mode, Mode::FILE | Mode::FILE_EXECUTABLE);
        self.modes[side]
            .filter(files)
            .or_else(|| self.modes.into_iter().flatten().find(files))
            .unwrap_or(Mode::FILE)
    }
}

/// What `entries` holds of `path`, when `index` still holds it so.
fn known(
    entries: &BTreeMap<Utf8PathBuf, Known>,
    index: &gix::index::State,
    path: &Utf8Path,
) -> Result<Known, SelectError> {
    entries
        .get(path)
        .copied()
        .filter(|known| known.held == held(index, path) && !is_conflicted(index, path))
        .ok_or_else(|| SelectError::Changed(path.to_owned()))
}

/// Writes selections into the index, for every save of one window. Each save opens the
/// repository again, under the index's lock.
#[derive(Debug)]
pub struct IndexSave {
    root: Utf8PathBuf,
    limit: ByteLimit,
    write_queue: Option<Arc<dyn WriteQueue>>,
    action: Action,
    entries: Mutex<BTreeMap<Utf8PathBuf, Known>>,
}

/// The index's lock, for a save that writes the working tree: until it drops, no program that
/// takes the lock, as git does, changes the index. It holds the turn of the write queue too.
#[must_use = "the index is free once this drops"]
pub struct IndexHold<'a> {
    // The fields drop in this order: the index is free before the turn ends.
    _lock: gix::lock::File,
    _turn: Option<Box<dyn WriteTurn + 'a>>,
}

impl IndexSave {
    /// Lock the index, and check that it still holds each of `paths` as it was read.
    ///
    /// # Errors
    ///
    /// [`SelectError::Changed`] when it does not, and [`SelectError::Vcs`] when another
    /// program holds the lock or the index cannot be read.
    pub fn hold<'p>(
        &self,
        paths: impl IntoIterator<Item = &'p Utf8Path>,
    ) -> Result<IndexHold<'_>, SelectError> {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let turn = self.write_queue.as_ref().map(|queue| queue.wait(self.root.as_std_path()));
        let repo = GitRepository::open(&self.root)?;
        let lock = repo.lock_index()?;
        let index = repo.fresh_index()?;
        paths.into_iter().try_for_each(|path| known(&entries, &index, path).map(drop))?;
        Ok(IndexHold { _lock: lock, _turn: turn })
    }

    /// Make the index hold `picks`, all in one write. The iterator runs in the turn of the write
    /// queue and under the lock of the index, so it can check the files on disk. An entry
    /// already as picked is not touched, and a path without a pick neither. git compares a
    /// changed entry with the file on disk afresh, since the entry carries no stat of it.
    ///
    /// # Errors
    ///
    /// The first error of `picks`, [`SelectError::Changed`] when the index no longer holds a
    /// picked path as it was read or last saved, [`SelectError::HeadChanged`] when `HEAD` no
    /// longer holds one an unstage chooses from, [`SelectError::Overlap`] when the index would
    /// hold one as a file and as a directory, and [`SelectError::Vcs`] when another program
    /// holds the index's lock or a write fails. The index is then unchanged.
    pub fn save<E: From<SelectError>>(
        &self,
        picks: impl IntoIterator<Item = Result<(Utf8PathBuf, Pick), E>>,
    ) -> Result<(), E> {
        // A panic in another save leaves the last value written, which is still accurate.
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let _turn = self.write_queue.as_ref().map(|queue| queue.wait(self.root.as_std_path()));
        let repo =
            GitRepository::open(&self.root).map_err(SelectError::from)?.with_limit(self.limit);
        let lock = repo.lock_index().map_err(SelectError::from)?;
        let mut index = repo.fresh_index().map_err(SelectError::from)?;
        let head = repo.head_tree().map_err(SelectError::from)?;
        let mut saved = Vec::new();
        for pick in picks {
            let (path, pick) = pick?;
            let known = known(&entries, &index, &path)?;
            if self.action == Action::Unstage
                && committed(head.as_ref(), &path).map_err(SelectError::from)? != known.committed
            {
                return Err(SelectError::HeadChanged(path).into());
            }
            let picked = repo.picked(&pick, known).map_err(SelectError::from)?;
            if picked != known.held {
                saved.push((path, Known { held: picked, ..known }));
            }
        }
        if saved.is_empty() {
            return Ok(());
        }
        let removed: BTreeSet<_> = saved
            .iter()
            .filter(|(_, known)| known.held.is_none())
            .map(|(path, _)| git_path(path))
            .collect();
        index.remove_entries(|_, path, _| removed.contains(path));
        let mut added = Vec::new();
        for (path, known) in &saved {
            let Some((id, mode)) = known.held else {
                continue;
            };
            let name = git_path(path);
            match index.entry_mut_by_path_and_stage(name.as_ref(), Stage::Unconflicted) {
                Some(entry) => {
                    (entry.id, entry.mode, entry.stat) = (id, mode, Stat::default());
                    entry.flags.remove(Flags::INTENT_TO_ADD);
                }
                None => added.push((name, id, mode)),
            }
        }
        for (name, id, mode) in added {
            let name = name.as_ref();
            index.dangerously_push_entry(Stat::default(), id, Flags::empty(), mode, name);
        }
        index.sort_entries();
        for (path, _) in saved.iter().filter(|(_, known)| known.held.is_some()) {
            check_overlap(&index, path)?;
        }
        repo.write_index(index, lock).map_err(SelectError::from)?;
        entries.extend(saved);
        Ok(())
    }
}

impl GitRepository {
    /// The entry `pick` makes, its blob written.
    fn picked(&self, pick: &Pick, known: Known) -> Result<Option<Held>, VcsError> {
        let blob = |bytes: &[u8]| {
            self.repo
                .write_blob(bytes)
                .map(gix::Id::detach)
                .map_err(backend("writing a staged file"))
        };
        Ok(match pick {
            Pick::Absent => None,
            Pick::File { bytes, side } => Some((blob(bytes)?, known.mode(*side))),
            Pick::Link(target) => {
                let target = gix::path::into_bstr(target.as_path())
                    .map_err(backend("writing a staged link"))?;
                let target = gix::path::to_unix_separators_on_windows(target);
                Some((blob(&target)?, Mode::SYMLINK))
            }
        })
    }
}
