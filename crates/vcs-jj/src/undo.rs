//! The undo of an absorb, as `jj undo` writes it (spec §7.5.3, `DESIGN.md` §I4).

use jj_lib::object_id::ObjectId as _;
use jj_lib::op_store::{OperationId, View};
use jj_lib::operation::Operation;
use pollster::FutureExt as _;
use vcs::VcsError;

use crate::native::Mutated;
use crate::{JjError, JjRepository, Revsets, absorb, backend};

/// How jj-cli 0.48 names an undo (`commands/undo.rs`, `UNDO_OP_DESC_PREFIX`): `jj undo` and
/// `jj redo` read the restored operation's ID after it.
const UNDO_PREFIX: &str = "undo: restore to operation ";

/// What an undo did beside restoring the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Undone {
    /// The operation is written but the working copy could not be checked out to it:
    /// `jj workspace update-stale` updates it.
    pub stale: bool,
}

impl JjRepository {
    /// Undo the absorb that was applied at operation `applied_at`
    /// ([`Rewrite::operation`](crate::Rewrite)), as `jj undo` does: restore the repository
    /// and its remote bookmarks as they were at that operation and check out its
    /// working-copy commit. Only the absorb itself is undone: nothing may have followed it,
    /// an edit of a file included.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::ChangedSinceAbsorb`] when the repository's
    /// last operation is not that absorb; and the errors of a write
    /// ([`JjRepository::write_conflict`]).
    pub fn undo_absorb(&mut self, applied_at: &str) -> Result<Undone, VcsError> {
        let (rewrite, ()) = self.rewrite_with(&Revsets::default(), false, |this, repo| {
            let parent = this.absorbed_from(applied_at)?;
            let restored = this.original(parent)?;
            let view = restored.view().block_on().map_err(backend("reading an operation"))?;
            repo.set_view(restored_view(view.store_view(), this.repo.view().store_view()));
            let mutated = Mutated {
                description: format!("{UNDO_PREFIX}{}", restored.id().hex()),
                target: this.working_copy_commit()?,
                path: None,
                roots: Vec::new(),
            };
            Ok((mutated, ()))
        })?;
        Ok(Undone { stale: rewrite.stale })
    }

    /// The operation the absorb applied at `applied_at` was made on, when that absorb is the
    /// repository's last operation.
    fn absorbed_from(&self, applied_at: &str) -> Result<Operation, VcsError> {
        let last = self.repo.operation();
        let parents = last.parents().block_on().map_err(backend("reading an operation"))?;
        match <[Operation; 1]>::try_from(parents) {
            Ok([parent])
                if last.metadata().description == absorb::DESCRIPTION
                    && parent.id().hex() == applied_at =>
            {
                Ok(parent)
            }
            _ => Err(backend("undoing the absorb")(JjError::ChangedSinceAbsorb)),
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
