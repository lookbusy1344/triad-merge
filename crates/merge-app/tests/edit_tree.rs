//! Headless tests of the window that chooses changes across two trees, as `triad-merge edit`
//! opens it on directories (spec §6.1).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Entity, Focusable as _, Pixels, TestAppContext, px};
use merge_app::toolbar::{SAVE_AND_EXIT_ID, SAVE_ID};
use merge_app::tree_window::{
    self, COUNT_ID, INSTRUCTIONS_ID, KEEP_ALL_ID, LIST_ID, TreeStart, TreeWindow, file_id, keep_id,
    page_version_id,
};
use merge_app::window::{INPUT_LINES_ID, SAVE_NOTE_ID, TOOLBAR_ID, pick_id};
use merge_app::{ExitCode, MergeWindow, WindowSettings};
use merge_content::ByteLimit;
use merge_core::document::OutputEnding;
use merge_core::merge3::{LEFT, RIGHT};
use merge_session::edit_tree::Tree;
use merge_session::invocation::Edit;
use merge_view::rows::RowIx;
use tempfile::TempDir;

use crate::common::tool_window::{HEADER_HEIGHT, LIST_INSET, ROW_HEIGHT, SIDE};
use crate::common::{
    self, act, bounds, click_and_wait as click, is_selected, label, press_and_wait as press,
};

type Files<'a> = &'a [(&'a str, &'a [u8])];

/// Two changes in `a.txt`, an added `b.txt`, a binary `c.bin` and a deleted `gone.txt`.
const BEFORE: Files =
    &[("a.txt", b"a\nb\nc\nd\ne\n"), ("c.bin", b"1\0"), ("gone.txt", b"g\n"), ("same.txt", b"s\n")];
const AFTER: Files = &[
    ("a.txt", b"a\nB\nc\nD\ne\n"),
    ("b.txt", b"new\n"),
    ("c.bin", b"2\0\0"),
    ("same.txt", b"s\n"),
];
const A: usize = 0;
const B: usize = 1;
const BIN: usize = 2;
const GONE: usize = 3;
const FILES: [usize; 4] = [A, B, BIN, GONE];

const PARENT: usize = 0;
/// The row of `a.txt`'s first change.
const FIRST: RowIx = RowIx::new(1);
/// STYLE.md: the list of `edit` on two trees.
const LIST_WIDTH: Pixels = px(260.);

struct Opened {
    dir: TempDir,
    window: AnyWindowHandle,
    view: Entity<TreeWindow>,
    finished: common::Finished,
}

fn trees(left: Files, right: Files) -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    for (side, files) in [("left", left), ("right", right), ("output", right)] {
        let root = dir.path().join(side);
        fs::create_dir(&root).expect("made");
        for (name, bytes) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().expect("a directory")).expect("made");
            fs::write(path, bytes).expect("written");
        }
    }
    dir
}

fn open(cx: &mut TestAppContext, dir: TempDir) -> Opened {
    open_with(cx, dir, WindowSettings::default())
}

fn open_with(cx: &mut TestAppContext, dir: TempDir, settings: WindowSettings) -> Opened {
    let opened = open_unparked(cx, dir, settings);
    cx.run_until_parked();
    opened
}

/// The window as it shows, before its background work runs.
fn open_unparked(cx: &mut TestAppContext, dir: TempDir, settings: WindowSettings) -> Opened {
    let [left, right, output] = ["left", "right", "output"].map(|side| dir.path().join(side));
    let tree =
        Tree::read(Edit { left, right, output, title: None }, ByteLimit::default()).expect("reads");
    let start =
        TreeStart { tree, repo: None, settings, errors: Vec::new(), proposed: BTreeMap::new() };
    let finished = common::Finished::default();
    let (window, view) =
        common::open_rendered(cx, |cx| tree_window::start(start, finished.finish(), cx));
    Opened { dir, window, view, finished }
}

fn opened(cx: &mut TestAppContext) -> Opened {
    open(cx, trees(BEFORE, AFTER))
}

impl Opened {
    fn output(&self, name: &str) -> PathBuf {
        self.dir.path().join("output").join(name)
    }

    fn written(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.output(name)).ok()
    }

    fn page(&self, cx: &mut TestAppContext) -> Entity<MergeWindow> {
        cx.read(|cx| self.view.read(cx).page().clone())
    }

    fn shown(&self, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| self.view.read(cx).shown())
    }

    /// The result's text, which the editor and the core agree on.
    fn result(&self, cx: &mut TestAppContext) -> String {
        let page = self.page(cx);
        let (editor, core) = common::texts(cx, &page);
        assert_eq!(editor, core);
        core
    }

    /// What each file's mark says is kept.
    fn marks(&self, cx: &mut TestAppContext) -> [String; 4] {
        FILES.map(|ix| {
            let name = label(cx, self.window, keep_id(ix));
            name.rsplit_once(", ").expect("a state").1.to_owned()
        })
    }

    fn list_focused(&self, cx: &mut TestAppContext) -> bool {
        act(cx, self.window, |window, cx| {
            window.focused(cx).is_some_and(|focus| {
                let result = self.view.read(cx).page().read(cx).result_editor().clone();
                !result.focus_handle(cx).is_focused(window) && focus.is_focused(window)
            })
        })
    }
}

fn answer(cx: &mut TestAppContext, button: &str) {
    assert!(cx.has_pending_prompt(), "a question is open");
    cx.simulate_prompt_answer(button);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_list_names_each_file_its_change_and_that_it_is_kept(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    assert_eq!(label(cx, window, COUNT_ID), "Select changes · 4 files");
    let mut visual = gpui_kit::VisualTestContext::from_window(window, cx);
    assert_eq!(visual.window_title().as_deref(), Some("Select changes"));
    let rows = FILES.map(|ix| label(cx, window, file_id(ix)));
    assert_eq!(
        rows,
        [
            "a.txt modified, kept",
            "b.txt added, kept",
            "c.bin modified, kept",
            "gone.txt deleted, kept",
        ]
    );
    assert!(is_selected(cx, window, file_id(A)));
    assert_eq!(opened.result(cx), "a\nB\nc\nD\ne\n");
}

/// STYLE.md: 260 px wide, a 32 px header with its text 12 px in, rows of 24 px inset 4 px.
#[gpui_kit::test]
fn the_list_stands_left_of_the_panes_under_the_toolbar(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    let [list, count, row, all, mark, lines, toolbar] = [
        LIST_ID.into(),
        COUNT_ID.into(),
        file_id(A),
        KEEP_ALL_ID.into(),
        keep_id(A),
        INPUT_LINES_ID.into(),
        TOOLBAR_ID.into(),
    ]
    .map(|id: gpui_kit::ElementId| bounds(cx, window, id));
    assert_eq!(list.left(), px(0.));
    assert_eq!(lines.left(), LIST_WIDTH);
    assert_eq!(lines.right(), common::viewport_width(cx, window));
    assert!(list.top() - HEADER_HEIGHT - px(1.) >= toolbar.bottom());
    assert_eq!(count.left(), SIDE);
    assert_eq!(count.center().y, list.top() - px(1.) - HEADER_HEIGHT / 2.);
    assert_eq!((row.left(), row.top()), (LIST_INSET, list.top() + LIST_INSET));
    assert_eq!(row.size.height, ROW_HEIGHT);
    assert_eq!(mark.right(), all.right(), "the marks stand in one column");
}

#[gpui_kit::test]
fn a_long_path_leaves_its_mark_in_the_column(cx: &mut TestAppContext) {
    let long = format!("{}/{}.txt", "directory".repeat(10), "file".repeat(20));
    let opened = open(cx, trees(&[], &[("a.txt", b"a\n"), (&long, b"l\n")]));
    let [short, long] = [0, 1].map(|ix| bounds(cx, opened.window, keep_id(ix)));
    assert_eq!((long.left(), long.right()), (short.left(), short.right()));
    assert_eq!(bounds(cx, opened.window, file_id(1)).right(), LIST_WIDTH - px(1.) - LIST_INSET);
}

#[gpui_kit::test]
fn the_result_heading_shows_the_separator_of_the_platform(cx: &mut TestAppContext) {
    let opened = open(cx, trees(&[], &[("src/deep/a.txt", b"a\n")]));
    let page = opened.page(cx);
    let title = cx.read(|cx| page.read(cx).result_title().to_string());
    assert_eq!(title, ["src", "deep", "a.txt"].join(std::path::MAIN_SEPARATOR_STR));
}

#[gpui_kit::test]
fn a_click_shows_a_file_and_the_first_keeps_its_choices_and_undo_steps(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, pick_id(PARENT, FIRST));
    assert_eq!(opened.result(cx), "a\nb\nc\nD\ne\n");
    assert_eq!(opened.marks(cx), ["kept in part", "kept", "kept", "kept"]);
    click(cx, window, file_id(B));
    assert_eq!((opened.shown(cx), opened.result(cx).as_str()), (B, "new\n"));
    assert!(is_selected(cx, window, file_id(B)));
    click(cx, window, file_id(A));
    assert_eq!(opened.result(cx), "a\nb\nc\nD\ne\n");
    press(cx, window, "secondary-z");
    assert_eq!(opened.result(cx), "a\nB\nc\nD\ne\n");
    assert_eq!(opened.marks(cx), ["kept"; 4]);
}

#[gpui_kit::test]
fn a_mark_drops_its_file_without_showing_it(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, keep_id(GONE));
    assert_eq!(opened.marks(cx), ["kept", "kept", "kept", "dropped"]);
    assert_eq!(opened.shown(cx), A);
    click(cx, window, file_id(GONE));
    assert_eq!(opened.result(cx), "g\n", "the file is back");
    press(cx, window, "secondary-z");
    assert_eq!(opened.result(cx), "", "the drop is the file's first undo step");
    assert_eq!(opened.marks(cx), ["kept"; 4]);
}

#[gpui_kit::test]
fn a_mark_keeps_the_rest_of_a_file_kept_in_part_then_drops_it(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, pick_id(PARENT, FIRST));
    click(cx, window, keep_id(A));
    assert_eq!(opened.result(cx), "a\nB\nc\nD\ne\n");
    click(cx, window, keep_id(A));
    assert_eq!(opened.result(cx), "a\nb\nc\nd\ne\n");
    assert_eq!(opened.marks(cx)[A], "dropped");
}

#[gpui_kit::test]
fn the_headers_mark_drops_every_file_then_keeps_them(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    assert_eq!(label(cx, window, KEEP_ALL_ID), "Keep every file, kept");
    click(cx, window, KEEP_ALL_ID);
    assert_eq!(opened.marks(cx), ["dropped"; 4]);
    assert_eq!(opened.result(cx), "a\nb\nc\nd\ne\n");
    click(cx, window, keep_id(B));
    assert_eq!(label(cx, window, KEEP_ALL_ID), "Keep every file, kept in part");
    click(cx, window, KEEP_ALL_ID);
    assert_eq!(opened.marks(cx), ["kept"; 4]);
}

#[gpui_kit::test]
fn the_lists_keys_show_files_and_keep_or_drop_them(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    press(cx, window, "down");
    assert_eq!(opened.shown(cx), B);
    press(cx, window, "space");
    assert_eq!(opened.marks(cx), ["kept", "dropped", "kept", "kept"]);
    press(cx, window, "shift-space");
    assert_eq!(opened.marks(cx), ["kept"; 4], "one was dropped, so all are kept");
    press(cx, window, "up");
    press(cx, window, "up");
    assert_eq!(opened.shown(cx), A);
    for _ in FILES {
        press(cx, window, "down");
    }
    assert_eq!(opened.shown(cx), GONE);
}

#[gpui_kit::test]
fn enter_goes_to_the_panes_and_the_list_key_back(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    assert!(opened.list_focused(cx), "the list has the keys at first");
    press(cx, window, "enter");
    assert!(!opened.list_focused(cx));
    press(cx, window, "secondary-shift-e");
    assert!(opened.list_focused(cx));
    press(cx, window, "secondary-shift-e");
    assert!(!opened.list_focused(cx));
}

#[gpui_kit::test]
fn the_next_change_after_the_last_of_a_file_is_in_the_next_file(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    press(cx, window, "enter");
    press(cx, window, "secondary-down");
    assert_eq!(opened.shown(cx), A, "the file's second change");
    press(cx, window, "secondary-down");
    assert_eq!(opened.shown(cx), B);
    press(cx, window, "secondary-down");
    assert_eq!(opened.shown(cx), BIN);
    press(cx, window, "secondary-down");
    press(cx, window, "secondary-down");
    assert_eq!(opened.shown(cx), GONE, "the last file stays");
    for _ in 0..3 {
        press(cx, window, "secondary-up");
    }
    assert_eq!(opened.shown(cx), A);
    // The caret is on the file's last change, so its choice key drops that one.
    press(cx, window, "secondary-1");
    assert_eq!(opened.result(cx), "a\nB\nc\nd\ne\n");
}

#[gpui_kit::test]
fn a_file_without_lines_shows_its_two_versions(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, file_id(BIN));
    assert_eq!(label(cx, window, page_version_id(LEFT)), "Parent Binary file 2 bytes");
    assert_eq!(label(cx, window, page_version_id(RIGHT)), "Change Binary file 3 bytes");
    let chosen = |cx: &mut TestAppContext| {
        [LEFT, RIGHT].map(|side| is_selected(cx, window, page_version_id(side)))
    };
    assert_eq!(chosen(cx), [false, true]);
    click(cx, window, page_version_id(LEFT));
    assert_eq!(chosen(cx), [true, false]);
    assert_eq!(opened.marks(cx), ["kept", "kept", "dropped", "kept"]);
    press(cx, window, "down");
    assert_eq!(chosen(cx), [false, true]);
    press(cx, window, "secondary-1");
    assert_eq!(chosen(cx), [true, false]);
    press(cx, window, "secondary-z");
    press(cx, window, "secondary-z");
    press(cx, window, "secondary-z");
    assert_eq!(chosen(cx), [false, true]);
    let page = opened.page(cx);
    let status = cx.read(|cx| page.read(cx).status_text().to_string());
    assert!(status.ends_with("1 of 1 change kept"), "{status}");
}

#[gpui_kit::test]
fn a_mark_changes_the_version_a_shown_file_without_lines_takes(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, keep_id(BIN));
    click(cx, window, file_id(BIN));
    assert!(is_selected(cx, window, page_version_id(LEFT)), "dropped before it showed");
    click(cx, window, keep_id(BIN));
    assert!(is_selected(cx, window, page_version_id(RIGHT)));
    click(cx, window, KEEP_ALL_ID);
    assert!(is_selected(cx, window, page_version_id(LEFT)));
    press(cx, window, "secondary-q");
    assert_eq!(opened.written("c.bin").as_deref(), Some(&b"1\0"[..]));
}

#[gpui_kit::test]
fn a_file_dropped_then_shown_but_not_changed_is_saved_as_dropped(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, keep_id(GONE));
    click(cx, window, file_id(GONE));
    press(cx, window, "secondary-q");
    assert_eq!(opened.written("gone.txt").as_deref(), Some(&b"g\n"[..]));
}

#[gpui_kit::test]
fn save_and_exit_writes_every_file_as_chosen(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, pick_id(PARENT, FIRST));
    for ix in [B, BIN, GONE] {
        click(cx, window, keep_id(ix));
    }
    assert_eq!(opened.written("b.txt").as_deref(), Some(&b"new\n"[..]), "nothing written yet");
    press(cx, window, "secondary-q");
    assert_eq!(opened.written("a.txt").as_deref(), Some(&b"a\nb\nc\nD\ne\n"[..]));
    assert_eq!(opened.written("b.txt"), None);
    assert_eq!(opened.written("c.bin").as_deref(), Some(&b"1\0"[..]));
    assert_eq!(opened.written("gone.txt").as_deref(), Some(&b"g\n"[..]));
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
}

/// The application that holds a window can remove it, and the view goes with it.
#[gpui_kit::test]
fn a_save_continues_after_the_removal_of_the_window(cx: &mut TestAppContext) {
    let opened = opened(cx);
    click(cx, opened.window, keep_id(B));
    act(cx, opened.window, |window, cx| window.press("secondary-s", cx));
    let Opened { dir, window, view, .. } = opened;
    drop(view);
    act(cx, window, |window, _| window.remove_window());
    cx.run_until_parked();
    assert!(!dir.path().join("output").join("b.txt").exists());
}

#[gpui_kit::test]
fn typed_text_is_saved_with_the_files_shown_before(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    press(cx, window, "enter");
    common::type_text(cx, window, "x");
    click(cx, window, file_id(B));
    press(cx, window, "enter");
    common::type_text(cx, window, "y");
    press(cx, window, "secondary-q");
    assert_eq!(opened.written("a.txt").as_deref(), Some(&b"a\nxB\nc\nD\ne\n"[..]));
    assert_eq!(opened.written("b.txt").as_deref(), Some(&b"ynew\n"[..]));
}

#[gpui_kit::test]
fn save_writes_and_the_choosing_goes_on(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, keep_id(B));
    press(cx, window, "secondary-s");
    assert_eq!(opened.written("b.txt"), None);
    assert_eq!(label(cx, window, SAVE_NOTE_ID), "Saved");
    assert_eq!(opened.finished.codes(), []);
    click(cx, window, pick_id(PARENT, FIRST));
    assert_eq!(opened.result(cx), "a\nb\nc\nD\ne\n", "the pages take commands again");
    press(cx, window, "secondary-w");
    answer(cx, "Discard");
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved], "the first save stands");
    assert_eq!(opened.written("a.txt").as_deref(), Some(&b"a\nB\nc\nD\ne\n"[..]));
}

#[gpui_kit::test]
fn cancel_without_a_choice_ends_at_once_with_2(cx: &mut TestAppContext) {
    let opened = opened(cx);
    press(cx, opened.window, "down");
    press(cx, opened.window, "secondary-w");
    assert!(!cx.has_pending_prompt());
    assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
}

#[gpui_kit::test]
fn cancel_asks_when_a_file_not_shown_was_dropped(cx: &mut TestAppContext) {
    let opened = opened(cx);
    click(cx, opened.window, keep_id(GONE));
    press(cx, opened.window, "secondary-w");
    answer(cx, "Keep Editing");
    assert_eq!(opened.finished.codes(), []);
    press(cx, opened.window, "secondary-w");
    answer(cx, "Discard");
    assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
    assert_eq!(opened.written("gone.txt"), None);
}

#[gpui_kit::test]
fn the_close_questions_save_writes_and_ends_with_0(cx: &mut TestAppContext) {
    let opened = opened(cx);
    click(cx, opened.window, keep_id(GONE));
    press(cx, opened.window, "secondary-w");
    answer(cx, "Save & Exit");
    assert_eq!(opened.written("gone.txt").as_deref(), Some(&b"g\n"[..]));
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn a_selection_that_cannot_stand_writes_nothing_and_the_window_stays(cx: &mut TestAppContext) {
    // The file `d` became a directory.
    let opened = open(cx, trees(&[("d", b"d\n")], &[("d/e", b"e\n")]));
    let window = opened.window;
    click(cx, window, keep_id(0));
    press(cx, window, "secondary-q");
    let detail = cx.pending_prompt().expect("an alert").1;
    assert_eq!(detail, "cannot keep both d and d/e: d would be a file and a directory");
    answer(cx, "OK");
    assert_eq!(opened.finished.codes(), []);
    assert_eq!(opened.written("d/e").as_deref(), Some(&b"e\n"[..]));
    click(cx, window, keep_id(1));
    press(cx, window, "secondary-q");
    assert_eq!(opened.written("d").as_deref(), Some(&b"d\n"[..]));
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
}

/// A save that failed part way leaves OUTPUT mixed, so a discard must not end with 0.
#[gpui_kit::test]
fn a_failed_write_takes_back_the_code_of_the_save_before(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, keep_id(B));
    press(cx, window, "secondary-s");
    // A directory with a file in it stands where `gone.txt` must come back.
    fs::create_dir(opened.output("gone.txt")).expect("made");
    fs::write(opened.output("gone.txt").join("in"), "x").expect("written");
    click(cx, window, keep_id(GONE));
    press(cx, window, "secondary-q");
    answer(cx, "OK");
    assert_eq!(opened.finished.codes(), []);
    press(cx, window, "secondary-w");
    answer(cx, "Discard");
    assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_file_that_cannot_be_read_says_why_and_leaves_the_one_shown(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let opened = opened(cx);
    let window = opened.window;
    let path = opened.dir.path().join("right").join("b.txt");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("locked");
    click(cx, window, file_id(B));
    let (title, detail) = cx.pending_prompt().expect("an alert");
    assert_eq!(title, "Cannot open the file");
    assert!(detail.contains("b.txt"), "{detail}");
    answer(cx, "OK");
    assert_eq!(opened.shown(cx), A);
    assert!(is_selected(cx, window, file_id(A)));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("unlocked");
    click(cx, window, file_id(B));
    assert_eq!(opened.result(cx), "new\n");
}

#[gpui_kit::test]
fn jjs_note_shows_its_first_paragraph_and_a_click_the_rest(cx: &mut TestAppContext) {
    let dir = trees(BEFORE, AFTER);
    let note = "Please make your edits in this pane.\n\nYou are splitting a commit\n\nAdjust the right side.\n";
    fs::write(dir.path().join("output").join("JJ-INSTRUCTIONS"), note).expect("written");
    let opened = open(cx, dir);
    assert_eq!(label(cx, opened.window, INSTRUCTIONS_ID), "You are splitting a commit");
    click(cx, opened.window, INSTRUCTIONS_ID);
    assert_eq!(
        label(cx, opened.window, INSTRUCTIONS_ID),
        "You are splitting a commit\n\nAdjust the right side."
    );
}

/// Each line keeps its ending, whatever the setting: a kept change is right's bytes.
#[gpui_kit::test]
fn the_line_ending_setting_changes_no_file(cx: &mut TestAppContext) {
    let dir = trees(&[("a.txt", b"a\r\nb\r\nc\r\nd\r\n")], &[("a.txt", b"A\r\nb\r\nc\r\nD\r\n")]);
    let settings = WindowSettings { line_ending: OutputEnding::Lf, ..WindowSettings::default() };
    let opened = open_with(cx, dir, settings);
    click(cx, opened.window, pick_id(PARENT, RowIx::new(0)));
    press(cx, opened.window, "secondary-q");
    assert_eq!(opened.written("a.txt").as_deref(), Some(&b"a\r\nb\r\nc\r\nD\r\n"[..]));
}

/// The recovery journal of every file's choices (spec §6.2).
mod journal {
    use std::path::Path;

    use merge_app::window::{JOURNAL_DEBOUNCE, JOURNAL_OFF_ID};

    use super::*;

    const JOURNALS: &str = "journals";

    fn settings(dir: &Path) -> WindowSettings {
        WindowSettings { journal_dir: Some(dir.join(JOURNALS)), ..WindowSettings::default() }
    }

    fn journalled(cx: &mut TestAppContext, dir: TempDir) -> Opened {
        let settings = settings(dir.path());
        open_with(cx, dir, settings)
    }

    /// The names of the journals beside the trees.
    fn journals(dir: &Path) -> Vec<String> {
        let Ok(entries) = fs::read_dir(dir.join(JOURNALS)) else {
            return Vec::new();
        };
        entries
            .map(|entry| entry.expect("listed").file_name().to_string_lossy().into_owned())
            .filter(|name| Path::new(name).extension().is_some_and(|ext| ext == "jsonl"))
            .collect()
    }

    fn pause(cx: &mut TestAppContext) {
        cx.executor().advance_clock(JOURNAL_DEBOUNCE);
        cx.run_until_parked();
    }

    /// Close the window as a crash does, with no word to the session, and open the same
    /// trees again.
    fn crash(cx: &mut TestAppContext, opened: Opened) -> Opened {
        pause(cx);
        let Opened { dir, window, view, .. } = opened;
        act(cx, window, |window, _| window.remove_window());
        drop(view);
        cx.run_until_parked();
        journalled(cx, dir)
    }

    /// Drop a change of `a.txt`, the binary file and, unseen, `gone.txt`; type in `b.txt`.
    fn work(cx: &mut TestAppContext, opened: &Opened) {
        let window = opened.window;
        click(cx, window, pick_id(PARENT, FIRST));
        click(cx, window, keep_id(GONE));
        click(cx, window, file_id(BIN));
        click(cx, window, page_version_id(LEFT));
        click(cx, window, file_id(B));
        press(cx, window, "enter");
        common::type_text(cx, window, "x");
    }

    const WORKED: [&str; 4] = ["kept in part", "kept in part", "dropped", "dropped"];

    #[gpui_kit::test]
    fn a_crash_loses_no_choice_of_any_file(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        work(cx, &opened);
        assert_eq!(opened.marks(cx), WORKED);
        let opened = crash(cx, opened);
        assert_eq!(opened.marks(cx), ["kept"; 4], "nothing is restored before the answer");
        answer(cx, "Restore");
        assert_eq!(opened.marks(cx), WORKED);
        assert_eq!((opened.shown(cx), opened.result(cx).as_str()), (A, "a\nb\nc\nD\ne\n"));
        press(cx, opened.window, "secondary-z");
        assert_eq!(opened.marks(cx)[A], "kept", "a restored choice is an undo step");
        press(cx, opened.window, "secondary-shift-z");
        press(cx, opened.window, "secondary-q");
        assert_eq!(opened.written("a.txt").as_deref(), Some(&b"a\nb\nc\nD\ne\n"[..]));
        assert_eq!(opened.written("b.txt").as_deref(), Some(&b"xnew\n"[..]));
        assert_eq!(opened.written("c.bin").as_deref(), Some(&b"1\0"[..]));
        assert_eq!(opened.written("gone.txt").as_deref(), Some(&b"g\n"[..]));
        assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(journals(opened.dir.path()), [""; 0]);
    }

    #[gpui_kit::test]
    fn a_mark_on_a_changed_file_not_shown_is_restored(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        click(cx, opened.window, pick_id(PARENT, FIRST));
        click(cx, opened.window, file_id(B));
        click(cx, opened.window, keep_id(A));
        click(cx, opened.window, keep_id(A));
        assert_eq!(opened.marks(cx), ["dropped", "kept", "kept", "kept"]);
        let opened = crash(cx, opened);
        answer(cx, "Restore");
        assert_eq!(opened.marks(cx), ["dropped", "kept", "kept", "kept"]);
        assert_eq!(opened.result(cx), "a\nb\nc\nd\ne\n");
    }

    #[gpui_kit::test]
    fn files_taken_whole_are_restored_to_the_page_shown_too(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        click(cx, opened.window, KEEP_ALL_ID);
        let opened = crash(cx, opened);
        answer(cx, "Restore");
        assert_eq!(opened.marks(cx), ["dropped"; 4]);
        assert_eq!(opened.result(cx), "a\nb\nc\nd\ne\n");
        press(cx, opened.window, "secondary-z");
        assert_eq!(opened.marks(cx), ["kept", "dropped", "dropped", "dropped"]);
    }

    #[gpui_kit::test]
    fn a_restored_session_is_journalled_on(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        work(cx, &opened);
        let opened = crash(cx, opened);
        answer(cx, "Restore");
        click(cx, opened.window, keep_id(GONE));
        let opened = crash(cx, opened);
        answer(cx, "Restore");
        assert_eq!(opened.marks(cx), ["kept in part", "kept in part", "dropped", "kept"]);
    }

    #[gpui_kit::test]
    fn start_over_keeps_every_change_and_deletes_the_journal(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        work(cx, &opened);
        let opened = crash(cx, opened);
        answer(cx, "Start Over");
        assert_eq!(opened.marks(cx), ["kept"; 4]);
        assert_eq!(journals(opened.dir.path()), [""; 0]);
    }

    #[gpui_kit::test]
    fn all_files_share_one_journal_which_cancel_deletes(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        work(cx, &opened);
        assert_eq!(journals(opened.dir.path()), [""; 0], "the journal waits for a pause");
        pause(cx);
        assert_eq!(journals(opened.dir.path()).len(), 1);
        press(cx, opened.window, "secondary-w");
        answer(cx, "Discard");
        assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
        assert_eq!(journals(opened.dir.path()), [""; 0]);
    }

    #[gpui_kit::test]
    fn a_journal_of_other_trees_is_not_offered(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        work(cx, &opened);
        pause(cx);
        act(cx, opened.window, |window, _| window.remove_window());
        let Opened { dir, view, .. } = opened;
        drop(view);
        cx.run_until_parked();
        // As long as before, so only its bytes tell the file apart.
        fs::write(dir.path().join("right").join("c.bin"), b"3\0\0").expect("written");
        journalled(cx, dir);
        assert!(!cx.has_pending_prompt());
    }

    /// A save that fails keeps the journal, written first, and the session goes on with it.
    #[gpui_kit::test]
    fn a_failed_save_keeps_the_journal(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        fs::create_dir(opened.output("gone.txt")).expect("made");
        fs::write(opened.output("gone.txt").join("in"), "x").expect("written");
        click(cx, opened.window, keep_id(GONE));
        press(cx, opened.window, "secondary-q");
        answer(cx, "OK");
        assert_eq!(journals(opened.dir.path()).len(), 1);
        click(cx, opened.window, keep_id(B));
        let opened = crash(cx, opened);
        answer(cx, "Restore");
        assert_eq!(opened.marks(cx), ["kept", "dropped", "kept", "dropped"]);
    }

    /// Trees open on the journal of a crashed session that dropped `b.txt`. The offer of its
    /// restore is open, and this session dropped `gone.txt`, which its save cannot write.
    fn offered(cx: &mut TestAppContext) -> Opened {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        fs::create_dir(opened.output("gone.txt")).expect("made");
        fs::write(opened.output("gone.txt").join("in"), "x").expect("written");
        click(cx, opened.window, keep_id(B));
        let opened = crash(cx, opened);
        assert!(cx.has_pending_prompt(), "a restore is offered");
        click(cx, opened.window, keep_id(GONE));
        opened
    }

    /// Each iteration orders the save and the search for a journal in its own way.
    #[gpui_kit::test(iterations = 20)]
    fn a_save_before_the_offer_keeps_the_crashed_journal_for_a_restore(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        fs::create_dir(opened.output("gone.txt")).expect("made");
        fs::write(opened.output("gone.txt").join("in"), "x").expect("written");
        click(cx, opened.window, keep_id(B));
        pause(cx);
        let Opened { dir, window, view, .. } = opened;
        act(cx, window, |window, _| window.remove_window());
        drop(view);
        cx.run_until_parked();
        let settings = settings(dir.path());
        let opened = open_unparked(cx, dir, settings);
        common::click(cx, opened.window, keep_id(GONE));
        assert!(!cx.has_pending_prompt(), "the save starts before the offer");
        press(cx, opened.window, "secondary-q");
        let mut offers = 0;
        while let Some((message, _)) = cx.pending_prompt() {
            let is_offer = message == "Restore the previous session?";
            offers += usize::from(is_offer);
            answer(cx, if is_offer { "Restore" } else { "OK" });
        }
        assert_eq!(offers, 1);
        assert_eq!(opened.marks(cx), CRASHED);
    }

    const CRASHED: [&str; 4] = ["kept", "dropped", "kept", "kept"];
    const OWN: [&str; 4] = ["kept", "kept", "kept", "dropped"];

    #[gpui_kit::test]
    fn a_save_while_the_offer_is_open_keeps_the_crashed_journal(cx: &mut TestAppContext) {
        let opened = offered(cx);
        let journal = || {
            let names = journals(opened.dir.path());
            fs::read(opened.dir.path().join(JOURNALS).join(&names[0])).expect("a journal")
        };
        let crashed = journal();
        press(cx, opened.window, "secondary-q");
        cx.run_until_parked();
        assert_eq!(journal(), crashed);
    }

    #[gpui_kit::test]
    fn start_over_during_a_save_that_fails_journals_this_session(cx: &mut TestAppContext) {
        let opened = offered(cx);
        cx.simulate_prompt_answer("Start Over");
        press(cx, opened.window, "secondary-q");
        cx.run_until_parked();
        answer(cx, "OK");
        let opened = crash(cx, opened);
        answer(cx, "Restore");
        assert_eq!(opened.marks(cx), OWN);
    }

    /// Each iteration orders the save and the replay in its own way.
    #[gpui_kit::test(iterations = 10)]
    fn a_restore_during_a_save_that_fails_comes_after_it(cx: &mut TestAppContext) {
        let opened = offered(cx);
        cx.simulate_prompt_answer("Restore");
        press(cx, opened.window, "secondary-q");
        cx.run_until_parked();
        answer(cx, "OK");
        assert_eq!(opened.marks(cx), CRASHED);
    }

    #[gpui_kit::test]
    fn a_second_window_on_the_same_trees_says_it_keeps_no_journal(cx: &mut TestAppContext) {
        let opened = journalled(cx, trees(BEFORE, AFTER));
        click(cx, opened.window, keep_id(GONE));
        pause(cx);
        let [left, right, output] =
            ["left", "right", "output"].map(|side| opened.dir.path().join(side));
        let tree = Tree::read(Edit { left, right, output, title: None }, ByteLimit::default())
            .expect("reads");
        let settings = settings(opened.dir.path());
        let start =
            TreeStart { tree, repo: None, settings, errors: Vec::new(), proposed: BTreeMap::new() };
        let (second, _) =
            common::open_rendered(cx, |cx| tree_window::start(start, common::unrecorded(), cx));
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt(), "the first window's journal is not offered");
        assert_eq!(
            label(cx, second, JOURNAL_OFF_ID),
            "no journal: this merge is open in another window"
        );
        click(cx, second, file_id(B));
        assert!(!label(cx, second, JOURNAL_OFF_ID).is_empty(), "each page says so");
    }
}

#[gpui_kit::test]
fn the_toolbars_save_and_exit_writes_every_file_from_the_list(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, keep_id(B));
    click(cx, window, SAVE_AND_EXIT_ID);
    assert_eq!(opened.written("a.txt").as_deref(), Some(&b"a\nB\nc\nD\ne\n"[..]));
    assert_eq!(opened.written("b.txt"), None);
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn the_toolbars_save_writes_from_the_panes_and_the_choosing_goes_on(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let window = opened.window;
    click(cx, window, keep_id(B));
    press(cx, window, "enter");
    click(cx, window, SAVE_ID);
    assert_eq!(opened.written("b.txt"), None);
    assert_eq!(label(cx, window, SAVE_NOTE_ID), "Saved");
    assert_eq!(opened.finished.codes(), []);
}
