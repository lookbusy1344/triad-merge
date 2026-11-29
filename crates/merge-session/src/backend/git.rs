//! git, through gix.

use std::path::Path;

use camino::Utf8Path;
use merge_core::merge3::Inputs;
use vcs::{RepoKind, Repository, VcsError};
use vcs_git::GitRepository;

use super::Backend;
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

    fn open(&self, root: &Utf8Path, _: &Discovery) -> Result<Box<dyn Repository>, VcsError> {
        Ok(Box::new(GitRepository::open(root)?))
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
}
