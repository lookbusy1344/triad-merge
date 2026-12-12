//! A file's versions in the working-copy commit across the operation log (`history`,
//! `diff --op`, `DESIGN.md` §I3).

use camino::Utf8Path;
use futures::StreamExt as _;
use jj_lib::backend::{MergedTreeValue, TreeValue};
use jj_lib::object_id::ObjectId as _;
use jj_lib::op_walk::{resolve_op_with_repo, walk_ancestors};
use jj_lib::operation::Operation;
use jj_lib::repo::Repo as _;
use jj_lib::repo_path::RepoPathBuf;
use pollster::FutureExt as _;
use vcs::{Repository as _, Timestamp, VcsError};

use crate::{InterdiffSide, JjError, JjRepository, Markers, SHORT_ID, backend};

/// What a version of the file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionState {
    File,
    Conflict,
    /// No file at the path.
    Absent,
    /// A symlink, submodule or directory.
    Other,
}

/// One version of a file in the working-copy commit: the operation where it appeared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    /// The operation's full ID.
    pub operation: String,
    /// When the operation ended.
    pub time: Timestamp,
    pub description: String,
    /// The working-copy commit's full ID at the operation.
    pub commit: vcs::CommitId,
    pub state: VersionState,
    /// The version this one replaced; none for the oldest in the log.
    pub previous: Option<PreviousVersion>,
}

/// Where the version before a listed one is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousVersion {
    /// The operation where the version appeared, or past a limit the last that held it: its
    /// full ID.
    pub operation: String,
    /// The working-copy commit's full ID at the operation.
    pub commit: vcs::CommitId,
}

impl FileVersion {
    /// This version as the one before a newer version.
    fn as_previous(&self) -> PreviousVersion {
        PreviousVersion { operation: self.operation.clone(), commit: self.commit.clone() }
    }
}

impl JjRepository {
    /// The versions of `path` in the working-copy commit, newest first, one per run of
    /// operations that hold the same version, named by the oldest of the run: where it
    /// appeared. With `limit`, the newest `limit` versions; the walk stops at the operation
    /// before the oldest of them. The working copy is snapshotted first.
    ///
    /// # Errors
    ///
    /// [`VcsError::OutsideRepository`] for a path outside the root; the errors of a
    /// snapshot; [`VcsError::Backend`] when the operation log cannot be read.
    pub fn history(
        &mut self,
        path: &Utf8Path,
        limit: Option<usize>,
    ) -> Result<Vec<FileVersion>, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        self.snapshot()?;
        let head = self.repo.operation().clone();
        let mut operations = std::pin::pin!(walk_ancestors(std::slice::from_ref(&head)));
        let mut versions: Vec<(MergedTreeValue, FileVersion)> = Vec::new();
        let mut last_commit = None;
        // The version past the limit, which the oldest one kept replaced.
        let mut past_limit = None;
        while let Some(op) = operations.next().block_on() {
            let op = op.map_err(backend("walking the operation log"))?;
            let view = op.view().block_on().map_err(backend("reading an operation's view"))?;
            let Some(id) = view.get_wc_commit_id(&self.workspace).cloned() else {
                continue;
            };
            let unchanged = last_commit.as_ref() == Some(&id);
            let value = match versions.last() {
                Some((value, _)) if unchanged => value.clone(),
                _ => {
                    let commit =
                        self.repo.store().get_commit(&id).map_err(backend("reading a commit"))?;
                    commit
                        .tree()
                        .path_value(&repo_path)
                        .block_on()
                        .map_err(backend("finding a path in a tree"))?
                }
            };
            let version = FileVersion {
                operation: op.id().hex(),
                time: time(&op),
                description: op.metadata().description.clone(),
                commit: vcs::CommitId::new(id.hex()),
                state: state(&value),
                previous: None,
            };
            last_commit = Some(id);
            match versions.last_mut() {
                Some((last, named)) if *last == value => *named = version,
                _ => {
                    // A version past the limit ends the run of the last one kept.
                    if limit.is_some_and(|limit| versions.len() == limit) {
                        past_limit = Some(version.as_previous());
                        break;
                    }
                    versions.push((value, version));
                }
            }
        }
        let mut versions: Vec<_> = versions.into_iter().map(|(_, version)| version).collect();
        let mut previous = past_limit;
        for version in versions.iter_mut().rev() {
            let this = version.as_previous();
            version.previous = previous.replace(this);
        }
        Ok(versions)
    }

    /// What `path` holds in `commit`, a version's working-copy commit. A conflict of files is
    /// written with jj's markers in the `markers` style.
    ///
    /// # Errors
    ///
    /// [`VcsError::OutsideRepository`] for a path outside the root; [`VcsError::Backend`]
    /// when the commit, the file or, for [`Markers::OnDisk`], jj's config cannot be read.
    pub fn version_content(
        &self,
        path: &Utf8Path,
        commit: &vcs::CommitId,
        markers: Markers,
    ) -> Result<InterdiffSide, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let tree = self.commit_by_id(commit)?.tree();
        self.side(&tree, &repo_path, &self.materialize_options(markers)?)
    }

    /// `path` at `rev`, the merge of its commits' trees when it names several, for a diff
    /// against the working-copy file: a conflict of files written with jj's markers in
    /// [`Markers::OnDisk`] style, as `jj diff` shows it. [`vcs::Repository::file_at`] refuses
    /// such a conflict.
    ///
    /// # Errors
    ///
    /// As [`vcs::Repository::file_at`], without [`VcsError::Conflicted`].
    pub fn content_at(
        &self,
        path: &Utf8Path,
        rev: &vcs::RevSpec,
    ) -> Result<InterdiffSide, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let tree = self.tree_at(rev)?;
        self.side(&tree, &repo_path, &self.materialize_options(Markers::OnDisk)?)
    }

    /// The conflict at `path` in `rev`, the merge of its commits' trees when it names
    /// several; none where the path is resolved.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::content_at`].
    pub fn conflict_at_rev(
        &self,
        path: &Utf8Path,
        rev: &vcs::RevSpec,
    ) -> Result<Option<vcs::Conflict>, VcsError> {
        self.conflict_in_tree(&self.tree_at(rev)?, path)
    }

    /// The working-copy commit at the operation `op` names, as jj resolves an operation:
    /// an ID prefix, `@`, `@-`. Its short ID and the commit.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::UnknownOperation`] for an operation jj
    /// cannot resolve, and [`JjError::NoWorkingCopyAt`] for one where this workspace had no
    /// working copy.
    pub fn working_copy_at(&self, op: &str) -> Result<(String, vcs::CommitId), VcsError> {
        let operation = self.operation(op)?;
        let view = operation.view().block_on().map_err(backend("reading an operation's view"))?;
        let short: String = operation.id().hex().chars().take(SHORT_ID).collect();
        let id = view.get_wc_commit_id(&self.workspace).ok_or_else(|| {
            backend("resolving an operation")(JjError::NoWorkingCopyAt(short.clone()))
        })?;
        Ok((short, vcs::CommitId::new(id.hex())))
    }
}

impl JjRepository {
    /// The operation `op` names, as jj resolves an operation.
    fn operation(&self, op: &str) -> Result<Operation, VcsError> {
        let unknown = |error: jj_lib::op_walk::OpsetEvaluationError| {
            backend("resolving an operation")(JjError::UnknownOperation {
                op: op.to_owned(),
                reason: error.to_string(),
            })
        };
        resolve_op_with_repo(&self.repo, op).block_on().map_err(unknown)
    }

    /// Refuse when the repository's head is not the operation `op` names, `doing` saying
    /// what the check is for.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::UnknownOperation`] for an operation jj
    /// cannot resolve, and `moved` of `op`'s short ID for one behind or beside the head.
    pub(crate) fn check_at_operation(
        &self,
        op: &str,
        doing: &'static str,
        moved: fn(String) -> JjError,
    ) -> Result<(), VcsError> {
        let operation = self.operation(op)?;
        if operation.id() == self.repo.op_id() {
            return Ok(());
        }
        let short: String = operation.id().hex().chars().take(SHORT_ID).collect();
        Err(backend(doing)(moved(short)))
    }
}

/// When `op` ended.
pub(crate) fn time(op: &Operation) -> Timestamp {
    crate::timestamp(&op.metadata().time.end)
}

fn state(value: &MergedTreeValue) -> VersionState {
    match value.as_resolved() {
        None => VersionState::Conflict,
        Some(None) => VersionState::Absent,
        Some(Some(TreeValue::File { .. })) => VersionState::File,
        Some(Some(_)) => VersionState::Other,
    }
}
