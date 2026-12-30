//! The writes of a description: `jj describe` and `jj commit`, for a host that shows a commit
//! with a field for its message (`docs/embedding.md`).

use jj_lib::commit::Commit;
use jj_lib::object_id::ObjectId as _;
use jj_lib::op_store::RefTarget;
use jj_lib::ref_name::RefName;
use jj_lib::repo::{MutableRepo, Repo as _};
use pollster::FutureExt as _;
use vcs::VcsError;

use crate::native::{Mutated, current};
use crate::{JjRepository, backend};

/// Why a write of a description writes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DescribeError {
    /// The commit has a different description from the one that the caller read.
    #[error("the description changed since it was read; nothing is written")]
    DescriptionChanged,
    /// The commit to commit is not `@`.
    #[error("the working-copy commit changed; nothing is written")]
    WorkingCopyMoved,
    /// The bookmark has a conflict, or a move to the new commit would go sideways or back.
    #[error("the bookmark is not on an ancestor of the commit; nothing is written")]
    BookmarkNotBelow,
}

/// A description that is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    /// The commit with the description.
    pub commit: vcs::CommitId,
    /// The full ID of the operation, for [`JjRepository::undo_operation`]. None when the commit
    /// had the description already, so there is no operation.
    pub operation: Option<String>,
    /// The operation is written but the working copy could not be checked out to it:
    /// `jj workspace update-stale` updates it.
    pub stale: bool,
}

/// `text` as jj stores a description: no blank end, then one line break. An empty text stays
/// empty.
fn stored(text: &str) -> String {
    match text.trim_end() {
        "" => String::new(),
        text => format!("{text}\n"),
    }
}

impl JjRepository {
    /// Give the change of commit `id` the description `text`, as `jj describe` does. Its
    /// descendants rebase onto it. `was` is the description that the caller read.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`DescribeError::DescriptionChanged`] when the commit does
    /// not have the description `was`; [`VcsError::UnknownRevision`] when the change is gone and
    /// [`VcsError::AmbiguousRevision`] when `id` is hidden and its change is divergent;
    /// [`VcsError::Immutable`]; and the errors of a write ([`JjRepository::write_conflict`]).
    pub fn describe_commit(
        &mut self,
        id: &vcs::CommitId,
        was: &str,
        text: &str,
    ) -> Result<Described, VcsError> {
        self.write_description(id, was, |repo, target| {
            let text = stored(text);
            if text != target.description() {
                write_with(repo, target, text)?;
            }
            Ok(format!("describe commit {}", target.id().hex()))
        })
    }

    /// Give `@` the description `text` and start a new empty `@` on it, as `jj commit` does.
    /// Each workspace that is at the commit goes to the new one. No bookmark moves. `id` is
    /// the working-copy commit that the caller read, and `was` its description. All files on
    /// disk go into the commit.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::describe_commit`], and [`VcsError::Backend`] holding
    /// [`DescribeError::WorkingCopyMoved`] when `@` is a different change now.
    pub fn commit_working_copy(
        &mut self,
        id: &vcs::CommitId,
        was: &str,
        text: &str,
    ) -> Result<Described, VcsError> {
        self.commit_at(id, was, text, None)
    }

    /// [`JjRepository::commit_working_copy`], and in the same operation move the local bookmark
    /// `bookmark` forward to the commit. If there is no such bookmark, it is made there.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::commit_working_copy`], and [`VcsError::Backend`] holding
    /// [`DescribeError::BookmarkNotBelow`] when the bookmark has a conflict or is not on `@` or
    /// an ancestor of it.
    pub fn commit_working_copy_to(
        &mut self,
        id: &vcs::CommitId,
        was: &str,
        text: &str,
        bookmark: &str,
    ) -> Result<Described, VcsError> {
        self.commit_at(id, was, text, Some(RefName::new(bookmark)))
    }

    fn commit_at(
        &mut self,
        id: &vcs::CommitId,
        was: &str,
        text: &str,
        bookmark: Option<&RefName>,
    ) -> Result<Described, VcsError> {
        let at = self.workspace.clone();
        self.write_description(id, was, |repo, target| {
            if repo.view().get_wc_commit_id(&at) != Some(target.id()) {
                return Err(backend("committing @")(DescribeError::WorkingCopyMoved));
            }
            let workspaces = repo.view().workspaces_for_wc_commit_id(target.id());
            if let Some(bookmark) = bookmark {
                check_below(repo, bookmark, target)?;
            }
            let commit = write_with(repo, target, stored(text))?;
            if let Some(bookmark) = bookmark {
                let to = RefTarget::normal(commit.id().clone());
                repo.set_local_bookmark_target(bookmark, to);
            }
            let child = repo
                .new_commit(vec![commit.id().clone()], commit.tree())
                .write()
                .block_on()
                .map_err(backend("writing the new @"))?;
            for workspace in workspaces {
                repo.edit(workspace, &child).block_on().map_err(backend("moving @"))?;
            }
            Ok(format!("commit {}", target.id().hex()))
        })
    }

    /// Rewrite the commit that `id` is now through `write`, which gives the name of the
    /// operation.
    fn write_description(
        &mut self,
        id: &vcs::CommitId,
        was: &str,
        write: impl FnOnce(&mut MutableRepo, &Commit) -> Result<String, VcsError>,
    ) -> Result<Described, VcsError> {
        let revsets = self.revsets()?;
        let rewrite = self.rewrite(&revsets, false, |this, repo| {
            // The snapshot rewrites `@`, so the caller can hold its former commit.
            let target = current(this.repo.as_ref(), &this.commit_by_id(id)?)?;
            this.check_mutable(std::slice::from_ref(&target), &revsets)?;
            if target.description() != was {
                return Err(backend("writing a description")(DescribeError::DescriptionChanged));
            }
            let name = write(repo, &target)?;
            Ok(Mutated::new(target.clone(), None, vec![target], name))
        })?;
        let commit = rewrite.latest.unwrap_or_else(|| id.clone());
        let operation = rewrite.written.then(|| self.repo.op_id().hex());
        Ok(Described { commit, operation, stale: rewrite.stale })
    }
}

/// Check that a move of `bookmark` to `target` goes forward, or makes the bookmark.
fn check_below(repo: &MutableRepo, bookmark: &RefName, target: &Commit) -> Result<(), VcsError> {
    let now = repo.view().get_local_bookmark(bookmark);
    let is_below = match now.as_normal() {
        Some(now) => repo
            .index()
            .is_ancestor(now, target.id())
            .block_on()
            .map_err(backend("reading the index"))?,
        None => now.is_absent(),
    };
    if is_below {
        Ok(())
    } else {
        Err(backend("moving a bookmark")(DescribeError::BookmarkNotBelow))
    }
}

fn write_with(repo: &mut MutableRepo, target: &Commit, text: String) -> Result<Commit, VcsError> {
    repo.rewrite_commit(target)
        .block_on()
        .set_description(text)
        .write()
        .block_on()
        .map_err(backend("writing the commit"))
}
