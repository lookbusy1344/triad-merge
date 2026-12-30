//! A change against an earlier version of itself, rebased onto the change's parents, as
//! `jj interdiff` compares them (`diff --since`, spec §7.5.4, `DESIGN.md` §I6).

use camino::{Utf8Path, Utf8PathBuf};
use futures::StreamExt as _;
use jj_lib::commit::Commit;
use jj_lib::conflicts::{
    ConflictMarkerStyle, ConflictMaterializeOptions, materialize_merge_result_to_bytes,
    try_materialize_file_conflict_value,
};
use jj_lib::matchers::EverythingMatcher;
use jj_lib::merged_tree::MergedTree;
use jj_lib::repo::Repo as _;
use jj_lib::repo_path::RepoPathBuf;
use jj_lib::rewrite::rebase_to_dest_parent;
use pollster::FutureExt as _;
use vcs::{ChangeInfo, Repository as _, TermContent, VcsError};

use crate::{JjRepository, backend, config};

/// The tree that a commit is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldSide {
    /// The earlier version as it is: the two versions have the same parents.
    Version,
    /// The earlier version, rebased onto the parents of the commit.
    Rebased,
    /// The merge of the parents of the commit.
    Parents,
}

/// A commit, `new`, and what it is compared with: an earlier version of its change, or its
/// parents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interdiff {
    /// The earlier version, or the first parent.
    pub old: vcs::CommitId,
    pub new: vcs::CommitId,
    /// Short IDs and summaries, as titles name them.
    pub old_info: ChangeInfo,
    pub new_info: ChangeInfo,
    pub side: OldSide,
}

/// What a path holds on one side of an interdiff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterdiffSide {
    Absent,
    /// A file's bytes; a conflict of files written with jj's markers in a [`Markers`] style.
    File(Vec<u8>),
    /// A symlink, a submodule, or a conflict that is not of files alone.
    Other,
}

/// How a conflict shown as one side of a diff is written, chosen by what the other side is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Markers {
    /// jj's `snapshot` style, each term whole under its own marker, for a diff against
    /// another version from the store. In `diff` style a side holds a diff from the base
    /// inside the diff, whose lines align with nothing on the other side.
    Snapshot,
    /// The user's `ui.conflict-marker-style`, as jj writes the conflict to disk, for a diff
    /// against the working-copy file.
    OnDisk,
}

/// The config key jj reads for the markers it writes.
const MARKER_STYLE_KEY: &str = "ui.conflict-marker-style";

impl JjRepository {
    /// The commits `since` and `rev` each name, after a snapshot of the working copy, as
    /// `jj interdiff --from SINCE --to REV` reads them. A hidden commit resolves by its ID.
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] when either names no commit and
    /// [`VcsError::AmbiguousRevision`] when either names several; the errors of a snapshot;
    /// and [`VcsError::Backend`] when the config or the history cannot be read.
    pub fn interdiff(&mut self, since: &str, rev: &str) -> Result<Interdiff, VcsError> {
        let revsets = self.revsets()?;
        self.snapshot()?;
        let old = self.one_commit(self.repo.as_ref(), since, &revsets)?;
        let new = self.one_commit(self.repo.as_ref(), rev, &revsets)?;
        self.interdiff_between(&old, &new)
    }

    /// [`JjRepository::interdiff`] of two commits named by ID. Reads only: the caller has
    /// snapshotted. `current` can be a commit that only the store holds, as a dry run leaves
    /// it.
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] when the repository holds either commit, and
    /// [`VcsError::Backend`] when one cannot be read.
    pub fn interdiff_of(
        &self,
        since: &vcs::CommitId,
        current: &vcs::CommitId,
    ) -> Result<Interdiff, VcsError> {
        let (old, new) = (self.commit_by_id(since)?, self.stored_commit(current)?);
        self.interdiff_between(&old, &new)
    }

    fn interdiff_between(&self, old: &Commit, new: &Commit) -> Result<Interdiff, VcsError> {
        Ok(Interdiff {
            old: crate::commit_id(old.id()),
            new: crate::commit_id(new.id()),
            old_info: self.change_info(old)?,
            new_info: self.change_info(new)?,
            side: if old.parent_ids() == new.parent_ids() {
                OldSide::Version
            } else {
                OldSide::Rebased
            },
        })
    }

    /// What the commit `id` changes against its parents. Reads only. `id` and its parents can
    /// be commits that only the store holds, as a dry run leaves them.
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] when the store holds no such commit, or for the root
    /// commit, which has no parent. [`VcsError::Backend`] when a commit cannot be read.
    pub fn changes_of(&self, id: &vcs::CommitId) -> Result<Interdiff, VcsError> {
        let new = self.stored_commit(id)?;
        let parents = new.parents().block_on().map_err(backend("reading the parents"))?;
        let old = parents.first().ok_or_else(|| VcsError::UnknownRevision(format!("{id}-")))?;
        Ok(Interdiff { side: OldSide::Parents, ..self.interdiff_between(old, &new)? })
    }

    /// The paths whose values differ between the rebased old tree and the new one, in path
    /// order.
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] when a commit is gone, and [`VcsError::Backend`] when
    /// the trees cannot be read or merged.
    pub fn interdiff_paths(&self, interdiff: &Interdiff) -> Result<Vec<Utf8PathBuf>, VcsError> {
        let [old, new] = self.interdiff_trees(interdiff)?;
        let mut paths = Vec::new();
        let mut stream = old.diff(&new, &EverythingMatcher);
        while let Some(entry) = stream.next().block_on() {
            entry.values.map_err(backend("comparing the trees"))?;
            paths.push(Utf8PathBuf::from(entry.path.as_internal_file_string()));
        }
        Ok(paths)
    }

    /// What `path` holds in the rebased old tree and in the new one. A conflict of files is
    /// written with jj's markers in [`Markers::Snapshot`] style.
    ///
    /// # Errors
    ///
    /// [`VcsError::OutsideRepository`] for a path with `..`, a leading `.` or a root; and the
    /// errors of [`JjRepository::interdiff_paths`].
    pub fn interdiff_sides(
        &self,
        interdiff: &Interdiff,
        path: &Utf8Path,
    ) -> Result<[InterdiffSide; 2], VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let options = self.materialize_options(Markers::Snapshot)?;
        let [old, new] = self.interdiff_trees(interdiff)?;
        Ok([self.side(&old, &repo_path, &options)?, self.side(&new, &repo_path, &options)?])
    }
}

impl JjRepository {
    /// The conflict at `path` in the rebased old tree, as [`JjRepository::conflict_at`] reads
    /// a commit's; none where the path is resolved there.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::interdiff_sides`].
    pub fn interdiff_conflict(
        &self,
        interdiff: &Interdiff,
        path: &Utf8Path,
    ) -> Result<Option<vcs::Conflict>, VcsError> {
        let [old, _] = self.interdiff_trees(interdiff)?;
        self.conflict_in_tree(&old, path)
    }
}

impl JjRepository {
    /// The old tree rebased onto the new commit's parents, and the new commit's tree.
    fn interdiff_trees(&self, interdiff: &Interdiff) -> Result<[MergedTree; 2], VcsError> {
        let new: Commit = self.stored_commit(&interdiff.new)?;
        if interdiff.side == OldSide::Parents {
            return Ok([self.parents_tree(&new)?, new.tree()]);
        }
        let old: Commit = self.commit_by_id(&interdiff.old)?;
        let rebased = rebase_to_dest_parent(self.repo.index(), std::slice::from_ref(&old), &new)
            .block_on()
            .map_err(backend("rebasing the earlier version"))?;
        Ok([rebased, new.tree()])
    }

    /// The merge of the parents of `commit`. The index must have each parent to merge them, so
    /// a transaction that is dropped adds those that only the store holds.
    fn parents_tree(&self, commit: &Commit) -> Result<MergedTree, VcsError> {
        let parents = commit.parents().block_on().map_err(backend("reading the parents"))?;
        let mut tx = self.repo.start_transaction();
        if parents.len() > 1 {
            tx.repo_mut()
                .add_heads(&parents)
                .block_on()
                .map_err(backend("indexing the parents"))?;
        }
        commit.parent_tree(tx.repo().index()).block_on().map_err(backend("merging the parents"))
    }

    /// How a conflict is written in the `markers` style; [`Markers::OnDisk`] reads jj's
    /// config.
    pub(crate) fn materialize_options(
        &self,
        markers: Markers,
    ) -> Result<ConflictMaterializeOptions, VcsError> {
        let marker_style = match markers {
            Markers::Snapshot => ConflictMarkerStyle::Snapshot,
            Markers::OnDisk => {
                let env =
                    self.access.config.clone().unwrap_or_else(config::ConfigEnv::from_process);
                config::load(&env, self.root.as_std_path())
                    .map_err(backend("reading jj's config"))?
                    .settings
                    .get(MARKER_STYLE_KEY)
                    .map_err(backend("reading jj's conflict marker style"))?
            }
        };
        Ok(ConflictMaterializeOptions {
            marker_style,
            marker_len: None,
            merge: self.repo.store().merge_options().clone(),
        })
    }

    pub(crate) fn side(
        &self,
        tree: &MergedTree,
        path: &RepoPathBuf,
        options: &ConflictMaterializeOptions,
    ) -> Result<InterdiffSide, VcsError> {
        let value =
            tree.path_value(path).block_on().map_err(backend("finding a path in a tree"))?;
        if let Some(resolved) = value.as_resolved() {
            return Ok(match self.term_content(path, resolved.as_ref())? {
                TermContent::Absent => InterdiffSide::Absent,
                TermContent::File { bytes, .. } => InterdiffSide::File(bytes),
                TermContent::Other(_) => InterdiffSide::Other,
            });
        }
        let file =
            try_materialize_file_conflict_value(self.repo.store(), path, &value, tree.labels())
                .block_on()
                .map_err(backend("reading a conflict"))?;
        Ok(file.map_or(InterdiffSide::Other, |file| {
            InterdiffSide::File(
                materialize_merge_result_to_bytes(&file.contents, &file.labels, options).to_vec(),
            )
        }))
    }
}
