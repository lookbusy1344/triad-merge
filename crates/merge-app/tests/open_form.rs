//! A window form opened in an application that runs already (`merge_app::open_form`).

use std::path::Path;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, TestAppContext};
use merge_app::open_dialog::{OpenDialog, START_ID, Slot};
use merge_app::window::Watching;
use merge_app::{ExitCode, FormError, MergeWindow, open_form};
use merge_config::settings::Settings;
use merge_core::document::{Labels, MergeOptions};
use merge_session::invocation::{Edit, Merge, MergeFiles, Window};
use merge_session::repository::RunRepository;
use merge_session::{SessionError, WindowForm};
use tempfile::TempDir;

use crate::common::{self, Finished, act, press_and_wait, windows};

/// Files of a merge whose result is `A b C`, a line each.
fn files() -> TempDir {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for (name, text) in [("base", "a\nb\nc\n"), ("left", "A\nb\nc\n"), ("right", "a\nb\nC\n")] {
        std::fs::write(dir.path().join(name), text).expect("the input is written");
    }
    dir
}

fn form(window: Window, dir: &Path) -> WindowForm {
    WindowForm {
        window,
        settings: Settings::default(),
        settings_errors: Vec::new(),
        cwd: Some(dir.to_owned()),
        repo: RunRepository::none(),
        listing: None,
        journal_dir: None,
    }
}

fn merge(dir: &Path, base: &str) -> WindowForm {
    let [base, left, right, output] = [base, "left", "right", "output"].map(|name| dir.join(name));
    let merge = Merge {
        files: MergeFiles { base, left, right },
        output,
        options: MergeOptions::default(),
        flags: merge_session::invocation::DiffFlags::default(),
        semantics: merge_session::invocation::SemanticsFlags::default(),
        labels: Labels::none(),
        title: None,
        commands: None,
        listed_at: None,
    };
    form(Window::Merge(merge), dir)
}

type Opened = Result<Option<AnyWindowHandle>, FormError>;

/// Open `form` in an application that runs, and record its end.
fn open(cx: &mut TestAppContext, form: WindowForm) -> (Opened, Finished) {
    let finished = Finished::default();
    let opening = cx.update(|cx| {
        common::init(cx);
        open_form(form, Watching::Off, finished.finish(), |_| {}, cx)
    });
    assert_eq!(cx.windows().len(), 0, "the inputs load off the UI thread");
    let opened = cx.foreground_executor().block_test(opening);
    (opened, finished)
}

#[gpui_kit::test]
fn a_saved_merge_reports_its_end_and_closes_its_window(cx: &mut TestAppContext) {
    let dir = files();
    let (opened, finished) = open(cx, merge(dir.path(), "base"));
    let window = opened.expect("the form opens").expect("a window opens");
    assert_eq!(finished.codes(), []);
    press_and_wait(cx, window, "secondary-q");
    assert_eq!(finished.codes(), [ExitCode::Resolved]);
    assert_eq!(std::fs::read(dir.path().join("output")).expect("written"), b"A\nb\nC\n");
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn a_missing_input_gives_a_typed_error_and_no_window(cx: &mut TestAppContext) {
    let dir = files();
    let (opened, finished) = open(cx, merge(dir.path(), "missing"));
    let missing = dir.path().join("missing");
    assert!(matches!(
        opened,
        Err(FormError::Session(SessionError::Read { path, .. })) if path == missing
    ));
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(finished.codes(), []);
}

#[gpui_kit::test]
fn a_selection_between_equal_directories_ends_without_a_window(cx: &mut TestAppContext) {
    let dir = files();
    let [left, right, output] = ["before", "after", "kept"].map(|name| dir.path().join(name));
    for tree in [&left, &right, &output] {
        std::fs::create_dir(tree).expect("the directory is made");
        std::fs::write(tree.join("same"), "a\n").expect("the file is written");
    }
    let edit = Edit { left, right, output, title: None };
    let (opened, finished) = open(cx, form(Window::Edit(edit), dir.path()));
    assert!(matches!(opened, Ok(None)), "{opened:?}");
    assert_eq!(finished.codes(), [ExitCode::Resolved]);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn the_window_that_the_open_dialog_starts_closes_at_its_end(cx: &mut TestAppContext) {
    let dir = files();
    let (dialog, finished) = filled_dialog(cx, dir.path());
    common::click_and_wait(cx, dialog, START_ID);
    assert_eq!(windows::<OpenDialog>(cx).len(), 0);
    let (merge, _) = common::only_window::<MergeWindow>(cx);
    press_and_wait(cx, merge, "secondary-w");
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn a_dialog_removed_at_any_step_of_its_start_ends_one_time_with_no_window(cx: &mut TestAppContext) {
    let dir = files();
    for steps in 0.. {
        let (dialog, finished) = filled_dialog(cx, dir.path());
        act(cx, dialog, |window, cx| window.click(START_ID, cx));
        let starting = (0..steps).all(|_| cx.executor().tick());
        let removed = dialog.update(cx, |_, window, _| window.remove_window());
        cx.run_until_parked();
        if removed.is_err() {
            assert_eq!(windows::<MergeWindow>(cx).len(), 1, "the merge took the place");
            assert_eq!(finished.codes(), []);
            break;
        }
        assert!(starting, "the dialog closes when the merge opens");
        assert_eq!(finished.codes(), [ExitCode::Cancelled], "after {steps} steps");
        assert_eq!(cx.windows().len(), 0, "after {steps} steps");
    }
}

/// The open dialog with the files of `dir` in its slots.
fn filled_dialog(cx: &mut TestAppContext, dir: &Path) -> (AnyWindowHandle, Finished) {
    let (opened, finished) = open(cx, form(Window::OpenDialog, dir));
    let dialog = opened.expect("the form opens").expect("a window opens");
    act(cx, dialog, |window, cx| {
        for (slot, name) in [
            (Slot::Base, "base"),
            (Slot::Left, "left"),
            (Slot::Right, "right"),
            (Slot::Output, "output"),
        ] {
            window.click(slot.id(), cx);
            window.input(&dir.join(name).to_string_lossy(), cx);
        }
    });
    cx.run_until_parked();
    (dialog, finished)
}
