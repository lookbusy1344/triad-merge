//! The version control systems triad opens, and the rules of each that the session follows
//! around a repository: how to find and open one. A backend's crate fills the `vcs` types;
//! its module here answers what the session asks before and around an open repository.
//!
//! [`BACKENDS`] is the registry, fixed at build time; [`of`] is the one match on
//! [`RepoKind`] that picks behaviour.

mod git;
mod jj;

use std::path::Path;

use camino::Utf8Path;
use merge_core::merge3::Inputs;
use vcs::{RepoKind, Repository, VcsError};

use crate::repository::Discovery;

pub use git::Git;
pub use jj::Jj;

/// A version control system triad can open.
pub trait Backend: Sync {
    /// The kind of repository this backend opens.
    fn kind(&self) -> RepoKind;

    /// The name of the VCS as its users type it: `git`, `jj`.
    fn name(&self) -> &'static str;

    /// The name of the directory the VCS keeps its data in, at a repository's root.
    fn store_dir(&self) -> &'static str;

    /// Whether `dir` is the root of a repository of this VCS, by what lies in it.
    fn is_root(&self, dir: &Path) -> bool;

    /// Whether a repository found by [`Backend::is_root`] is opened at once to confirm it.
    /// A backend whose probe can name what the VCS cannot open, and whose open is cheap,
    /// confirms; one whose open is costly waits for the first read.
    fn confirms_by_opening(&self) -> bool;

    /// Open the repository at `root`, without searching up, reading the run's config from
    /// `discovery`.
    ///
    /// # Errors
    ///
    /// [`VcsError::NotARepository`] when `root` holds no repository the VCS can open, and
    /// any error from opening it.
    fn open(&self, root: &Utf8Path, discovery: &Discovery)
    -> Result<Box<dyn Repository>, VcsError>;

    /// Whether a merge in one of its repositories takes jj's semantics only, so a git merge
    /// there is an error (`DESIGN.md` §B3): the VCS records conflicts that git's semantics
    /// would merge differently.
    fn only_jj_semantics(&self) -> bool;

    /// Whether a save of a working-copy file snapshots the working copy
    /// ([`Repository::snapshot`]), as a VCS that records the working copy as a commit needs.
    fn snapshots_saves(&self) -> bool;

    /// The marker length the VCS parses markers back at in a conflict of `inputs` it wrote
    /// to the working copy, for a VCS that reads only markers at least as long; `None` when
    /// it reads any length.
    fn marker_length(&self, inputs: &Inputs) -> Option<usize>;
}

/// Every backend, in the order discovery tries them at each directory: jj before git, so a
/// jj repository wins over the git store beside it.
pub static BACKENDS: [&dyn Backend; 2] = [&Jj, &Git];

/// The backend of `kind`.
#[must_use]
pub fn of(kind: RepoKind) -> &'static dyn Backend {
    match kind {
        RepoKind::Git => &Git,
        RepoKind::Jj => &Jj,
    }
}
