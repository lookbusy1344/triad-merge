//! The crate's integration tests, in one binary: one link per change instead of one per
//! file. Each file is a module.
#![expect(
    clippy::expect_used,
    reason = "test support: a failed setup fails the test, named by its message"
)]

mod a11y;
mod about;
mod absorb;
mod choices;
mod chrome;
mod collapse;
mod commit_select;
mod common;
mod converge;
mod diff;
mod diff_resolve;
mod dirs;
mod edit_tree;
mod embedded;
mod evolog;
mod git_select;
mod history;
mod images;
mod in_commit;
mod input_find;
mod input_select;
mod journal;
mod keybind;
mod languages;
mod line_ending;
mod line_picks;
mod long_lines;
mod lookalikes;
mod measure;
mod menu_bar;
mod moves;
mod open_dialog;
mod open_form;
mod origins;
mod output_change;
mod placeholders;
mod proposed;
mod read_only;
mod resolve_queue;
mod ruler;
mod save;
mod save_copy;
mod scales;
mod scroll;
mod scrollbars;
mod selection;
mod side_columns;
mod split;
mod stack;
mod syntax;
mod theme;
mod tools;
mod unusual;
mod whitespace;
mod whole;
mod window;
mod wrap;
