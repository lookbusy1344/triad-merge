//! The inputs of `diff PATH`: the working-copy file and its parent revision (spec §6.1).

use std::io;
use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use merge_content::ByteLimit;
use merge_core::text::{DecodeError, Text};
use vcs::{CommitId, EntryKind, RepoKind, Repository, RevSpec, TermContent, Tree, VcsError};
use vcs_jj::{FileVersion, Interdiff, InterdiffSide, JjRepository, Markers, SHORT_ID};

use crate::backend::{self, BACKENDS};
use crate::decode_text;
use crate::dir_diff::{self, Blob, Change, ChangedFile, Content, Difference};
use crate::jj_native;
use crate::repository::{Discovery, RunRepository};

/// What `diff PATH` shows: a revision of the file on the left, the working copy on the right.
#[derive(Debug)]
pub struct NativeDiff {
    /// The file at the revision; empty when the file does not exist there.
    pub left: Text,
    /// The revision the left side shows, which the caller names in its own words.
    pub left_at: LeftAt,
    pub right: PathBuf,
    /// The revision whose conflict jj stores at the path and the left side shows as its
    /// markers, which opens as a merge in its place (spec §7.5.4); none for a file.
    pub conflict: Option<RevSpec>,
}

/// The revision a [`NativeDiff`]'s left side shows, and whether the file exists there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftAt {
    pub revision: Revision,
    pub exists: bool,
}

/// A revision as a window names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revision {
    /// The VCS's label for the revision, such as git's branch or `index`, or else the
    /// revision as given.
    Named(String),
    /// The working copy at a jj operation, by the operation's short ID.
    Operation(String),
}

#[derive(Debug, thiserror::Error)]
pub enum NativeError {
    #[error("cannot find {}: {source}", path.display())]
    Find { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Vcs(#[from] VcsError),
    #[error("{path} at {rev}: {source}")]
    Decode { path: Utf8PathBuf, rev: String, source: DecodeError },
    /// A jj-native option outside a jj repository (spec §1.2).
    #[error("{0} needs a jj repository")]
    NeedsJj(&'static str),
    /// `diff --last-change` on a file that no commit under the working copy changed.
    #[error("no commit before the working copy changed {0}")]
    NeverChanged(Utf8PathBuf),
    /// `diff --last-change` on a file whose latest changes are on parallel branches.
    #[error(
        "several parallel commits last changed {path}: {}. Give the parent of one with --rev: \
         {example}",
        changes.join(", ")
    )]
    ParallelChanges {
        path: Utf8PathBuf,
        /// Each commit's name in the syntax of `--rev`, and its summary.
        changes: Vec<String>,
        /// The parent of the first commit, in the syntax of `--rev`.
        example: String,
    },
}

/// The repository holding `start`, as [`nearest_repo`] finds it from `start` made canonical,
/// opened by its backend at its root.
///
/// # Errors
///
/// [`VcsError::NotARepository`] when `start` does not exist or no ancestor of it is a
/// repository, and for a `.git` that git cannot open; any error from opening the repository.
pub fn discover(start: &Utf8Path) -> Result<Box<dyn Repository>, VcsError> {
    let repo =
        find_from(start.as_std_path()).ok_or_else(|| VcsError::NotARepository(start.to_owned()))?;
    open(&repo, &Discovery::default())
}

/// The repository holding `dir` made canonical, as [`nearest_repo`] finds it; none for a
/// directory that does not exist or is not UTF-8. The root then comes out canonical, so roots
/// compare.
pub(crate) fn find_from(dir: &Path) -> Option<Repo> {
    let canonical = canonical(Utf8Path::from_path(dir)?).ok()?;
    nearest_repo(canonical.as_std_path())
}

/// The repository `repo` names, opened by its backend at its root without searching up. A
/// jj repository takes the user's jj config for its snapshots from `jj_config`, else from
/// the process.
///
/// # Errors
///
/// [`VcsError::NotUtf8`] for a root that is not UTF-8, [`VcsError::NotARepository`] for a
/// `.git` git cannot open, and any error from opening the repository.
pub(crate) fn open(repo: &Repo, discovery: &Discovery) -> Result<Box<dyn Repository>, VcsError> {
    let root =
        Utf8Path::from_path(&repo.root).ok_or_else(|| VcsError::NotUtf8(repo.root.clone()))?;
    backend::of(repo.kind).open(root, discovery)
}

/// A repository found from a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub kind: RepoKind,
    pub root: PathBuf,
}

/// The nearest of `dir` and its ancestors that is a repository root, by the first backend in
/// [`BACKENDS`] that takes it: jj when it holds both `.jj` and `.git`. The one rule that
/// finds a repository: [`RunRepository`](crate::repository::RunRepository) takes its
/// candidates from it, and [`discover`] opens the repository it names.
#[must_use]
pub fn nearest_repo(dir: &Path) -> Option<Repo> {
    dir.ancestors().find_map(|root| {
        BACKENDS
            .iter()
            .find(|backend| backend.is_root(root))
            .map(|backend| Repo { kind: backend.kind(), root: root.to_owned() })
    })
}

/// `path`, which must exist, made canonical as repository roots are.
fn canonical_file(path: &Path) -> Result<Utf8PathBuf, NativeError> {
    let found = |source| NativeError::Find { path: path.to_owned(), source };
    Ok(Utf8PathBuf::from_path_buf(dunce::canonicalize(path).map_err(found)?)
        .map_err(VcsError::NotUtf8)?)
}

/// `path` made absolute with links resolved, in the form repository roots take: on Windows,
/// without the verbatim `\\?\` prefix where the path allows.
fn canonical(path: &Utf8Path) -> std::io::Result<Utf8PathBuf> {
    Utf8PathBuf::from_path_buf(dunce::canonicalize(path)?)
        .map_err(|_| std::io::Error::other("a canonical path that is not UTF-8"))
}

/// Load `path` against `rev`, or against its parent revision without one, from the run's
/// repository, the one holding `path` ([`RunRepository::of_file`]), which stays open for
/// the steps after.
///
/// # Errors
///
/// [`NativeError::Find`] when `path` does not exist, [`NativeError::Vcs`] when no repository
/// holds it or the revision cannot be read, and [`NativeError::Decode`] when the revision's
/// file is not text.
pub fn load(
    repo: &mut RunRepository,
    path: &Path,
    rev: Option<&str>,
) -> Result<NativeDiff, NativeError> {
    let absolute = canonical_file(path)?;
    let discovery = repo.discovery().clone();
    let repo = repo.require()?;
    // Discovery canonicalises, so the root shares `absolute`'s form.
    let relative = absolute
        .strip_prefix(repo.root())
        .map_err(|_| VcsError::OutsideRepository(absolute.clone()))?;
    let (spec, title) = if let Some(expr) = rev {
        (RevSpec::Expr(expr.to_owned()), expr.to_owned())
    } else {
        // The heading's revision chip names the commit (spec §5), so the title holds no ID.
        let parent = repo.default_parent(relative)?;
        let title = parent
            .term
            .label
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| parent.rev.to_string());
        (parent.rev, title)
    };
    read_left(repo, &discovery, relative, &spec, Revision::Named(title), path)
}

/// Load `path` against the parent of the last commit under the working copy that changed it
/// (`diff --last-change`), from the run's repository. The left side is titled by the commit
/// and its VCS's parent suffix. Also returns the parent, the revision the line origins read.
///
/// # Errors
///
/// [`NativeError::NeverChanged`] when no commit changed the file,
/// [`NativeError::ParallelChanges`] when several commits on parallel branches did, and the
/// errors of [`load`].
pub fn load_last_change(
    repo: &mut RunRepository,
    path: &Path,
) -> Result<(NativeDiff, RevSpec), NativeError> {
    let absolute = canonical_file(path)?;
    let discovery = repo.discovery().clone();
    let repo = repo.require()?;
    let relative = absolute
        .strip_prefix(repo.root())
        .map_err(|_| VcsError::OutsideRepository(absolute.clone()))?;
    let changes = repo.last_changes(relative)?;
    let change = match changes.as_slice() {
        [] => return Err(NativeError::NeverChanged(relative.to_owned())),
        [change] => change,
        [first, ..] => {
            let example = repo.before(first)?.name;
            let changes = changes
                .iter()
                .map(|id| {
                    let name = repo.name_of(id)?;
                    Ok(match repo.describe(id)?.change.summary {
                        Some(summary) => format!("{name} {summary}"),
                        None => name,
                    })
                })
                .collect::<Result<_, VcsError>>()?;
            return Err(NativeError::ParallelChanges {
                path: relative.to_owned(),
                changes,
                example,
            });
        }
    };
    let vcs::Pinned { name, rev } = repo.before(change)?;
    let diff = read_left(repo, &discovery, relative, &rev, Revision::Named(name), path)?;
    Ok((diff, rev))
}

/// Load `path` against the working-copy commit at the jj operation `op` names (`diff
/// --op`), from the run's repository. Also returns the commit, the revision the line
/// origins read. A version jj records as a conflict shows with its markers in the style jj
/// writes them to disk, so that they align with the working-copy file.
///
/// # Errors
///
/// [`NativeError::NeedsJj`] outside a jj repository; [`NativeError::Vcs`] for an operation
/// jj cannot resolve; and the errors of [`load`].
pub fn load_at_operation(
    repo: &mut RunRepository,
    path: &Path,
    op: &str,
) -> Result<(NativeDiff, vcs::CommitId), NativeError> {
    let absolute = canonical_file(path)?;
    let discovery = repo.discovery().clone();
    let root = repo.require()?.root().as_std_path().to_owned();
    let jj = jj_native::jj_at(&root, &discovery)?.ok_or(NativeError::NeedsJj("diff --op"))?;
    let relative = absolute
        .strip_prefix(jj.root())
        .map_err(|_| VcsError::OutsideRepository(absolute.clone()))?;
    let (short, commit) = jj.working_copy_at(op)?;
    let VersionSide { text: left, at: left_at } =
        version_side(&jj, relative, &short, &commit, Markers::OnDisk, discovery.limit())?;
    let conflict = jj.conflict_at(&commit, relative)?.map(|_| RevSpec::Commit(commit.clone()));
    Ok((NativeDiff { left, left_at, right: path.to_owned(), conflict }, commit))
}

/// A file in the working-copy commit at a jj operation.
#[derive(Debug)]
pub struct VersionSide {
    /// Empty when no file is there.
    pub text: Text,
    pub at: LeftAt,
}

/// What a version of a file changed: the version it replaced, none for the oldest in the
/// operation log, and the version.
#[derive(Debug)]
pub struct VersionChange {
    pub before: Option<VersionSide>,
    pub after: VersionSide,
}

/// What `version` changed in `path`, relative to `root`, the jj repository's root. Both sides
/// are read from commits, so the file on disk plays no part. A conflict shows with jj's
/// `snapshot` markers.
///
/// # Errors
///
/// [`NativeError::NeedsJj`] when `root` holds no jj repository; [`NativeError::Vcs`] when
/// `path` is not UTF-8 or a commit cannot be read; [`NativeError::Decode`] when a side is not text.
pub fn load_version(
    root: &Path,
    path: &Path,
    version: &FileVersion,
    discovery: &Discovery,
) -> Result<VersionChange, NativeError> {
    let path = utf8(path)?;
    let jj = jj_native::jj_at(root, discovery)?.ok_or(NativeError::NeedsJj("history"))?;
    let side = |operation: &str, commit: &CommitId| {
        version_side(&jj, path, operation, commit, Markers::Snapshot, discovery.limit())
    };
    Ok(VersionChange {
        before: version
            .previous
            .as_ref()
            .map(|previous| side(&previous.operation, &previous.commit))
            .transpose()?,
        after: side(&version.operation, &version.commit)?,
    })
}

/// `path` in `commit`, the working-copy commit at the operation of full ID `operation`, a
/// conflict written in the `markers` style.
fn version_side(
    jj: &JjRepository,
    path: &Utf8Path,
    operation: &str,
    commit: &CommitId,
    markers: Markers,
    limit: ByteLimit,
) -> Result<VersionSide, NativeError> {
    let found = match jj.version_content(path, commit, markers)? {
        InterdiffSide::File(bytes) => Some(bytes),
        InterdiffSide::Absent | InterdiffSide::Other => None,
    };
    let short = operation.chars().take(SHORT_ID).collect();
    let at = LeftAt { revision: Revision::Operation(short), exists: found.is_some() };
    let text = decode_text(found.unwrap_or_default(), limit).map_err(|source| {
        NativeError::Decode { path: path.to_owned(), rev: commit.to_string(), source }
    })?;
    Ok(VersionSide { text, at })
}

/// A file `absorb` listed, as its hunks compare it.
#[derive(Debug)]
pub struct AbsorbedFile {
    /// The file in the parents of the listed `@`.
    pub parents: Text,
    /// The file in the listed `@`; none when `@` deletes it.
    pub at: Option<Text>,
    /// The file's path in the working copy, whether or not it exists.
    pub path: PathBuf,
    /// The listed `@` is still the working copy's commit.
    pub current: bool,
}

/// `path`, relative to the root of the run's repository, in `at`, the `@` whose hunks
/// `absorb` or `split` listed, or git's snapshot that `split` listed, and in its parents.
/// Both are read from the commits, so the hunks' lines hold whatever the working copy has
/// become since.
///
/// # Errors
///
/// [`NativeError::Vcs`] when either commit cannot be read; [`NativeError::Decode`] when a
/// side is not text.
pub fn load_absorbed(
    repo: &mut RunRepository,
    at: &CommitId,
    path: &Utf8Path,
) -> Result<AbsorbedFile, NativeError> {
    let limit = repo.discovery().limit();
    let repo = repo.require()?;
    let parents = match repo.kind() {
        RepoKind::Jj => Some(RevSpec::Expr(format!("parents({at})"))),
        // `at` is split's snapshot of the files on disk, on `HEAD`; it has no parent before
        // the first commit.
        RepoKind::Git => repo.parents(at)?.into_iter().next().map(RevSpec::Commit),
    };
    let text = |rev: &RevSpec| {
        let decode = |bytes| {
            decode_text(bytes, limit).map_err(|source| NativeError::Decode {
                path: path.to_owned(),
                rev: rev.to_string(),
                source,
            })
        };
        repo.file_at(path, rev)?.map(decode).transpose()
    };
    let parents = match parents {
        Some(parents) => text(&parents)?,
        None => None,
    };
    Ok(AbsorbedFile {
        // `absorb` lists only files the parents hold; `split` lists added files too.
        parents: parents.unwrap_or_else(|| Text::from_utf8(String::new())),
        at: text(&RevSpec::Commit(at.clone()))?,
        path: repo.root().join(path).into_std_path_buf(),
        current: repo.working_copy_id()?.as_ref() == Some(at),
    })
}

/// `relative` at `spec` on the left, shown as `revision`, against the working-copy file
/// `path`. A conflict of files in jj shows with its markers, as `jj diff` shows it.
fn read_left(
    repo: &dyn Repository,
    discovery: &Discovery,
    relative: &Utf8Path,
    spec: &RevSpec,
    revision: Revision,
    path: &Path,
) -> Result<NativeDiff, NativeError> {
    let (found, conflict) = match repo.file_at(relative, spec) {
        Err(conflicted @ VcsError::Conflicted { .. }) => {
            let markers = conflict_markers(repo, discovery, relative, spec)?.ok_or(conflicted)?;
            (Some(markers), Some(spec.clone()))
        }
        found => (found?, None),
    };
    let left_at = LeftAt { revision, exists: found.is_some() };
    let bytes = found.unwrap_or_default();
    let left = decode_text(bytes, discovery.limit()).map_err(|source| NativeError::Decode {
        path: relative.to_owned(),
        rev: spec.to_string(),
        source,
    })?;
    Ok(NativeDiff { left, left_at, right: path.to_owned(), conflict })
}

/// `relative` at `spec`, conflicted there, written with jj's markers; `None` for a conflict
/// that is not of files alone, and for git, whose commits hold no conflicts.
fn conflict_markers(
    repo: &dyn Repository,
    discovery: &Discovery,
    relative: &Utf8Path,
    spec: &RevSpec,
) -> Result<Option<Vec<u8>>, NativeError> {
    let Some(jj) = jj_native::jj_at(repo.root().as_std_path(), discovery)? else {
        return Ok(None);
    };
    Ok(match jj.content_at(relative, spec)? {
        InterdiffSide::File(bytes) => Some(bytes),
        InterdiffSide::Absent | InterdiffSide::Other => None,
    })
}

/// The working copy's changed files, as `diff` with no path lists them (spec §6.1).
#[derive(Debug)]
pub struct Listing {
    pub against: Against,
    pub files: Vec<ChangedFile>,
}

/// What a [`Listing`] compared the working copy with.
#[derive(Debug, Clone)]
pub struct Against {
    /// The repository's root, which the paths are relative to.
    pub root: PathBuf,
    /// The revision as given, or the parent revision's name, which titles show.
    pub rev: String,
    /// The commits `rev` named at the listing, by full ID: a listed file loads from them
    /// though `rev` names others since. The empty tree before git's first commit.
    pinned: RevSpec,
}

impl Against {
    /// The commit the listing compared with, by full ID; `None` for the empty tree and for a
    /// merge of several, whose lines no one commit's history holds.
    #[must_use]
    pub fn pinned(&self) -> Option<&str> {
        match &self.pinned {
            RevSpec::Expr(expr) => Some(expr),
            RevSpec::Commit(id) => Some(id.as_str()),
            RevSpec::Index | RevSpec::Merge(_) | RevSpec::Empty => None,
        }
    }
}

/// The files that differ between `rev`, or the parent revision without one, and the working
/// copy, from the run's repository. jj snapshots the working copy first, as its commands do;
/// git compares the files on disk, staged or not, and leaves untracked files out. The parent
/// is jj's `@-` and git's `HEAD`, or the empty tree before git's first commit: a staged change
/// counts, so the index is no parent here. Each candidate the VCS lists is compared by bytes,
/// so a change to the executable bit alone, or a staged change undone on disk, is left out. A
/// path that holds a directory holds no file there, unless the working copy holds a submodule
/// at it: git's index, jj's working-copy commit. A symlink, a submodule or a conflict is
/// [`Content::Special`]. The revision is resolved once, so the listing reads one tree.
///
/// # Errors
///
/// [`NativeError::Vcs`] when no repository is found, the snapshot fails, or the revision or
/// a file cannot be read; [`NativeError::Find`] when a file on disk cannot be read.
pub fn changed_files(repo: &mut RunRepository, rev: Option<&str>) -> Result<Listing, NativeError> {
    let discovery = repo.discovery().clone();
    let limit = discovery.limit();
    let repo = repo.require_mut()?;
    repo.snapshot()?;
    let repo: &dyn Repository = repo;
    let vcs::Pinned { name: rev, rev: pinned } = match rev {
        Some(rev) => repo.pin(rev)?,
        None => repo.default_base()?,
    };
    let root = repo.root().as_std_path().to_owned();
    let before = repo.tree(&pinned)?;
    let working = repo.working_tree()?;
    let mut listed = Vec::new();
    for path in repo.changed_paths(&pinned)? {
        let at = match before.entry(&path) {
            Ok(TermContent::File { bytes, .. }) => Side::File(bytes),
            Ok(TermContent::Absent | TermContent::Other(EntryKind::Directory)) => Side::Absent,
            Ok(TermContent::Other(EntryKind::Symlink | EntryKind::Submodule)) => Side::Special,
            Err(VcsError::Conflicted { .. }) => conflict_markers(repo, &discovery, &path, &pinned)?
                .map_or(Side::Special, Side::File),
            Err(error) => return Err(error.into()),
        };
        let now = match on_disk(&root.join(&path), limit)? {
            Side::Absent if holds_submodule(working.as_ref(), &path)? => Side::Special,
            side => side,
        };
        if let Some((change, content, blob)) = compared(at, now)? {
            listed.push((ChangedFile { path: path.into_std_path_buf(), change, content }, blob));
        }
    }
    let files = dir_diff::with_rewrites(listed, limit, |file| {
        let path = root.join(&file.path);
        if file.change != Change::Deleted {
            return limit.read_file(&path).map_err(|source| NativeError::Find { path, source });
        }
        let relative =
            Utf8Path::from_path(&file.path).ok_or_else(|| VcsError::NotUtf8(file.path.clone()))?;
        let not_found = || NativeError::Find { path, source: io::ErrorKind::NotFound.into() };
        match before.entry(relative) {
            Ok(TermContent::File { bytes, .. }) => Ok(bytes),
            Ok(TermContent::Absent | TermContent::Other(_)) => Err(not_found()),
            Err(VcsError::Conflicted { .. }) => {
                conflict_markers(repo, &discovery, relative, &pinned)?.ok_or_else(not_found)
            }
            Err(error) => Err(error.into()),
        }
    })?;
    Ok(Listing { against: Against { root, rev, pinned }, files })
}

/// What `diff --since` lists: an earlier version of a change, rebased onto the change's
/// parents, against the change (spec §7.5.4).
#[derive(Debug, Clone)]
pub struct InterdiffListing {
    /// The repository's root, which the paths are relative to.
    pub root: PathBuf,
    pub interdiff: Interdiff,
    pub files: Vec<ChangedFile>,
}

/// The files that differ between the version of a change `since` names, rebased onto the
/// parents of the commit `rev` names (default `@`), and that commit, in the jj repository
/// holding `cwd`, with renames and copies paired as [`changed_files`] pairs them. The
/// working copy is snapshotted first.
///
/// # Errors
///
/// [`NativeError::NeedsJj`] in a git repository; [`NativeError::Vcs`] outside any
/// repository, for a revision that names no commit or several, or when the trees cannot be
/// read.
pub fn interdiff(
    cwd: &Path,
    since: &str,
    rev: Option<&str>,
    discovery: &Discovery,
) -> Result<InterdiffListing, NativeError> {
    let mut repo = jj_native::jj_at(cwd, discovery)?.ok_or(NativeError::NeedsJj("diff --since"))?;
    let interdiff = repo.interdiff(since, rev.unwrap_or(jj_native::WORKING_COPY))?;
    interdiff_listing(&repo, interdiff, discovery)
}

/// [`interdiff`] of two commits of one change named by ID: `since` against `current`. Reads
/// only, so a window that listed `current` lists against it while the change moves on.
///
/// # Errors
///
/// As [`interdiff`], and [`NativeError::Vcs`] when the repository holds either commit no
/// longer.
pub fn interdiff_of(
    cwd: &Path,
    since: &CommitId,
    current: &CommitId,
    discovery: &Discovery,
) -> Result<InterdiffListing, NativeError> {
    let repo = jj_native::jj_at(cwd, discovery)?.ok_or(NativeError::NeedsJj("evolog"))?;
    let interdiff = repo.interdiff_of(since, current)?;
    interdiff_listing(&repo, interdiff, discovery)
}

/// The files that the commit `id` changes against its parents, in the jj repository holding
/// `cwd`. Reads only, so `id` can be the commit of a dry run.
///
/// # Errors
///
/// As [`interdiff_of`].
pub fn changes_of(
    cwd: &Path,
    id: &CommitId,
    discovery: &Discovery,
) -> Result<InterdiffListing, NativeError> {
    let repo = jj_native::jj_at(cwd, discovery)?.ok_or(NativeError::NeedsJj("converge"))?;
    let interdiff = repo.changes_of(id)?;
    interdiff_listing(&repo, interdiff, discovery)
}

/// The files `interdiff` changes, with renames and copies paired.
fn interdiff_listing(
    repo: &JjRepository,
    interdiff: Interdiff,
    discovery: &Discovery,
) -> Result<InterdiffListing, NativeError> {
    let listed = interdiff_changes(repo, &interdiff)?;
    let files = dir_diff::with_rewrites(listed, discovery.limit(), |file| {
        let path =
            Utf8Path::from_path(&file.path).ok_or_else(|| VcsError::NotUtf8(file.path.clone()))?;
        let [old, new] = repo.interdiff_sides(&interdiff, path)?;
        match if file.change == Change::Deleted { old } else { new } {
            InterdiffSide::File(bytes) => Ok(bytes),
            InterdiffSide::Absent | InterdiffSide::Other => Err(NativeError::Find {
                path: file.path.clone(),
                source: io::ErrorKind::NotFound.into(),
            }),
        }
    })?;
    Ok(InterdiffListing { root: repo.root().as_std_path().to_owned(), interdiff, files })
}

/// Which of `versions`, earlier commits of one change, differ in no file from its commit
/// `current`, as [`interdiff`] lists them, in order: the evolog window mutes those
/// (spec §7.5.4). The working copy is snapshotted once, first.
///
/// # Errors
///
/// As [`interdiff`].
pub fn unchanged_since(
    cwd: &Path,
    versions: &[CommitId],
    current: &CommitId,
    discovery: &Discovery,
) -> Result<Vec<bool>, NativeError> {
    let mut repo = jj_native::jj_at(cwd, discovery)?.ok_or(NativeError::NeedsJj("evolog"))?;
    repo.snapshot()?;
    versions
        .iter()
        .map(|since| {
            let interdiff = repo.interdiff_of(since, current)?;
            Ok(interdiff_changes(&repo, &interdiff)?.is_empty())
        })
        .collect()
}

/// Each path whose value differs across `interdiff`, as [`interdiff`] lists it before
/// renames pair, with its blob.
fn interdiff_changes(
    repo: &JjRepository,
    interdiff: &Interdiff,
) -> Result<Vec<dir_diff::Listed>, NativeError> {
    let side = |side: InterdiffSide| match side {
        InterdiffSide::Absent => Side::Absent,
        InterdiffSide::File(bytes) => Side::File(bytes),
        InterdiffSide::Other => Side::Special,
    };
    let mut listed = Vec::new();
    for path in repo.interdiff_paths(interdiff)? {
        let [old, new] = repo.interdiff_sides(interdiff, &path)?;
        if let Some((change, content, blob)) = compared(side(old), side(new))? {
            listed.push((ChangedFile { path: path.into_std_path_buf(), change, content }, blob));
        }
    }
    Ok(listed)
}

/// The two sides of `from` and `to`, a file [`interdiff`] listed, relative to the
/// repository's root `root`: `from` in the rebased earlier version, `to` in the change. The
/// two differ for a rename. None for a side without the file.
///
/// # Errors
///
/// [`NativeError::NeedsJj`] when `root` holds no jj repository; [`NativeError::Vcs`] when a
/// path is not UTF-8 or the trees cannot be read; [`NativeError::Decode`] when a side is not
/// text.
pub fn load_interdiff(
    root: &Path,
    interdiff: &Interdiff,
    from: &Path,
    to: &Path,
    discovery: &Discovery,
) -> Result<[Option<Text>; 2], NativeError> {
    let repo = jj_native::jj_at(root, discovery)?.ok_or(NativeError::NeedsJj("diff --since"))?;
    interdiff_texts(&repo, interdiff, utf8(from)?, utf8(to)?, discovery.limit())
}

/// The bytes of an interdiff's file, as [`load_interdiff`] reads its sides, undecoded. The
/// image window reads an image's sides with it.
///
/// # Errors
///
/// As [`load_interdiff`], but no side fails to decode.
pub fn interdiff_bytes(
    root: &Path,
    interdiff: &Interdiff,
    from: &Path,
    to: &Path,
    discovery: &Discovery,
) -> Result<[Option<Vec<u8>>; 2], NativeError> {
    let repo = jj_native::jj_at(root, discovery)?.ok_or(NativeError::NeedsJj("diff --since"))?;
    let [old, _] = repo.interdiff_sides(interdiff, utf8(from)?)?;
    let [_, new] = repo.interdiff_sides(interdiff, utf8(to)?)?;
    Ok([old, new].map(|side| match side {
        InterdiffSide::File(bytes) => Some(bytes),
        InterdiffSide::Absent | InterdiffSide::Other => None,
    }))
}

fn utf8(path: &Path) -> Result<&Utf8Path, VcsError> {
    Utf8Path::from_path(path).ok_or_else(|| VcsError::NotUtf8(path.to_owned()))
}

/// `from` in the rebased earlier version and `to` in the change, as text.
fn interdiff_texts(
    repo: &JjRepository,
    interdiff: &Interdiff,
    from: &Utf8Path,
    to: &Utf8Path,
    limit: ByteLimit,
) -> Result<[Option<Text>; 2], NativeError> {
    let [old, _] = repo.interdiff_sides(interdiff, from)?;
    let [_, new] = repo.interdiff_sides(interdiff, to)?;
    let text = |side: InterdiffSide, path: &Utf8Path, commit: &CommitId| match side {
        InterdiffSide::File(bytes) => decode_text(bytes, limit).map(Some).map_err(|source| {
            NativeError::Decode { path: path.to_owned(), rev: commit.to_string(), source }
        }),
        InterdiffSide::Absent | InterdiffSide::Other => Ok(None),
    };
    Ok([text(old, from, &interdiff.old)?, text(new, to, &interdiff.new)?])
}

/// One file of an interdiff: its path relative to the repository's root, and its two sides
/// as [`load_interdiff`] gives them.
#[derive(Debug, Clone)]
pub struct InterdiffFile {
    /// The repository's root, which `path` is relative to.
    pub root: PathBuf,
    pub interdiff: Interdiff,
    pub path: Utf8PathBuf,
    pub texts: [Option<Text>; 2],
}

/// `diff PATH --since OLD [-r REV]` (spec §7.5.4): `path`, relative to `cwd`, in the
/// interdiff of the jj repository holding `cwd`.
///
/// # Errors
///
/// [`NativeError::Vcs`] for a path outside the repository; and the errors of [`interdiff`] and [`load_interdiff`].
pub fn interdiff_path(
    cwd: &Path,
    path: &Path,
    since: &str,
    rev: Option<&str>,
    discovery: &Discovery,
) -> Result<InterdiffFile, NativeError> {
    let mut repo = jj_native::jj_at(cwd, discovery)?.ok_or(NativeError::NeedsJj("diff --since"))?;
    let absolute = crate::resolve::absolute(&cwd.join(path))?;
    let relative = absolute
        .strip_prefix(repo.root())
        .map_err(|_| VcsError::OutsideRepository(absolute.clone()))?
        .to_owned();
    let interdiff = repo.interdiff(since, rev.unwrap_or(jj_native::WORKING_COPY))?;
    let texts = interdiff_texts(&repo, &interdiff, &relative, &relative, discovery.limit())?;
    let root = repo.root().as_std_path().to_owned();
    Ok(InterdiffFile { root, interdiff, path: relative, texts })
}

/// Whether `working` holds a submodule at `path`. A conflict there holds none.
fn holds_submodule(working: &dyn Tree, path: &Utf8Path) -> Result<bool, VcsError> {
    match working.entry(path) {
        Ok(entry) => Ok(entry == TermContent::Other(EntryKind::Submodule)),
        Err(VcsError::Conflicted { .. }) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Load a file [`changed_files`] listed: `left` from the commits `against` pinned, against
/// `right` on disk, both relative to the repository's root. The two differ for a rename. The
/// file on disk may no longer exist.
///
/// # Errors
///
/// [`NativeError::Vcs`] when `left` is not UTF-8 or the revision cannot be read, and
/// [`NativeError::Decode`] when the revision's file is not text.
pub fn load_listed(
    repo: &mut RunRepository,
    against: &Against,
    left: &Path,
    right: &Path,
) -> Result<NativeDiff, NativeError> {
    let path = Utf8Path::from_path(left).ok_or_else(|| VcsError::NotUtf8(left.to_owned()))?;
    let revision = Revision::Named(against.rev.clone());
    let discovery = repo.discovery().clone();
    let right = against.root.join(right);
    read_left(repo.require()?, &discovery, path, &against.pinned, revision, &right)
}

/// The bytes of a file [`changed_files`] listed, at the commits `against` pinned: `left`,
/// relative to the repository's root. None when the file does not exist there. The image
/// window reads an image's left side with it.
///
/// # Errors
///
/// [`NativeError::Vcs`] when `left` is not UTF-8, the revision cannot be read, or the file is
/// conflicted there.
pub fn listed_bytes(
    repo: &mut RunRepository,
    against: &Against,
    left: &Path,
) -> Result<Option<Vec<u8>>, NativeError> {
    let path = Utf8Path::from_path(left).ok_or_else(|| VcsError::NotUtf8(left.to_owned()))?;
    Ok(repo.require()?.file_at(path, &against.pinned)?)
}

/// What a path holds on one side of a listing.
enum Side {
    Absent,
    File(Vec<u8>),
    /// No regular file: a symlink, a submodule, a conflict, a device.
    Special,
}

/// What `path` holds on disk, a file read within `limit`. A directory holds no file at its
/// path.
fn on_disk(path: &Path, limit: ByteLimit) -> Result<Side, NativeError> {
    let find = |source| NativeError::Find { path: path.to_owned(), source };
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => limit.read_file(path).map(Side::File).map_err(find),
        Ok(meta) if meta.is_dir() => Ok(Side::Absent),
        Ok(_) => Ok(Side::Special),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Side::Absent),
        Err(error) => Err(find(error)),
    }
}

/// How a path changed from `before` to `after`, and the blob of a regular file on one side
/// only, or of a modified path's regular file after; `None` when it did not change.
///
/// # Errors
///
/// [`VcsError::Backend`] when a blob ID cannot be computed.
fn compared(before: Side, after: Side) -> Result<Option<Difference>, VcsError> {
    let content = |side: &Side| match side {
        Side::File(bytes) => dir_diff::decoded(bytes),
        Side::Absent | Side::Special => Content::Special,
    };
    let blob = |side: &Side| match side {
        Side::File(bytes) => Blob::of(bytes).map(Some),
        Side::Absent | Side::Special => Ok(None),
    };
    Ok(match (before, after) {
        (Side::Absent, Side::Absent) => None,
        (Side::File(a), Side::File(b)) if a == b => None,
        (Side::Absent, side) => Some((Change::Added, content(&side), blob(&side)?)),
        (side, Side::Absent) => Some((Change::Deleted, content(&side), blob(&side)?)),
        (a, b) => Some((Change::Modified, content(&a).both(content(&b)), blob(&b)?)),
    })
}
