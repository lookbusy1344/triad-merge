//! The inputs of `resolve`: a conflict read straight from the repository, or else from the
//! file's conflict markers (spec §7.4).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use camino::{Utf8Path, Utf8PathBuf};
use merge_content::ByteLimit;
use merge_core::document::{
    CommandError, LabelCountError, Labels, MergeDocument, MergeOptions, Output,
};
use merge_core::earlier::Earlier;
use merge_core::markers::{self, MarkerError, Parsed};
use merge_core::merge3::{Inputs, Semantics, ShapeError};
use merge_core::text::{DecodeError, Encoding, Text};
use merge_syntax::language::Language;
use vcs::{
    CommitId, ConflictTerm, EntryKind, RepoKind, Repository, RevSpec, TermContent, VcsError,
};
use vcs_jj::{Freshness, Interdiff, JjRepository, NumberedLabel, Rewrite};

use crate::backend;
use crate::jj_native::EarlierSource;
use crate::repo_path::PathError;
use crate::repository::{Discovery, RunRepository};
use crate::stamp::Stamp;
use crate::{
    DocumentError, EncodedOutput, ExitCode, MarkerLimitError, Recorded, SaveError, WriteError,
    decode_text, io,
};

/// A conflict, loaded as a merge's inputs.
#[derive(Debug)]
pub struct Loaded {
    /// The conflicted path, relative to the repository root, or to the working directory
    /// outside a repository.
    pub path: Utf8PathBuf,
    /// Where the result goes.
    pub destination: Destination,
    pub inputs: Inputs,
    /// Each term's title, or empty without one.
    pub labels: Labels,
    /// The repository holding the file; none outside one.
    pub repo: Option<RepoKind>,
    /// The shortest markers the VCS reads back as this conflict: jj's length for the file.
    /// None when any length does.
    pub marker_length: Option<usize>,
    /// The conflict each parent commit holds at the path, for `resolve -r` (spec §7.5.1):
    /// the merge window draws the conflicts the commit inherits in their own tone.
    pub parents: Vec<Inputs>,
    /// The limit each term was read within, which the conflict markers also keep to.
    pub limit: ByteLimit,
}

/// Where a merge's result goes.
#[derive(Debug, Clone)]
pub enum Destination {
    /// A file, absolute for a conflict `resolve` loaded. Each save is recorded in the VCS
    /// when `record` is given: none outside a repository, and none for a file git holds no
    /// conflict for.
    File { path: PathBuf, record: Option<Record> },
    /// A jj commit's conflict (`resolve -r`): each save writes the result into the commit.
    Commit(InCommit),
    /// The path a diff editor selects changes of: each save makes it a file or a link, or
    /// leaves nothing there.
    Selection(crate::edit::Target),
}

impl Destination {
    /// The file at `path`, its saves recorded nowhere.
    #[must_use]
    pub fn file_at(path: impl Into<PathBuf>) -> Self {
        Self::File { path: path.into(), record: None }
    }

    /// The file a save writes; none for a commit.
    #[must_use]
    pub fn file(&self) -> Option<&Path> {
        match self {
            Self::File { path, .. } => Some(path),
            Self::Selection(target) => Some(target.output()),
            Self::Commit(_) => None,
        }
    }

    /// The path that names the result: the file, or the conflicted path in the commit,
    /// relative to the repository root.
    #[must_use]
    pub fn name(&self) -> &Path {
        match self {
            Self::File { path, .. } => path,
            Self::Selection(target) => target.output(),
            Self::Commit(commit) => commit.path.as_std_path(),
        }
    }

    /// The VCS's conflict a save to the file is recorded in.
    #[must_use]
    pub fn record(&self) -> Option<&Record> {
        match self {
            Self::File { record, .. } => record.as_ref(),
            Self::Commit(_) | Self::Selection(_) => None,
        }
    }

    /// Where a merge into this destination looks for earlier resolutions (spec §7.5.5): a
    /// jj commit's conflict, or a jj working-copy conflict a save records. None for git, a
    /// file no VCS records, or `repo` other than jj.
    #[must_use]
    pub fn earlier_source(&self, repo: Option<RepoKind>) -> Option<EarlierSource> {
        match (self, repo) {
            (Self::Commit(commit), _) => Some(EarlierSource {
                root: commit.root.clone(),
                path: commit.path.clone(),
                commit: Some(commit.id.clone()),
                discovery: commit.discovery.clone(),
            }),
            (Self::File { record: Some(record), .. }, Some(RepoKind::Jj)) => Some(EarlierSource {
                root: record.root.clone(),
                path: record.path.clone(),
                commit: None,
                discovery: record.discovery.clone(),
            }),
            (Self::File { .. } | Self::Selection(_), _) => None,
        }
    }

    /// The jj commit each save writes into; none for a file.
    #[must_use]
    pub fn in_commit(&self) -> Option<&InCommit> {
        match self {
            Self::File { .. } | Self::Selection(_) => None,
            Self::Commit(commit) => Some(commit),
        }
    }
}

/// The VCS's record of one working-tree file, which takes in each save of it (spec §7.4):
/// git stages a resolved file of its conflict, jj snapshots the working copy, whether or
/// not it holds a conflict at the path.
#[derive(Debug, Clone)]
pub struct Record {
    /// The repository's root.
    root: Utf8PathBuf,
    /// The conflicted path, relative to the root.
    path: Utf8PathBuf,
    discovery: Discovery,
    save: Option<Arc<dyn vcs::ConflictSave>>,
    /// A side of the conflict holds no file, so a resolution without text is the deletion.
    deletable: bool,
    /// What the last save of this merge wrote to the file. Every copy of the record shares it,
    /// so a save run on a copy sets it for all.
    written: Arc<Mutex<Stamp>>,
}

/// A jj commit's conflict that `resolve -r` opened: each save writes the result into the
/// commit (spec §7.4).
#[derive(Debug, Clone)]
pub struct InCommit {
    /// The repository's root.
    root: Utf8PathBuf,
    /// The conflicted path, relative to the root.
    path: Utf8PathBuf,
    discovery: Discovery,
    /// The commit the conflict was read from: saved markers parse against its terms.
    id: CommitId,
    /// What the change must hold at the path for a save to go in: `id` before any save,
    /// then the commit the last save wrote. Every copy of the record shares it, so a save
    /// run on a copy moves it for all.
    held: Arc<Mutex<CommitId>>,
    /// The shortest markers jj parses back as this conflict.
    marker_length: usize,
    /// The operation the preview of this copy's save read, once the save is bound to it
    /// ([`InCommit::bind_to`]); none before.
    previewed: Option<String>,
}

impl Record {
    /// Record a save that ended with `code` through `run`, the run's repository, as
    /// [`Record::saved`] does. `run` then reads at the save's operation, so a load right
    /// after may pass [`Snapshot::Taken`].
    ///
    /// # Errors
    ///
    /// [`VcsError::OutsideRepository`] when `run` holds another repository than the
    /// conflict's, before any write; [`VcsError`] when `run` holds none or cannot be written.
    pub fn saved_in(&self, run: &mut RunRepository, code: ExitCode) -> Result<Recorded, VcsError> {
        let Some(resolved) = resolved_by(code) else {
            return Ok(Recorded::Held);
        };
        let repo = run.require_mut()?;
        if repo.root() != self.root {
            return Err(VcsError::OutsideRepository(self.root.join(&self.path)));
        }
        self.record(repo, resolved)
    }

    /// The conflicted path, relative to the repository root.
    #[must_use]
    pub fn path(&self) -> &Utf8Path {
        &self.path
    }

    /// Record a save that ended with `code`: 0 resolved the conflict, 1 left markers. Other
    /// codes wrote nothing to record. The repository opens afresh, at its newest state.
    ///
    /// # Errors
    ///
    /// [`VcsError`] when the repository cannot be opened or written.
    pub fn saved(&self, code: ExitCode) -> Result<Recorded, VcsError> {
        let Some(resolved) = resolved_by(code) else {
            return Ok(Recorded::Held);
        };
        let mut run = self.discovery.find([self.root.as_std_path()]);
        self.record(run.require_mut()?, resolved)
    }

    /// Record again a save whose output is written with `code`, after a [`SaveError::Record`],
    /// without writing it again.
    ///
    /// # Errors
    ///
    /// [`SaveError::Record`] when the repository refuses the record again.
    pub fn resave(&self, code: ExitCode) -> Result<Recorded, SaveError> {
        self.saved(code).map_err(|source| self.unrecorded(code, source))
    }

    /// The error of a save written with `code` that the repository refused to record.
    pub(crate) fn unrecorded(&self, code: ExitCode, source: VcsError) -> SaveError {
        SaveError::Record { path: self.path.clone(), code, source }
    }

    /// Whether a save of `output` leaves no file at the path: it takes the deleted side.
    pub(crate) fn deletes(&self, output: &EncodedOutput) -> bool {
        self.deletable && output.resolved_empty()
    }

    /// Remember that a save wrote `bytes` to the file.
    pub(crate) fn wrote(&self, bytes: &[u8]) {
        if self.deletable {
            self.set_written(Stamp::of(bytes));
        }
    }

    fn set_written(&self, stamp: Stamp) {
        // A poisoned lock still holds a whole stamp: the lock guards one assignment.
        *self.written.lock().unwrap_or_else(PoisonError::into_inner) = stamp;
    }

    /// Remove the file at `file`, if there is one, unless that loses content which the
    /// repository has not stored ([`vcs::ConflictSave::prepare_removal`]).
    ///
    /// # Errors
    ///
    /// [`SaveError::Delete`] when the repository gives a reason to keep the file, and
    /// [`SaveError::Write`] when it cannot be read or removed. It then stays.
    pub(crate) fn delete(&self, file: &Path) -> Result<(), SaveError> {
        let fail = |source| WriteError { path: file.to_owned(), source };
        if let Some(metadata) = io::metadata_of(file).map_err(fail)? {
            let written = *self.written.lock().unwrap_or_else(PoisonError::into_inner);
            let as_written = metadata.is_file() && Stamp::read(file).map_err(fail)? == written;
            if let Some(save) = &self.save {
                save.prepare_removal(as_written)
                    .map_err(|source| SaveError::Delete { path: self.path.clone(), source })?;
            }
            io::remove_file(file)?;
        }
        self.set_written(Stamp::Absent);
        Ok(())
    }

    fn record(&self, repo: &mut dyn Repository, resolved: bool) -> Result<Recorded, VcsError> {
        let recorded = if let Some(save) = &self.save {
            let recorded = Recorded::of(save.save(resolved)?);
            repo.refresh()?;
            recorded
        } else {
            repo.record_save(&self.path, resolved)?;
            Recorded::Held
        };
        match recorded {
            Recorded::LeftAlone => tracing::warn!(
                path = %self.path,
                resolved,
                "the conflict changed outside triad; the repository is left as it is"
            ),
            Recorded::Held | Recorded::StaleWorkingCopy => {
                tracing::info!(path = %self.path, resolved, "recorded the save in the repository");
            }
        }
        Ok(recorded)
    }
}

impl InCommit {
    /// The conflicted file under the root, which names the merge's recovery journal from
    /// one run to the next.
    #[must_use]
    pub fn worktree_file(&self) -> PathBuf {
        self.root.join(&self.path).into_std_path_buf()
    }

    /// The conflicted path, relative to the repository root.
    #[must_use]
    pub fn path(&self) -> &Utf8Path {
        &self.path
    }

    /// Update the stale working copy a save into the commit left, once the user fixed what
    /// blocked its checkout ([`JjRepository::update_stale_working_copy`]).
    ///
    /// # Errors
    ///
    /// [`VcsError`] when the repository refuses the update or cannot be read or written.
    pub fn update_working_copy(&self) -> Result<Freshness, VcsError> {
        JjRepository::discover_with(&self.root, self.discovery.jj_access())?
            .update_stale_working_copy()
    }

    /// Bind this copy's writes to `preview`, a dry run's report: a write goes in only while
    /// the repository stays at the operation the preview read, so it changes the commits the
    /// preview named (spec §7.5.1).
    pub fn bind_to(&mut self, preview: &Rewrite) {
        self.previewed = Some(preview.operation.clone());
    }

    /// Write `content`, the encoded result, into the commit. Content without text deletes the
    /// path where the conflict has a deleted side. On a `dry_run`, only report
    /// what the write would do: the stack window's preview (spec §7.5.1).
    ///
    /// # Errors
    ///
    /// [`VcsError`] when the repository refuses the write
    /// ([`JjRepository::write_conflict_since`]), or has moved past the preview the copy is
    /// bound to ([`JjRepository::write_conflict_at`]).
    pub fn write(&self, content: &[u8], dry_run: bool) -> Result<Rewrite, VcsError> {
        let mut repo = JjRepository::discover_with(&self.root, self.discovery.jj_access())?;
        // A poisoned lock still holds a whole commit ID: the lock guards one assignment.
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let rewrite = match self.previewed.as_deref().filter(|_| !dry_run) {
            Some(previewed) => repo.write_conflict_at(
                &self.id,
                &held,
                &self.path,
                content,
                self.marker_length,
                previewed,
            ),
            None => repo.write_conflict_since(
                &self.id,
                &held,
                &self.path,
                content,
                self.marker_length,
                dry_run,
            ),
        }?;
        tracing::info!(path = %self.path, commit = %self.id, held = %*held, ?rewrite, "wrote the result into the commit");
        if let Some(latest) = &rewrite.latest {
            held.clone_from(latest);
        }
        Ok(rewrite)
    }
}

/// Whether a save that ended with `code` resolved the conflict; `None` when it wrote
/// nothing to record.
fn resolved_by(code: ExitCode) -> Option<bool> {
    match code {
        ExitCode::Resolved => Some(true),
        ExitCode::Conflicts => Some(false),
        ExitCode::Cancelled | ExitCode::Error => None,
    }
}

/// A loaded conflict, aligned.
#[derive(Debug)]
pub struct Opened {
    pub doc: MergeDocument,
    /// As [`Loaded::path`].
    pub path: Utf8PathBuf,
    /// As [`Loaded::destination`].
    pub destination: Destination,
    pub repo: Option<RepoKind>,
    /// As [`Loaded::parents`].
    pub parents: Vec<Inputs>,
}

impl Loaded {
    /// Align the inputs with `options`, its markers at least as long as the VCS reads back,
    /// in the language of the conflicted path, else of the inputs' first lines.
    ///
    /// # Errors
    ///
    /// [`ResolveError::Labels`] when the labels do not fit the inputs, and
    /// [`ResolveError::MarkerLimit`] when the markers would take more than
    /// [`Loaded::limit`].
    pub fn open(self, options: MergeOptions) -> Result<Opened, ResolveError> {
        let options = MergeOptions {
            marker_length: options.marker_length.max(self.marker_length.unwrap_or_default()),
            ..options
        };
        Ok(Opened {
            doc: aligned(&self.path, self.inputs, options, self.labels, self.limit)?,
            path: self.path,
            destination: self.destination,
            repo: self.repo,
            parents: self.parents,
        })
    }
}

/// `inputs`, the conflict at `path`, aligned with `options` in the language `path` names, else
/// of the inputs' first lines.
fn aligned(
    path: &Utf8Path,
    inputs: Inputs,
    options: MergeOptions,
    labels: Labels,
    limit: ByteLimit,
) -> Result<MergeDocument, ResolveError> {
    let names = Language::detect([path.as_std_path()]);
    crate::align(inputs, options, labels, names, limit).map_err(|error| match error {
        DocumentError::Labels(error) => ResolveError::Labels(error),
        DocumentError::Markers(source) => {
            ResolveError::MarkerLimit { path: path.to_owned(), source }
        }
    })
}

/// A version of a jj change that holds a conflict at a path, and a later version that holds
/// a file there.
#[derive(Debug, Clone)]
pub enum ConflictPair {
    /// The conflict at the revision `conflicted`, the file as `resolved` holds it: the
    /// working-copy file a diff window shows, with its unsaved edits (`diff PATH`, spec §6.1).
    Text { conflicted: RevSpec, resolved: Text },
    /// The conflict in the commit `conflicted`, the file in the commit `resolved`.
    Commits { conflicted: CommitId, resolved: CommitId },
    /// The conflict on the interdiff's rebased old side, the file in its new commit
    /// (`diff --since`, spec §7.5.4).
    Interdiff(Box<Interdiff>),
}

/// The merge of a conflicted version, each conflict region that the later version resolved
/// taken as it resolved it (spec §7.5.4).
#[derive(Debug)]
pub struct ResolvedMerge {
    pub doc: MergeDocument,
    /// The file's path, relative to the repository's root.
    pub path: Utf8PathBuf,
}

/// The conflict at `file`, in the jj repository holding it, in `pair`'s conflicted version,
/// aligned with `options`, with every conflict region the later version resolved taken as an
/// earlier resolution is (spec §7.5.5): the lines the file holds between the region's
/// neighbours. A region whose neighbours the later version changed stays unresolved. Reads
/// only.
///
/// # Errors
///
/// [`ResolveError::NeedsJj`] outside a jj repository; [`ResolveError::Vcs`] for a path outside
/// it or not UTF-8; [`ResolveError::NotConflicted`] when the
/// conflicted version holds no conflict at `file`; [`ResolveError::StillConflicted`] and
/// [`ResolveError::NoResolvedFile`] when the later version holds a conflict or no file there;
/// [`ResolveError::Take`] when the resolutions do not apply; and the term and alignment errors
/// of [`load_at_commit`].
pub fn load_resolved(
    file: &Path,
    pair: &ConflictPair,
    options: MergeOptions,
    discovery: &Discovery,
) -> Result<ResolvedMerge, ResolveError> {
    let command = match pair {
        ConflictPair::Text { .. } => "diff",
        ConflictPair::Commits { .. } => "history",
        ConflictPair::Interdiff(_) => "diff --since",
    };
    let (mut merged, resolved) =
        stored_conflict(file, command, options, discovery, |repo, path| match pair {
            ConflictPair::Text { conflicted, resolved } => {
                // A clone of `Text` shares its bytes.
                Ok((repo.conflict_at_rev(path, conflicted)?, resolved.clone()))
            }
            ConflictPair::Commits { conflicted, resolved } => Ok((
                repo.conflict_at(conflicted, path)?,
                file_in(repo, path, resolved, discovery.limit())?,
            )),
            ConflictPair::Interdiff(interdiff) => Ok((
                repo.interdiff_conflict(interdiff, path)?,
                file_in(repo, path, &interdiff.new, discovery.limit())?,
            )),
        })?;
    let doc = &mut merged.doc;
    let take = Earlier::find(doc, [(doc.inputs(), &resolved)]).take_all(doc);
    if let Some((take, _)) = take {
        doc.apply(take).map_err(ResolveError::Take)?;
    }
    Ok(merged)
}

/// The conflict the commit `commit` stores at `file`, in the jj repository holding it,
/// aligned with `options`, every conflict region unresolved (spec §7.5.4). `numbered` gives
/// the label of a copy of a divergent change, with its number, from the label that jj stores. Reads only.
///
/// # Errors
///
/// [`ResolveError::NeedsJj`] outside a jj repository; [`ResolveError::Vcs`] for a path outside
/// it or not UTF-8; [`ResolveError::NotConflicted`] when the commit holds no conflict at
/// `file`; and the term and alignment errors of [`load_at_commit`].
pub fn load_stored(
    file: &Path,
    commit: &CommitId,
    options: MergeOptions,
    discovery: &Discovery,
    numbered: impl Fn(&str) -> Option<NumberedLabel>,
) -> Result<ResolvedMerge, ResolveError> {
    let (mut merged, numbers) =
        stored_conflict(file, "history", options, discovery, |repo, path| {
            let mut conflict = repo.conflict_at(commit, path)?;
            let sides = conflict.iter_mut().flat_map(|conflict| &mut conflict.sides);
            let numbers: Vec<Option<usize>> = sides
                .map(|side| {
                    let NumberedLabel { text, offset } = numbered(side.term.label.as_deref()?)?;
                    side.term.label = Some(text);
                    Some(offset)
                })
                .collect();
            Ok((conflict, numbers))
        })?;
    merged.doc.number_copies(numbers);
    Ok(merged)
}

/// The conflict `read` finds at `file`, in the jj repository holding it, aligned with
/// `options`, with what else `read` gives. `command` names the command a git repository
/// refuses.
fn stored_conflict<R>(
    file: &Path,
    command: &'static str,
    options: MergeOptions,
    discovery: &Discovery,
    read: impl FnOnce(&JjRepository, &Utf8Path) -> Result<(Option<vcs::Conflict>, R), ResolveError>,
) -> Result<(ResolvedMerge, R), ResolveError> {
    let absolute = absolute(file)?;
    let dir = absolute.parent().unwrap_or(&absolute);
    let repo = crate::jj_native::open(dir.as_std_path(), discovery, command)?;
    let path = absolute
        .strip_prefix(repo.root())
        .map_err(|_| VcsError::OutsideRepository(absolute.clone()))?;
    let (conflict, extra) = read(&repo, path)?;
    let conflict = conflict.ok_or_else(|| ResolveError::NotConflicted(path.to_owned()))?;
    let (sides, side_labels) = decode(path, "side", conflict.sides, discovery.limit())?;
    let (bases, base_labels) = decode(path, "base", conflict.bases, discovery.limit())?;
    let inputs = Inputs::new(sides, bases)
        .map_err(|source| ResolveError::Shape { path: path.to_owned(), source })?;
    let options = MergeOptions {
        marker_length: options.marker_length.max(merge_core::jj::marker_length(&inputs)),
        ..options
    };
    let labels = Labels::new(side_labels, base_labels);
    let doc = aligned(path, inputs, options, labels, discovery.limit())?;
    Ok((ResolvedMerge { doc, path: path.to_owned() }, extra))
}

/// The file at `path` in the commit `id`, as text.
///
/// # Errors
///
/// [`ResolveError::NoResolvedFile`] when the commit holds none there,
/// [`ResolveError::StillConflicted`] when it holds a conflict, [`ResolveError::NotText`] when
/// the file does not decode, and the commit's read errors.
fn file_in(
    repo: &JjRepository,
    path: &Utf8Path,
    id: &CommitId,
    limit: ByteLimit,
) -> Result<Text, ResolveError> {
    match repo.file_at(path, &RevSpec::Commit(id.clone())) {
        Ok(Some(bytes)) => decode_text(bytes, limit).map_err(|source| ResolveError::NotText {
            path: path.to_owned(),
            term: format!("the file at {id}"),
            source,
        }),
        Ok(None) => Err(ResolveError::NoResolvedFile(path.to_owned())),
        Err(VcsError::Conflicted { .. }) => Err(ResolveError::StillConflicted(path.to_owned())),
        Err(error) => Err(error.into()),
    }
}

/// The conflicted paths of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflicted {
    pub root: Utf8PathBuf,
    /// Relative to `root`, in path order.
    pub paths: Vec<Utf8PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error(transparent)]
    Vcs(#[from] VcsError),
    #[error("{0} is not conflicted")]
    NotConflicted(Utf8PathBuf),
    #[error("{0} is still conflicted in the later version")]
    StillConflicted(Utf8PathBuf),
    #[error("{0} holds no file in the later version")]
    NoResolvedFile(Utf8PathBuf),
    /// The later version's resolutions of its own conflict's regions do not apply: a bug in
    /// triad.
    #[error("cannot take the later version's resolutions: {0}")]
    Take(#[source] CommandError),
    #[error("{}", not_text(.path, .term, .source))]
    NotText { path: Utf8PathBuf, term: String, source: DecodeError },
    #[error("{path}: {term} is a {}; only text conflicts can be resolved", kind_name(*.kind))]
    NotAFile { path: Utf8PathBuf, term: String, kind: EntryKind },
    #[error("{0} is deleted on every side; nothing to merge")]
    DeletedEverywhere(Utf8PathBuf),
    /// The text of the merge cannot show which of the two a resolution takes.
    #[error("{0} is empty on one side and deleted on another; keep or delete it by hand")]
    EmptyOrDeleted(Utf8PathBuf),
    #[error(
        "{0} has no conflict markers left in the working tree; mark it resolved, or restore the markers to merge it again"
    )]
    ResolvedInWorkingTree(Utf8PathBuf),
    #[error(
        "{path}: the working-tree file is not text ({source}); restore its conflict markers, or resolve it by hand"
    )]
    WorkingTreeNotText { path: Utf8PathBuf, source: DecodeError },
    #[error("cannot read {path}: {source}")]
    Read { path: Utf8PathBuf, source: std::io::Error },
    #[error("{path}: {source}")]
    Decode { path: Utf8PathBuf, source: DecodeError },
    #[error("{path}: {source}")]
    Markers { path: Utf8PathBuf, source: MarkerError },
    #[error("{path}: {source}")]
    Shape { path: Utf8PathBuf, source: ShapeError },
    /// The conflict's markers would take more than one input may hold.
    #[error("{path}: {source}")]
    MarkerLimit { path: Utf8PathBuf, source: MarkerLimitError },
    /// Labels that do not fit the conflict's terms: a bug in triad.
    #[error(transparent)]
    Labels(#[from] LabelCountError),
    /// A jj-native command run outside a jj repository (spec §1.2).
    #[error("{0} needs a jj repository")]
    NeedsJj(&'static str),
}

impl From<PathError> for ResolveError {
    fn from(error: PathError) -> Self {
        match error {
            PathError::Vcs(error) => Self::Vcs(error),
            PathError::Read { path, source } => Self::Read { path: lossy(&path), source },
        }
    }
}

impl ResolveError {
    /// Whether the error is about the conflicted file itself, so a run over every conflicted
    /// file skips it and goes on.
    #[must_use]
    pub fn is_refusal(&self) -> bool {
        matches!(
            self,
            Self::NotText { .. }
                | Self::NotAFile { .. }
                | Self::WorkingTreeNotText { .. }
                | Self::DeletedEverywhere(_)
                | Self::EmptyOrDeleted(_)
                | Self::ResolvedInWorkingTree(_)
                | Self::Markers { .. }
                | Self::MarkerLimit { .. }
        )
    }
}

/// The message of [`ResolveError::NotText`]. Every binary file gives the same cause, so its
/// message names only the file.
fn not_text(path: &Utf8Path, term: &str, source: &DecodeError) -> String {
    match source {
        DecodeError::Binary => format!("{path} is a binary file, so triad cannot merge it"),
        _ => format!("{path}: {term} is not text: {source}"),
    }
}

fn kind_name(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Symlink => "symlink",
        EntryKind::Submodule => "submodule",
        EntryKind::Directory => "directory",
    }
}

/// The conflicted paths of the run's repository, after jj takes in the working tree
/// ([`vcs::Repository::snapshot`]). The repository stays open for the steps after.
///
/// # Errors
///
/// [`ResolveError::Vcs`] when there is no repository, the snapshot fails, or the conflicts
/// cannot be read.
pub fn conflicted(repo: &mut RunRepository) -> Result<Conflicted, ResolveError> {
    let repo = repo.require_mut()?;
    repo.snapshot()?;
    let paths = repo.conflicts()?;
    Ok(Conflicted { root: repo.root().to_owned(), paths })
}

/// Whether [`load`] takes in the working tree first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snapshot {
    /// Snapshot the working copy, as a jj command does.
    Take,
    /// The caller snapshotted the same [`RunRepository`] just before, through [`conflicted`]
    /// or [`Record::saved_in`], with nothing to take in since: read at that snapshot without
    /// scanning the working tree again. A caller that waits on the user in between takes it.
    Taken,
}

/// The conflict at `path`, relative to `cwd`: from the run's repository
/// ([`RunRepository::of_resolve`]), which stays open for the steps after, else from the
/// file's conflict markers, also outside any repository. jj first takes in the working tree
/// ([`vcs::Repository::snapshot`]), so the conflict holds the user's unrecorded edits.
///
/// # Errors
///
/// [`ResolveError::Vcs`] when `path` lies outside the run's repository, the snapshot fails,
/// or the conflict cannot be read; [`ResolveError::NotText`] and [`ResolveError::NotAFile`] for a term with
/// no text to merge; [`ResolveError::NotConflicted`] for a file without markers;
/// [`ResolveError::Read`], [`ResolveError::Decode`] and [`ResolveError::Markers`] when the
/// file cannot be read, is not text, or its markers are malformed;
/// [`ResolveError::WorkingTreeNotText`] when the VCS wrote markers into a working-tree file
/// that is no longer text.
pub fn load(
    run: &mut RunRepository,
    cwd: &Path,
    path: &Path,
    snapshot: Snapshot,
) -> Result<Loaded, ResolveError> {
    let file = absolute(&cwd.join(path))?;
    let discovery = run.discovery().clone();
    let limit = discovery.limit();
    let Some(repo) = run.open_mut()? else {
        let cwd = absolute(cwd)?;
        let shown = file.strip_prefix(&cwd).map_or_else(|_| file.clone(), Utf8Path::to_owned);
        return from_markers(shown, file, None, None, limit);
    };
    // Discovery canonicalises, so the root shares `file`'s form.
    let relative = file
        .strip_prefix(repo.root())
        .map_err(|_| VcsError::OutsideRepository(file.clone()))?
        .to_owned();
    if snapshot == Snapshot::Take {
        repo.snapshot()?;
    }
    let Some(conflict) = repo.read_conflict(&relative)? else {
        // A VCS that snapshots its working copy takes in a save of any file there.
        let record = backend::of(repo.kind()).snapshots_saves().then(|| Record {
            root: repo.root().to_owned(),
            path: relative.clone(),
            discovery,
            save: None,
            deletable: false,
            written: Arc::new(Mutex::new(Stamp::Absent)),
        });
        return from_markers(relative, file, Some(repo.kind()), record, limit);
    };
    let recorded = repo.recorded(&relative)?;
    let save = repo.conflict_save(&relative)?;
    let record = Some(Record {
        root: repo.root().to_owned(),
        path: relative.clone(),
        discovery,
        save,
        deletable: has_absent(&conflict.sides),
        written: Arc::new(Mutex::new(Stamp::Absent)),
    });
    if conflict.sides.iter().all(|side| side.content == TermContent::Absent) {
        return Err(ResolveError::DeletedEverywhere(relative));
    }
    let working = working_text(&relative, &file, &conflict.sides, limit)?;
    if working.as_ref().is_some_and(|(_, content)| !markers::has_conflict_start(content)) {
        return Err(ResolveError::ResolvedInWorkingTree(relative));
    }
    let (sides, side_labels) = decode_sides(&relative, conflict.sides, limit)?;
    let (bases, base_labels) = decode(&relative, "base", conflict.bases, limit)?;
    let inputs = Inputs::new(sides, bases)
        .map_err(|source| ResolveError::Shape { path: relative.clone(), source })?;
    // A VCS without a record of the working-tree file, such as git, cannot say whether it
    // holds edits. Markers that differ from the stages' conflict hold some, so they win.
    if recorded.is_none()
        && let Some(text) = working
    {
        let parsed = parse_markers(&relative, &text, limit)?;
        if !same_conflict(&parsed, &inputs, limit)
            .map_err(|source| ResolveError::MarkerLimit { path: relative.clone(), source })?
        {
            tracing::info!(path = %relative, "the working-tree file differs from the stages; opening it from its markers");
            let destination = Destination::File { path: file.into_std_path_buf(), record };
            return Ok(from_parsed(relative, destination, Some(repo.kind()), parsed, limit));
        }
    }
    let marker_length = recorded
        .and_then(|r| r.marker_length)
        .or_else(|| backend::of(repo.kind()).marker_length(&inputs));
    Ok(Loaded {
        path: relative,
        destination: Destination::File { path: file.into_std_path_buf(), record },
        inputs,
        labels: Labels::new(side_labels, base_labels),
        repo: Some(repo.kind()),
        marker_length,
        parents: Vec::new(),
        limit,
    })
}

/// The conflict at `path`, relative to `cwd`, in the one commit `rev` names in the jj
/// repository holding `cwd`, without checking it out (`resolve -r`, spec §7.5.1). The
/// working copy is snapshotted first, and `rev` takes the user's revset aliases
/// ([`JjRepository::single_commit`]). Each save writes the result into the commit.
///
/// # Errors
///
/// [`ResolveError::NeedsJj`] outside a jj repository; [`ResolveError::Vcs`] when `rev` names
/// no commit or several, or the conflict cannot be read; [`ResolveError::NotConflicted`] when
/// the path is resolved there; and the term errors of [`load`].
pub fn load_at_commit(
    cwd: &Path,
    rev: &str,
    path: &Path,
    discovery: &Discovery,
) -> Result<Loaded, ResolveError> {
    let mut repo = crate::jj_native::open(cwd, discovery, "resolve -r")?;
    let root = repo.root().to_owned();
    let file = absolute(&cwd.join(path))?;
    let relative =
        file.strip_prefix(&root).map_err(|_| VcsError::OutsideRepository(file.clone()))?.to_owned();
    let id = repo.single_commit(rev)?;
    let conflict = repo
        .conflict_at(&id, &relative)?
        .ok_or_else(|| ResolveError::NotConflicted(relative.clone()))?;
    if conflict.sides.iter().all(|side| side.content == TermContent::Absent) {
        return Err(ResolveError::DeletedEverywhere(relative));
    }
    let (sides, side_labels) = decode_sides(&relative, conflict.sides, discovery.limit())?;
    let (bases, base_labels) = decode(&relative, "base", conflict.bases, discovery.limit())?;
    let inputs = Inputs::new(sides, bases)
        .map_err(|source| ResolveError::Shape { path: relative.clone(), source })?;
    let marker_length = merge_core::jj::marker_length(&inputs);
    let parents = repo
        .parent_conflicts_at(&id, &relative)?
        .into_iter()
        .filter_map(|parent| match parent_inputs(&relative, parent, discovery.limit()) {
            Ok(inputs) => Some(inputs),
            Err(error) => {
                // The parents only mark which conflicts are inherited; the merge goes on.
                tracing::warn!(%error, path = %relative, "a parent's conflict does not load");
                None
            }
        })
        .collect();
    let commit = InCommit {
        root,
        path: relative.clone(),
        discovery: discovery.clone(),
        held: Arc::new(Mutex::new(id.clone())),
        id,
        marker_length,
        previewed: None,
    };
    Ok(Loaded {
        path: relative,
        destination: Destination::Commit(commit),
        inputs,
        labels: Labels::new(side_labels, base_labels),
        repo: Some(RepoKind::Jj),
        marker_length: Some(marker_length),
        parents,
        limit: discovery.limit(),
    })
}

/// A parent's conflict at `path` as inputs to align.
pub(crate) fn parent_inputs(
    path: &Utf8Path,
    conflict: vcs::Conflict,
    limit: ByteLimit,
) -> Result<Inputs, ResolveError> {
    let (sides, _) = decode(path, "side", conflict.sides, limit)?;
    let (bases, _) = decode(path, "base", conflict.bases, limit)?;
    Inputs::new(sides, bases)
        .map_err(|source| ResolveError::Shape { path: path.to_owned(), source })
}

/// Each term's text and title, `role` and its position naming a term in an error.
fn decode(
    path: &Utf8Path,
    role: &str,
    terms: Vec<ConflictTerm>,
    limit: ByteLimit,
) -> Result<(Vec<Text>, Vec<String>), ResolveError> {
    terms
        .into_iter()
        .enumerate()
        .map(|(i, term)| text(path, &format!("{role} {}", i + 1), term, limit))
        .collect()
}

/// Whether one of `sides` holds no file.
fn has_absent(sides: &[ConflictTerm]) -> bool {
    sides.iter().any(|side| side.content == TermContent::Absent)
}

/// The text and title of each side of a conflict that a save resolves.
///
/// # Errors
///
/// [`ResolveError::EmptyOrDeleted`] when one side holds no file and another holds a file
/// without text, and the errors of a term that is not text.
fn decode_sides(
    path: &Utf8Path,
    sides: Vec<ConflictTerm>,
    limit: ByteLimit,
) -> Result<(Vec<Text>, Vec<String>), ResolveError> {
    let files: Vec<bool> = sides.iter().map(|side| side.content != TermContent::Absent).collect();
    let decoded = decode(path, "side", sides, limit)?;
    let empty_file =
        files.iter().zip(&decoded.0).any(|(&file, text)| file && text.content().is_empty());
    if empty_file && files.contains(&false) {
        return Err(ResolveError::EmptyOrDeleted(path.to_owned()));
    }
    Ok(decoded)
}

/// The working-tree `file` of a conflict with `sides`, its encoding and content, when the VCS wrote markers
/// there because every side is a file. None for a missing file, which holds no work a save
/// could destroy. `path` names the file in errors.
///
/// # Errors
///
/// [`ResolveError::Read`] when the file cannot be read or passes `limit`, and
/// [`ResolveError::WorkingTreeNotText`] when it is not text: it may hold a hand resolution,
/// which a save would overwrite.
fn working_text(
    path: &Utf8Path,
    file: &Utf8Path,
    sides: &[ConflictTerm],
    limit: ByteLimit,
) -> Result<Option<(Encoding, String)>, ResolveError> {
    let markers_written = sides.iter().all(|side| matches!(side.content, TermContent::File { .. }));
    if !markers_written {
        return Ok(None);
    }
    let bytes = match limit.read_file(file.as_std_path()) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(ResolveError::Read { path: path.to_owned(), source }),
    };
    Text::decode_content(bytes)
        .map(Some)
        .map_err(|source| ResolveError::WorkingTreeNotText { path: path.to_owned(), source })
}

/// Whether `parsed`, a working-tree file's markers, shows the conflict of `inputs` with no
/// edits: each side it rebuilds equals the side triad's git-semantics merge of `inputs`
/// rebuilds. Labels, marker length and style, and lines moved out of a conflict, as zdiff3
/// moves them, do not count. Bases do not count either: the `merge` style writes none.
///
/// # Errors
///
/// [`MarkerLimitError`] when the merge's markers would take more than `limit`: building
/// them to compare is refused as opening the merge would be.
fn same_conflict(
    parsed: &Parsed,
    inputs: &Inputs,
    limit: ByteLimit,
) -> Result<bool, MarkerLimitError> {
    let options = MergeOptions { semantics: Semantics::Git, ..MergeOptions::default() };
    // Texts share their content, so the copy is O(1).
    #[expect(
        clippy::expect_used,
        reason = "invariant: `MergeDocument::new` fails only on labels that do not fit"
    )]
    let doc = MergeDocument::new(inputs.clone(), options, Labels::none())
        .expect("no labels fit any inputs");
    crate::check_markers(&doc, limit)?;
    let Output::Conflicted(merged) = doc.output() else {
        return Ok(false);
    };
    Ok(Text::decode(merged.into_bytes())
        .ok()
        .and_then(|merged| markers::parse(&merged).ok())
        .is_some_and(|expected| sides(&expected).eq(sides(parsed))))
}

/// The content of each side `parsed` rebuilds.
fn sides(parsed: &Parsed) -> impl Iterator<Item = &str> {
    parsed.inputs.sides().iter().map(Text::content)
}

/// The conflict in `file`'s markers, read within `limit`, `path` naming it in errors.
fn from_markers(
    path: Utf8PathBuf,
    file: Utf8PathBuf,
    repo: Option<RepoKind>,
    record: Option<Record>,
    limit: ByteLimit,
) -> Result<Loaded, ResolveError> {
    let bytes = match limit.read_file(file.as_std_path()) {
        Ok(bytes) => bytes,
        Err(source) => return Err(ResolveError::Read { path, source }),
    };
    let text = match Text::decode_content(bytes) {
        Ok(text) => text,
        Err(source) => return Err(ResolveError::Decode { path, source }),
    };
    let parsed = parse_markers(&path, &text, limit)?;
    let destination = Destination::File { path: file.into_std_path_buf(), record };
    Ok(from_parsed(path, destination, repo, parsed, limit))
}

/// The conflict markers of a file's `content` in `encoding`, `path` naming the file in errors.
///
/// # Errors
///
/// [`ResolveError::NotConflicted`] and [`ResolveError::Markers`] as the markers parse, and
/// [`ResolveError::NotText`] for a side or base with more lines than `limit` lets a text hold.
fn parse_markers(
    path: &Utf8Path,
    (encoding, content): &(Encoding, String),
    limit: ByteLimit,
) -> Result<Parsed, ResolveError> {
    markers::parse_within(content, *encoding, limit.max_lines()).map_err(|source| match source {
        MarkerError::NoMarkers => ResolveError::NotConflicted(path.to_owned()),
        MarkerError::TooManyLines { term, lines, limit } => ResolveError::NotText {
            path: path.to_owned(),
            term: term.to_string(),
            source: DecodeError::TooManyLines { lines, limit },
        },
        source => ResolveError::Markers { path: path.to_owned(), source },
    })
}

fn from_parsed(
    path: Utf8PathBuf,
    destination: Destination,
    repo: Option<RepoKind>,
    parsed: Parsed,
    limit: ByteLimit,
) -> Loaded {
    Loaded {
        path,
        destination,
        inputs: parsed.inputs,
        labels: parsed.labels,
        repo,
        // The VCS reads the markers back at any length.
        marker_length: None,
        parents: Vec::new(),
        limit,
    }
}

/// One term's text and label. `position` names the term in an error, with its title.
fn text(
    path: &Utf8Path,
    position: &str,
    ConflictTerm { term, content }: ConflictTerm,
    limit: ByteLimit,
) -> Result<(Text, String), ResolveError> {
    let title = term.title().map(std::borrow::Cow::into_owned);
    let name = || match &title {
        Some(title) => format!("{position} ({title})"),
        None => position.to_owned(),
    };
    let bytes = match content {
        TermContent::File { bytes, .. } => bytes,
        TermContent::Absent => Vec::new(),
        TermContent::Other(kind) => {
            return Err(ResolveError::NotAFile { path: path.to_owned(), term: name(), kind });
        }
    };
    let text = decode_text(bytes, limit).map_err(|source| ResolveError::NotText {
        path: path.to_owned(),
        term: name(),
        source,
    })?;
    Ok((text, title.unwrap_or_default()))
}

/// The nearest existing directory holding `file`, absolute.
pub(crate) fn nearest_dir(file: &Utf8Path) -> &Utf8Path {
    file.ancestors().skip(1).find(|dir| dir.is_dir()).unwrap_or(file)
}

/// `path` made absolute with links resolved. A path that does not exist, such as a file
/// deleted in the working tree, resolves through its nearest existing ancestor.
pub(crate) fn absolute(path: &Path) -> Result<Utf8PathBuf, VcsError> {
    let mut existing = path;
    let mut missing = Vec::new();
    let resolved = loop {
        match dunce::canonicalize(existing) {
            Ok(dir) => break dir,
            Err(_) => match (existing.parent(), existing.file_name()) {
                (Some(parent), Some(name)) => {
                    missing.push(name);
                    existing = parent;
                }
                _ => return Err(VcsError::NotARepository(lossy(path))),
            },
        }
    };
    let resolved: PathBuf = missing.into_iter().rev().fold(resolved, |dir, name| dir.join(name));
    Utf8PathBuf::from_path_buf(resolved).map_err(VcsError::NotUtf8)
}

fn lossy(path: &Path) -> Utf8PathBuf {
    Utf8PathBuf::from(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conflict whose sides share the `}` that closes a different block on each.
    fn shared_brace(path: &str) -> Loaded {
        shared_brace_in(
            path,
            [
                "fn f() {\n    a();\n}\n",
                "fn f() {\n    if p {\n        b();\n    }\n    c();\n}\n",
                "fn f() {\n    while q {\n        d();\n    }\n    e();\n}\n",
            ],
        )
    }

    /// The same conflict in a shell script, each input opening with `first`.
    fn shared_brace_script(path: &str, first: &str) -> Loaded {
        let [base, left, right] = [
            "f() {\n    a\n}\n",
            "f() {\n    p && {\n        b\n    }\n    c\n}\n",
            "f() {\n    q || {\n        d\n    }\n    e\n}\n",
        ]
        .map(|body| format!("{first}{body}"));
        shared_brace_in(path, [&base, &left, &right])
    }

    fn shared_brace_in(path: &str, [base, left, right]: [&str; 3]) -> Loaded {
        let text = |s: &str| Text::decode(s.as_bytes().to_vec()).expect("decodes");
        Loaded {
            path: Utf8PathBuf::from(path),
            destination: Destination::File { path: Path::new("/repo").join(path), record: None },
            inputs: Inputs::three_way(text(base), text(left), text(right)),
            labels: Labels::none(),
            repo: None,
            marker_length: None,
            parents: Vec::new(),
            limit: ByteLimit::DEFAULT,
        }
    }

    #[test]
    fn the_conflicted_paths_language_gives_the_syntax_boundaries() {
        let options = MergeOptions {
            refine: merge_core::merge3::Refine::Deep,
            syntax_boundaries: true,
            ..MergeOptions::default()
        };
        let regions =
            |path| shared_brace(path).open(options.clone()).expect("no labels").doc.regions().len();
        // Unchanged, conflict, unchanged: the shared `}` stays inside the conflict.
        assert_eq!(regions("src/f.rs"), 3);
        // No grammar: the `}` splits off between two conflicts.
        assert_eq!(regions("src/f.txt"), 5);
    }

    #[test]
    fn without_a_language_in_the_path_the_inputs_shebang_gives_the_syntax_boundaries() {
        let options = MergeOptions {
            refine: merge_core::merge3::Refine::Deep,
            syntax_boundaries: true,
            ..MergeOptions::default()
        };
        let regions = |path, first| {
            shared_brace_script(path, first)
                .open(options.clone())
                .expect("no labels")
                .doc
                .regions()
                .len()
        };
        // Unchanged (the shebang and `f() {`), conflict, unchanged.
        assert_eq!(regions("script/f", "#!/bin/sh\n"), 3);
        assert_eq!(regions("script/f", "# f\n"), 5);
        // `.txt` names no language, so the shebang still counts.
        assert_eq!(regions("script/f.txt", "#!/bin/sh\n"), 3);
        // The path's language wins: parsed as Rust the script has errors, so the `}` splits off.
        assert_eq!(regions("script/f.rs", "#!/bin/sh\n"), 5);
    }

    #[test]
    fn a_missing_file_resolves_through_its_nearest_existing_directory() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let root = dunce::canonicalize(dir.path()).expect("canonical");
        let resolved = absolute(&dir.path().join("gone/deeper/a.txt")).expect("resolves");
        assert_eq!(resolved.as_std_path(), root.join("gone/deeper/a.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_is_refused_by_name() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let dir = tempfile::tempdir().expect("a temporary directory");
        let root = dunce::canonicalize(dir.path()).expect("canonical");
        let name = OsStr::from_bytes(b"\xff.txt");
        let path = dir.path().join(name);
        let in_memory = Path::new(name);
        let listed = conflicted(&mut RunRepository::find([in_memory]));
        assert!(
            matches!(&listed, Err(ResolveError::Vcs(VcsError::NotUtf8(p))) if p == in_memory),
            "{listed:?}"
        );
        assert!(
            matches!(absolute(&path), Err(VcsError::NotUtf8(p)) if p == root.join(name)),
            "{:?}",
            absolute(&path)
        );
    }

    #[test]
    fn a_relative_path_with_no_existing_ancestor_names_itself() {
        let path = Path::new("no-such-directory-for-triad/a.txt");
        assert!(
            matches!(
                absolute(path),
                Err(VcsError::NotARepository(p)) if p == "no-such-directory-for-triad/a.txt"
            ),
            "{:?}",
            absolute(path)
        );
    }
}
