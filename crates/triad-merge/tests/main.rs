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
