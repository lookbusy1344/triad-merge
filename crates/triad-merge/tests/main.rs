//! The crate's integration tests, in one binary: one link per change instead of one per
//! file. Each file is a module.
#![expect(
    clippy::expect_used,
    reason = "test support: a failed setup fails the test, named by its message"
)]

mod converge;
mod edit;
mod edit_dirs;
mod forward;
mod git_select;
mod gui;
mod headless;
mod icon;
mod inspect;
mod jj_native;
mod resolve;
mod semantics;
mod tool_integration;

use std::path::PathBuf;

/// The directory for the logs of the binary in all tests. It is in the target directory, because
/// a temporary directory in a `static` stays on the disk after the test process.
fn log_dir() -> PathBuf {
    [env!("CARGO_TARGET_TMPDIR"), "triad-merge-logs"].iter().collect()
}

/// The path of a settings file that no test makes.
fn no_file(name: &str) -> PathBuf {
    [env!("CARGO_TARGET_TMPDIR"), "triad-merge-no-files", name].iter().collect()
}
