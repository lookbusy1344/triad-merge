//! `split`: the changes of a mutable commit, `@` by default, divided between new commits
//! under it or beside it (spec §7.5.6, `DESIGN.md` §I8). A split is a routing of
//! [`crate::absorb`] with no existing commits, with each change in the source at the start.

use std::collections::HashSet;

use camino::Utf8PathBuf;
use futures::StreamExt as _;
use jj_lib::matchers::EverythingMatcher;
use jj_lib::merged_tree::MergedTree;
use jj_lib::repo_path::RepoPath;
use pollster::FutureExt as _;
use vcs::VcsError;

use crate::absorb::{NO_COMMITS, Routed};
use crate::{AbsorbHunk, AbsorbRequest, Goes, HunkChoice, JjRepository, Start, Undoable, backend};
use vcs::split::{Split, SplitChange, SplitError, SplitRequest, SplitState};

/// The operation a write records.
pub(crate) const DESCRIPTION: &str = "split in triad";

impl JjRepository {
    /// List the changes of the commit `request.rev` names, `@` without it, to
    /// `request.paths` against its parents. With `request.apply`, write each
    /// `request.commits` entry as a new commit holding the changes `request.to` sends there,
    /// placed as `request.placement` says, in one operation. The source keeps its change ID
    /// and description, and its descendants rebase onto it.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding a [`SplitError`] or
    /// [`crate::JjError::ParallelWithChildren`] for a choice that names nothing,
    /// [`SplitError::DraggedPath`] for a choice that parts a file from the directory that
    /// replaces it, [`crate::JjError::RepositoryMoved`] when the repository has moved past
    /// `request.listed_at`; [`VcsError::UnknownRevision`] or [`VcsError::AmbiguousRevision`]
    /// when `request.rev` names no commit or several; [`VcsError::Immutable`]; and the
    /// errors of a write.
    pub fn split(&mut self, request: &SplitRequest<'_>) -> Result<Split, VcsError> {
        let choices: Vec<HunkChoice> =
            request.to.iter().map(|&(hunk, commit)| HunkChoice::New { hunk, commit }).collect();
        let routing = AbsorbRequest {
            paths: request.paths,
            into: Some(NO_COMMITS),
            choices: &choices,
            commits: request.commits,
            lines: request.lines,
            placement: request.placement,
            from: request.rev,
            start: Start::Source,
            apply: request.apply,
            listed_at: request.listed_at,
        };
        let Routed { absorbed, source } = self.route(&routing, Undoable::Split)?;
        let rewrite = &absorbed.rewrite;
        let written_source = match &rewrite.latest {
            Some(latest) if rewrite.written => Some(self.change_info(&self.commit_by_id(latest)?)?),
            _ => None,
        };
        Ok(Split {
            repo: vcs::RepoKind::Jj,
            state: SplitState::of(rewrite.written, rewrite.stale),
            operation: absorbed.operation,
            listing: absorbed.listing,
            source,
            source_id: absorbed.at,
            working_copy: absorbed.working_copy,
            divergence: absorbed.divergence,
            parents: absorbed.parents,
            has_children: absorbed.has_children,
            changes: absorbed.hunks.into_iter().map(split_change).collect(),
            skipped: absorbed.skipped,
            commits: absorbed.commits,
            messages: absorbed.messages,
            written_source,
            relist: absorbed.relist,
        })
    }
}

/// A change of a routing as a split lists it: a change that goes into no new commit stays.
fn split_change(hunk: AbsorbHunk) -> SplitChange {
    SplitChange {
        number: hunk.number,
        path: hunk.path,
        kind: hunk.kind,
        left: hunk.left,
        right: hunk.right,
        before: hunk.before,
        after: hunk.after,
        to: match hunk.goes {
            Goes::New(commit) => Some(commit),
            Goes::Into(_) | Goes::Stays(_) => None,
        },
        lines: hunk.lines,
    }
}

/// Refuse a `tree` that differs from `base` at a path outside `chosen`, as a file that a
/// write of a directory at its path removes.
pub(crate) fn confined(
    base: &MergedTree,
    tree: &MergedTree,
    chosen: &HashSet<&RepoPath>,
) -> Result<(), VcsError> {
    let mut stream = base.diff(tree, &EverythingMatcher);
    while let Some(entry) = stream.next().block_on() {
        if !chosen.contains(entry.path.as_ref()) {
            let path = Utf8PathBuf::from(entry.path.as_internal_file_string());
            return Err(backend("choosing the changes")(SplitError::DraggedPath(path)));
        }
    }
    Ok(())
}
