//! The version control systems triad opens, and the rules of each that the session follows
//! around a repository. A backend's crate fills the `vcs` types: [`Repository`] reads and
//! writes one repository. Its module here holds the VCS's fixed rules, the same for each of
//! its repositories: how to find and open one, which semantics and markers a merge there
//! takes, whether a save snapshots, how its tools call triad and where its user config lies.
//! These need no open repository, and some name `merge-core` types, which the `vcs` crates
//! do not depend on.
//!
//! [`BACKENDS`] is the registry, fixed at build time; [`of`] is the one match on
//! [`RepoKind`] that picks behaviour.

mod git;
mod jj;

use std::path::{Path, PathBuf};

use camino::Utf8Path;
use merge_core::merge3::Inputs;
use vcs::{RepoKind, Repository, VcsError};

use crate::env::Env;
use crate::install::{DiffEditor, InstallError, Installed};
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

    /// Where the VCS's merge tool call names the conflicted file.
    fn merge_tool_file(&self) -> MergeToolFile;

    /// How the sides of the VCS's diff tool call find their commits.
    fn diff_tool_sides(&self) -> DiffToolSides;

    /// The user config file the VCS reads tool entries from, as `env` locates it.
    ///
    /// # Errors
    ///
    /// [`InstallError`] when `env` names no file.
    fn user_config(&self, env: &Env) -> Result<PathBuf, InstallError>;

    /// Write the VCS's merge and diff tool entries for `program` (spec §7.1) to the config
    /// file at `config`, keeping everything else in it. A VCS with a diff editor of its own sets
    /// it as `diff_editor` says.
    ///
    /// # Errors
    ///
    /// [`InstallError`] when the file cannot be read, parsed or written, or `program` is not
    /// UTF-8. The file is then unchanged.
    fn install(
        &self,
        config: &Path,
        program: &Path,
        diff_editor: DiffEditor,
    ) -> Result<Installed, InstallError>;
}

/// Where a VCS's merge tool call names the conflicted file, whose line origins a merge looks
/// up (spec §7.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeToolFile {
    /// OUTPUT is the working-tree file: `git mergetool`.
    Output,
    /// OUTPUT is a temporary copy, and the title names the file from the root: `jj resolve`.
    Title,
}

/// How each side of a VCS's diff tool call finds the commit its lines come from (spec §7.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffToolSides {
    /// Both sides are copies: each takes the first copy candidate
    /// ([`Repository::copy_candidates`]) whose file holds its bytes. `jj diff --tool`.
    Copies,
    /// A side may be the working-tree file, annotated against its default parent by a line
    /// diff. A copy takes the first copy candidate whose file holds its bytes, else, when the
    /// index holds them, the index's base by a line diff. `git difftool`.
    WorkingTreeOrCopies,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind of repository. The match fails to compile for a new variant until it is
    /// listed here.
    fn every_kind() -> [RepoKind; 2] {
        let listed = |kind: RepoKind| match kind {
            RepoKind::Git | RepoKind::Jj => kind,
        };
        [RepoKind::Git, RepoKind::Jj].map(listed)
    }

    #[test]
    fn every_kind_has_one_backend_in_the_registry() {
        for kind in every_kind() {
            let listed: Vec<_> = BACKENDS.iter().filter(|backend| backend.kind() == kind).collect();
            assert_eq!(listed.len(), 1, "{kind:?} is listed once");
        }
        assert_eq!(BACKENDS.len(), every_kind().len(), "the registry lists no other backend");
    }

    #[test]
    fn of_gives_the_registered_backend_of_its_kind() {
        for kind in every_kind() {
            let backend = of(kind);
            assert_eq!(backend.kind(), kind);
            let registered = BACKENDS.iter().find(|listed| listed.kind() == kind).unwrap();
            assert_eq!(backend.name(), registered.name());
        }
    }
}
