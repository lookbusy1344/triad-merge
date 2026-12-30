//! git, through gix.

use std::path::{Path, PathBuf};

use camino::Utf8Path;
use merge_core::merge3::Inputs;
use vcs::{RepoKind, Repository, VcsError};
use vcs_git::GitRepository;

use super::{Backend, DiffToolSides, MergeToolFile};
use crate::env::Env;
use crate::install::{self, DiffEditor, InstallError, Installed};
use crate::repository::Discovery;

/// git's data directory, or the `.git` file of a linked work tree or submodule.
const STORE_DIR: &str = ".git";

/// git.
#[derive(Debug, Clone, Copy)]
pub struct Git;

impl Backend for Git {
    fn kind(&self) -> RepoKind {
        RepoKind::Git
    }

    fn name(&self) -> &'static str {
        "git"
    }

    fn store_dir(&self) -> &'static str {
        STORE_DIR
    }

    /// A `.git` file, as in a linked work tree, counts.
    fn is_root(&self, dir: &Path) -> bool {
        dir.join(STORE_DIR).exists()
    }

    /// A `.git` git cannot open names no repository, and opening is cheap.
    fn confirms_by_opening(&self) -> bool {
        true
    }

    fn open(
        &self,
        root: &Utf8Path,
        discovery: &Discovery,
    ) -> Result<Box<dyn Repository>, VcsError> {
        Ok(Box::new(
            GitRepository::open(root)?
                .with_limit(discovery.limit())
                .with_write_queue(discovery.write_queue()),
        ))
    }

    fn only_jj_semantics(&self) -> bool {
        false
    }

    /// git takes the working tree in at `git add`.
    fn snapshots_saves(&self) -> bool {
        false
    }

    fn marker_length(&self, _: &Inputs) -> Option<usize> {
        None
    }

    /// `git mergetool` writes the working-tree file.
    fn merge_tool_file(&self) -> MergeToolFile {
        MergeToolFile::Output
    }

    fn user_config(&self, env: &Env) -> Result<PathBuf, InstallError> {
        install::git_config_path(env)
    }

    /// git has no diff editor to set.
    fn install(
        &self,
        config: &Path,
        program: &Path,
        _: DiffEditor,
    ) -> Result<Installed, InstallError> {
        install::git(config, program)
    }

    /// `git difftool` passes the working-tree file itself for a side that is the working
    /// tree, and a temporary copy for any other.
    fn diff_tool_sides(&self) -> DiffToolSides {
        DiffToolSides::WorkingTreeOrCopies
    }
}
