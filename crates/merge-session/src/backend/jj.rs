//! jj, through jj-lib.

use std::path::{Path, PathBuf};

use camino::Utf8Path;
use merge_core::merge3::Inputs;
use vcs::{RepoKind, Repository, VcsError};
use vcs_jj::JjRepository;

use super::{Backend, DiffToolSides, MergeToolFile};
use crate::env::Env;
use crate::install::{self, DiffEditor, InstallError, Installed};
use crate::repository::Discovery;

/// jj's data directory at a workspace root.
const STORE_DIR: &str = ".jj";

/// jj, in any layout: colocated with git or internal.
#[derive(Debug, Clone, Copy)]
pub struct Jj;

impl Backend for Jj {
    fn kind(&self) -> RepoKind {
        RepoKind::Jj
    }

    fn name(&self) -> &'static str {
        "jj"
    }

    fn store_dir(&self) -> &'static str {
        STORE_DIR
    }

    fn is_root(&self, dir: &Path) -> bool {
        dir.join(STORE_DIR).is_dir()
    }

    /// Opening loads the repository at its head operation: the first read opens it.
    fn confirms_by_opening(&self) -> bool {
        false
    }

    /// jj's snapshots read the run's jj config.
    fn open(
        &self,
        root: &Utf8Path,
        discovery: &Discovery,
    ) -> Result<Box<dyn Repository>, VcsError> {
        Ok(Box::new(
            JjRepository::discover(root)?
                .with_config(discovery.jj_config())
                .with_limit(discovery.limit()),
        ))
    }

    fn only_jj_semantics(&self) -> bool {
        true
    }

    /// jj's working copy is a commit, which a save changes.
    fn snapshots_saves(&self) -> bool {
        true
    }

    /// jj's materialiser lengthens markers past any run of marker characters in the inputs,
    /// and parses back only markers at least as long.
    fn marker_length(&self, inputs: &Inputs) -> Option<usize> {
        Some(merge_core::jj::marker_length(inputs))
    }

    /// `jj resolve` writes a temporary copy and names the file in the title.
    fn merge_tool_file(&self) -> MergeToolFile {
        MergeToolFile::Title
    }

    fn user_config(&self, env: &Env) -> Result<PathBuf, InstallError> {
        install::jj_config_path(env)
    }

    fn install(
        &self,
        config: &Path,
        program: &Path,
        diff_editor: DiffEditor,
    ) -> Result<Installed, InstallError> {
        install::jj(config, program, diff_editor)
    }

    /// `jj diff --tool` checks out both sides to a temporary directory.
    fn diff_tool_sides(&self) -> DiffToolSides {
        DiffToolSides::Copies
    }
}
