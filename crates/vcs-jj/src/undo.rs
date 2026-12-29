//! The undo of an absorb, a split or a last operation, as `jj undo` writes it (spec §7.5.3, §7.5.6,
//! `DESIGN.md` §I4).

use jj_lib::object_id::ObjectId as _;
use jj_lib::op_store::{OperationId, View};
use jj_lib::operation::Operation;
use pollster::FutureExt as _;
use vcs::VcsError;

use crate::native::Mutated;
use crate::{JjError, JjRepository, Revsets, absorb, backend, split};

/// How jj-cli 0.48 names an undo (`commands/undo.rs`, `UNDO_OP_DESC_PREFIX`): `jj undo` and
/// `jj redo` read the restored operation's ID after it.
const UNDO_PREFIX: &str = "undo: restore to operation ";

/// A write that the window that made it can undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undoable {
    Absorb,
    Split,
}

impl std::fmt::Display for Undoable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Absorb => "absorb",
            Self::Split => "split",
        })
    }
}

impl Undoable {
    /// The description of the operation the write records.
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Absorb => absorb::DESCRIPTION,
            Self::Split => split::DESCRIPTION,
        }
    }

    /// What a refusal of its undo was doing.
    fn undoing(self) -> &'static str {
        match self {
            Self::Absorb => "undoing the absorb",
            Self::Split => "undoing the split",
        }
    }
}

/// The undo of an operation that is no longer the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the repository changed since that operation, which is not undone; see jj op log")]
pub struct UndoError;

/// What an undo did beside restoring the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Undone {
    /// The operation is written but the working copy could not be checked out to it:
    /// `jj workspace update-stale` updates it.
    pub stale: bool,
}

impl JjRepository {
    /// Undo the absorb that was applied at operation `applied_at`
    /// ([`Rewrite::operation`](crate::Rewrite)), as [`JjRepository::undo`] does.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::undo`].
    pub fn undo_absorb(&mut self, applied_at: &str) -> Result<Undone, VcsError> {
        self.undo(Undoable::Absorb, applied_at)
    }

    /// Undo the split that was written at operation `applied_at`
    /// ([`Split::operation`](vcs::split::Split)), as [`JjRepository::undo`] does.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::undo`].
    pub fn undo_split(&mut self, applied_at: &str) -> Result<Undone, VcsError> {
        self.undo(Undoable::Split, applied_at)
    }

    /// Undo the `write` that was made at operation `applied_at`, as `jj undo` does: restore
    /// the repository and its remote bookmarks as they were at that operation and check out
    /// its working-copy commit. Only the write itself is undone: nothing may have followed
    /// it, an edit of a file included.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::ChangedSince`] when the repository's last
    /// operation is not that write; and the errors of a write
    /// ([`JjRepository::write_conflict`]).
    pub fn undo(&mut self, write: Undoable, applied_at: &str) -> Result<Undone, VcsError> {
        self.restore_to(|this| this.written_from(write, applied_at))
    }

    /// Undo the operation with the full ID `written`, as [`JjRepository::undo`] does. It must
    /// be the last operation of the repository.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`UndoError`] when a different operation is the last one,
    /// and the errors of a write ([`JjRepository::write_conflict`]).
    pub fn undo_operation(&mut self, written: &str) -> Result<Undone, VcsError> {
        self.restore_to(|this| {
            let last = this.repo.operation();
            let parents = last.parents().block_on().map_err(backend("reading an operation"))?;
            match <[Operation; 1]>::try_from(parents) {
                Ok([parent]) if last.id().hex() == written => Ok(parent),
                _ => Err(backend("undoing an operation")(UndoError)),
            }
        })
    }

    /// Restore the repository to the operation that `parent` gives, and check out its
    /// working-copy commit.
    fn restore_to(
        &mut self,
        parent: impl FnOnce(&Self) -> Result<Operation, VcsError>,
    ) -> Result<Undone, VcsError> {
        let (rewrite, ()) = self.rewrite_with(&Revsets::default(), false, |this, repo| {
            let parent = parent(this)?;
            let restored = this.original(parent)?;
            let view = restored.view().block_on().map_err(backend("reading an operation"))?;
            repo.set_view(restored_view(view.store_view(), this.repo.view().store_view()));
            let description = format!("{UNDO_PREFIX}{}", restored.id().hex());
            let target = this.working_copy_commit()?;
            let mutated = Mutated::new(target, None, Vec::new(), description);
            Ok((mutated, ()))
        })?;
        Ok(Undone { stale: rewrite.stale })
    }

    /// The operation the `write` made at `applied_at` was made on, when that write is the
    /// repository's last operation.
    fn written_from(&self, write: Undoable, applied_at: &str) -> Result<Operation, VcsError> {
        let last = self.repo.operation();
        let parents = last.parents().block_on().map_err(backend("reading an operation"))?;
        match <[Operation; 1]>::try_from(parents) {
            Ok([parent])
                if last.metadata().description == write.description()
                    && parent.id().hex() == applied_at =>
            {
                Ok(parent)
            }
            _ => Err(backend(write.undoing())(JjError::ChangedSince(write))),
        }
    }

    /// `operation`, or when it is an undo, the operation that undo restored: jj keeps undos
    /// from chaining so.
    fn original(&self, operation: Operation) -> Result<Operation, VcsError> {
        let Some(id) = operation
            .metadata()
            .description
            .strip_prefix(UNDO_PREFIX)
            .and_then(OperationId::try_from_hex)
        else {
            return Ok(operation);
        };
        self.repo
            .loader()
            .load_operation(&id)
            .block_on()
            .map_err(backend("reading the undone operation"))
    }
}

/// `restored`'s commits, bookmarks and working copies with the git refs `current` last saw,
/// as jj-cli 0.48's `view_with_desired_portions_restored` gives an undo: the export then
/// moves git's refs back.
fn restored_view(restored: &View, current: &View) -> View {
    View {
        git_refs: current.git_refs.clone(),
        git_heads: current.git_heads.clone(),
        ..restored.clone()
    }
}
