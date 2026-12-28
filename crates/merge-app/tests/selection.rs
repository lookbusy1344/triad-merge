//! Headless tests of the merge window choosing which changes of a file to keep, as
//! `triad-merge edit` opens it (`PLAN-diff-editor.md` §H3).

use crate::common;

use common::{act, open_saving, press, press_and_wait, role, texts};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::toolbar::{SAVE_AND_EXIT_ID, SAVE_ID, Tool};
use merge_app::window::{SAVE_NOTE_ID, line_pick_id, move_pill_id, pick_id};
use merge_app::{
    ClearChoice, ExitCode, MergeWindow, TakeBase, TakeLeftThenRight, TakeWholeLeft, TakeWholeRight,
    WindowSettings,
};
use merge_core::document::{FileChange, Labels, MergeDocument};
use merge_core::merge3::{Inputs, LEFT, Source};
use merge_view::rows::{PaneSet, RowIx};
use tempfile::TempDir;

const BEFORE: &str = "a\nb\nc\nd\ne\n";
const AFTER: &str = "a\nB\nc\nD\ne\n";
/// The panes' order: Parent, then Change.
const PARENT: usize = 0;
const CHANGE: usize = 1;
/// The row of the first change, `b` to `B`.
const FIRST: RowIx = RowIx::new(1);

fn selection(before: &str, after: &str) -> MergeDocument {
    selection_of(before, after, FileChange::None)
}

fn selection_of(before: &str, after: &str, file: FileChange) -> MergeDocument {
    let before = common::text(before);
    let inputs = Inputs::three_way(before.clone(), before, common::text(after));
    MergeDocument::new(inputs, merge_session::edit::options(file), Labels::none())
        .expect("no labels")
}

struct Opened {
    dir: TempDir,
    window: AnyWindowHandle,
    view: Entity<MergeWindow>,
    finished: common::Finished,
}

fn opened(cx: &mut TestAppContext) -> Opened {
    let dir = tempfile::tempdir().expect("tempdir");
    let output = dir.path().join("out");
    std::fs::write(&output, AFTER).expect("written");
    let (window, view, finished) = open_saving(cx, selection(BEFORE, AFTER), &output);
    Opened { dir, window, view, finished }
}

impl Opened {
    fn written(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("out")).expect("OUTPUT")
    }

    /// The result's text, which the editor and the core agree on.
    fn result(&self, cx: &mut TestAppContext) -> String {
        let (editor, core) = texts(cx, &self.view);
        assert_eq!(editor, core);
        core
    }

    fn click(&self, cx: &mut TestAppContext, pane: usize) {
        common::click_rendered(cx, self.window, pick_id(pane, FIRST));
    }

    fn status(&self, cx: &mut TestAppContext) -> String {
        cx.read(|cx| self.view.read(cx).status_text().to_string())
    }
}

#[gpui_kit::test]
fn the_panes_are_titled_parent_and_change(cx: &mut TestAppContext) {
    let opened = opened(cx);
    let panes: Vec<String> =
        cx.read(|cx| opened.view.read(cx).pane_titles().map(ToString::to_string).collect());
    assert_eq!(panes, ["Parent", "Change"]);
}

/// jj opens a window per file, so each says which file it holds: its path, else OUTPUT's name.
#[gpui_kit::test]
fn the_result_heading_names_the_file(cx: &mut TestAppContext) {
    let untitled = opened(cx);
    let title = |cx: &mut TestAppContext, view: &Entity<MergeWindow>| {
        cx.read(|cx| view.read(cx).result_title().to_string())
    };
    assert_eq!(title(cx, &untitled.view), "out");
    let settings =
        WindowSettings { title: Some("src/a.rs".to_owned()), ..WindowSettings::default() };
    let (_, view, _) = common::open_with(cx, selection(BEFORE, AFTER), &settings);
    assert_eq!(title(cx, &view), ["src", "a.rs"].join(std::path::MAIN_SEPARATOR_STR));
}

#[gpui_kit::test]
fn the_parent_drops_a_change_and_the_change_keeps_it(cx: &mut TestAppContext) {
    let opened = opened(cx);
    assert_eq!(opened.result(cx), AFTER);
    assert!(opened.status(cx).contains("2 of 2 changes kept"), "{}", opened.status(cx));
    opened.click(cx, PARENT);
    assert_eq!(opened.result(cx), "a\nb\nc\nD\ne\n");
    assert!(opened.status(cx).contains("1 of 2 changes kept"), "{}", opened.status(cx));
    opened.click(cx, CHANGE);
    assert_eq!(opened.result(cx), AFTER);
}

/// A second press on the pane a region already takes must not leave the region empty.
#[gpui_kit::test]
fn a_second_press_leaves_the_choice_as_it_is(cx: &mut TestAppContext) {
    let opened = opened(cx);
    opened.click(cx, CHANGE);
    assert_eq!(opened.result(cx), AFTER);
    opened.click(cx, PARENT);
    opened.click(cx, PARENT);
    assert_eq!(opened.result(cx), "a\nb\nc\nD\ne\n");
}

/// The button shows pressed while the change is kept, and Undo takes a press back.
#[gpui_kit::test]
fn the_executable_bit_is_kept_and_dropped_from_the_toolbar(cx: &mut TestAppContext) {
    let doc = selection_of(BEFORE, AFTER, FileChange::Executable);
    let (window, view) = common::open(cx, doc);
    let state = |cx: &mut TestAppContext| {
        let pressed =
            act(cx, window, |window, _| window.find(Tool::Executable.id()).checked() == Some(true));
        (pressed, cx.read(|cx| view.read(cx).status_text().to_string()))
    };
    let kept = (true, "no repo · 3 of 3 changes kept · UTF-8 · LF · executable".to_owned());
    let dropped = (false, "no repo · 2 of 3 changes kept · UTF-8 · LF · not executable".to_owned());
    assert_eq!(state(cx), kept);
    common::click_rendered(cx, window, Tool::Executable.id());
    assert_eq!(state(cx), dropped);
    assert_eq!(texts(cx, &view).0, AFTER, "the lines stay");
    press(cx, window, "secondary-z");
    assert_eq!(state(cx), kept);
    assert_eq!(
        common::label(cx, window, Tool::Executable.id()),
        "Keep or drop the change to the executable bit"
    );
}

#[gpui_kit::test]
fn a_file_whose_bit_stays_has_no_button_for_it(cx: &mut TestAppContext) {
    let opened = opened(cx);
    act(cx, opened.window, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(Tool::Right.id()).is_some());
        assert!(window.try_find(Tool::Executable.id()).is_none());
    });
}

#[gpui_kit::test]
fn the_toggle_keys_choose_one_side(cx: &mut TestAppContext) {
    let opened = opened(cx);
    press(cx, opened.window, "secondary-1");
    assert_eq!(opened.result(cx), "a\nb\nc\nD\ne\n");
    press(cx, opened.window, "secondary-3");
    assert_eq!(opened.result(cx), AFTER);
}

#[gpui_kit::test]
fn whole_file_picks_drop_and_keep_everything(cx: &mut TestAppContext) {
    let opened = opened(cx);
    act(cx, opened.window, |window, cx| window.dispatch_action(Box::new(TakeWholeLeft), cx));
    cx.run_until_parked();
    assert_eq!(opened.result(cx), BEFORE);
    assert!(opened.status(cx).contains("0 of 2 changes kept"), "{}", opened.status(cx));
    act(cx, opened.window, |window, cx| window.dispatch_action(Box::new(TakeWholeRight), cx));
    cx.run_until_parked();
    assert_eq!(opened.result(cx), AFTER);
}

/// Picks that mean nothing here: none of a change, its base, or both versions of it.
#[gpui_kit::test]
fn the_picks_of_a_merge_alone_do_nothing(cx: &mut TestAppContext) {
    let opened = opened(cx);
    act(cx, opened.window, |window, cx| {
        window.dispatch_action(Box::new(ClearChoice), cx);
        window.dispatch_action(Box::new(TakeBase), cx);
        window.dispatch_action(Box::new(TakeLeftThenRight), cx);
    });
    cx.run_until_parked();
    assert_eq!(opened.result(cx), AFTER);
}

#[gpui_kit::test]
fn the_base_pane_stays_hidden_and_has_no_button(cx: &mut TestAppContext) {
    let settings = WindowSettings { base_pane: true, ..WindowSettings::default() };
    let (window, view, _) = common::open_with(cx, selection(BEFORE, AFTER), &settings);
    let panes = |cx: &mut TestAppContext| cx.read(|cx| view.read(cx).panes());
    assert_eq!(panes(cx), PaneSet::LeftRight);
    press(cx, window, "secondary-b");
    assert_eq!(panes(cx), PaneSet::LeftRight);
    let shown = act(cx, window, |window, cx| {
        window.render_frame(cx);
        window.try_find(Tool::BasePane.id()).is_some()
    });
    assert!(!shown, "the toolbar offers the base pane");
    let (merge, _) = common::open(cx, common::doc("a\n", "b\n", "c\n"));
    assert_eq!(
        role(cx, merge, Tool::BasePane.id()),
        Some(gpui_kit::Role::Button),
        "as a merge does"
    );
}

#[gpui_kit::test]
fn save_and_exit_writes_the_selection_and_asks_nothing(cx: &mut TestAppContext) {
    let opened = opened(cx);
    opened.click(cx, PARENT);
    press_and_wait(cx, opened.window, "secondary-q");
    assert!(!cx.has_pending_prompt());
    assert_eq!(opened.written(), "a\nb\nc\nD\ne\n");
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn cancel_exits_with_2_and_leaves_output_alone(cx: &mut TestAppContext) {
    let opened = opened(cx);
    press_and_wait(cx, opened.window, "secondary-w");
    assert!(!cx.has_pending_prompt(), "nothing changed, so nothing is asked");
    assert_eq!(opened.written(), AFTER);
    assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
}

#[gpui_kit::test]
fn a_save_says_saved_without_a_word_of_conflicts(cx: &mut TestAppContext) {
    let opened = opened(cx);
    press_and_wait(cx, opened.window, "secondary-s");
    assert_eq!(common::label(cx, opened.window, SAVE_NOTE_ID), "Saved");
}

/// A moved block's pill names the Parent pane's line and goes there without the base pane.
#[gpui_kit::test]
fn a_moved_block_points_at_the_parent(cx: &mut TestAppContext) {
    let before = "m1\nm2\na\nb\nc\n";
    let after = "a\nb\nc\nm1\nm2\n";
    let (window, view, _) =
        common::open_with(cx, selection(before, after), &WindowSettings::default());
    act(cx, window, |window, cx| window.press("shift-secondary-m", cx));
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| view.read(cx).panes()), PaneSet::LeftRight);
    let id = move_pill_id(CHANGE, RowIx::new(5), Source::Side(LEFT));
    assert_eq!(common::label(cx, window, id), "Moved block: go to its other end, left line 1");
}

/// The window drops the bit, and the file it writes must too.
#[cfg(unix)]
#[gpui_kit::test]
fn a_dropped_executable_bit_stays_dropped_in_the_saved_file(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    const PLAIN: u32 = 0o644;
    const EXECUTABLE: u32 = 0o755;
    let dir = tempfile::tempdir().expect("tempdir");
    let side = |name: &str, text: &str, mode: u32| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).expect("written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        path
    };
    let edit = merge_session::invocation::Edit {
        left: side("left", BEFORE, PLAIN),
        right: side("right", AFTER, EXECUTABLE),
        output: side("output", AFTER, EXECUTABLE),
        title: None,
    };
    let limit = merge_content::ByteLimit::DEFAULT;
    let (doc, target) = merge_session::edit::load(&edit, dir.path(), limit)
        .expect("the sides load")
        .expect("there is a change");
    let settings = WindowSettings {
        destination: Some(merge_session::resolve::Destination::Selection(target)),
        ..WindowSettings::default()
    };
    let (window, _, finished) = common::open_with(cx, doc, &settings);
    common::click_rendered(cx, window, Tool::Executable.id());
    press_and_wait(cx, window, "secondary-q");
    assert_eq!(finished.codes(), [ExitCode::Resolved]);
    assert_eq!(std::fs::read_to_string(&edit.output).expect("OUTPUT"), AFTER);
    let mode = std::fs::metadata(&edit.output).expect("OUTPUT").permissions().mode();
    assert_eq!(mode & 0o777, PLAIN);
}

/// A change of two lines into three: rows 1 to 3, the third a filler in Parent.
fn opened_lines(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<MergeWindow>) {
    common::open(cx, selection("a\nb1\nb2\nc\n", "a\nB1\nB2\nB3\nc\n"))
}

fn press_line(cx: &mut TestAppContext, window: AnyWindowHandle, pane: usize, row: usize) {
    common::click_rendered(cx, window, line_pick_id(pane, RowIx::new(row)));
}

fn shift_press_line(cx: &mut TestAppContext, window: AnyWindowHandle, pane: usize, row: usize) {
    act(cx, window, |window, cx| {
        let id = line_pick_id(pane, RowIx::new(row));
        window.click_with_modifiers(id, gpui_kit::Modifiers::shift(), cx);
    });
}

/// Each pane's line numbers that are on, by row.
fn lines_on(cx: &mut TestAppContext, window: AnyWindowHandle) -> [Vec<usize>; 2] {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        [PARENT, CHANGE].map(|pane| {
            (1..=3)
                .filter(|&row| {
                    let line = window.try_find(line_pick_id(pane, RowIx::new(row)));
                    line.is_some_and(|line| line.checked() == Some(true))
                })
                .collect()
        })
    })
}

/// Each pane's mark on the change: whether it is on, and its name.
fn marks(cx: &mut TestAppContext, window: AnyWindowHandle) -> [(Option<bool>, String); 2] {
    [PARENT, CHANGE].map(|pane| {
        let on = act(cx, window, |window, _| window.find(pick_id(pane, FIRST)).checked());
        (on, common::label(cx, window, pick_id(pane, FIRST)))
    })
}

#[gpui_kit::test]
fn line_numbers_choose_the_lines_of_a_change(cx: &mut TestAppContext) {
    let (window, view) = opened_lines(cx);
    assert_eq!(lines_on(cx, window), [vec![], vec![1, 2, 3]], "every line starts kept");
    press_line(cx, window, CHANGE, 2);
    assert_eq!(texts(cx, &view).0, "a\nB1\nB3\nc\n");
    press_line(cx, window, PARENT, 2);
    assert_eq!(texts(cx, &view).0, "a\nb2\nB1\nB3\nc\n");
    assert_eq!(lines_on(cx, window), [vec![2], vec![1, 3]]);
    press(cx, window, "secondary-z");
    press(cx, window, "secondary-z");
    let (editor, core) = texts(cx, &view);
    assert_eq!((editor.as_str(), core.as_str()), ("a\nB1\nB2\nB3\nc\n", "a\nB1\nB2\nB3\nc\n"));
}

#[gpui_kit::test]
fn a_press_without_shift_leaves_the_lines_between_alone(cx: &mut TestAppContext) {
    let (window, view) = opened_lines(cx);
    press_line(cx, window, CHANGE, 1);
    press_line(cx, window, CHANGE, 3);
    assert_eq!(texts(cx, &view).0, "a\nB2\nc\n");
}

/// Every line starts on, so a press turns one off, and a shift-press must turn off the rest
/// of the run, not turn the first back on.
#[gpui_kit::test]
fn a_shift_press_gives_the_run_the_state_of_the_line_pressed_before(cx: &mut TestAppContext) {
    let (window, view) = opened_lines(cx);
    press_line(cx, window, CHANGE, 1);
    shift_press_line(cx, window, CHANGE, 3);
    assert_eq!(texts(cx, &view).0, "a\nc\n");
    press_line(cx, window, CHANGE, 3);
    shift_press_line(cx, window, CHANGE, 2);
    assert_eq!(texts(cx, &view).0, "a\nB2\nB3\nc\n");
}

#[gpui_kit::test]
fn a_change_kept_in_part_is_on_in_neither_pane_and_says_so(cx: &mut TestAppContext) {
    let (window, _) = opened_lines(cx);
    let mark = |on: bool, label: &str| (Some(on), label.to_owned());
    let kept = [mark(false, "Parent in region 2 of 3"), mark(true, "Change in region 2 of 3")];
    assert_eq!(marks(cx, window), kept);
    press_line(cx, window, CHANGE, 2);
    let part = [
        mark(false, "Parent in region 2 of 3, in part"),
        mark(false, "Change in region 2 of 3, in part"),
    ];
    assert_eq!(marks(cx, window), part);
    press_line(cx, window, CHANGE, 2);
    assert_eq!(marks(cx, window), kept);
}

#[gpui_kit::test]
fn the_toggle_keys_choose_a_whole_side_after_lines(cx: &mut TestAppContext) {
    let (window, view) = opened_lines(cx);
    press_line(cx, window, CHANGE, 2);
    press(cx, window, "secondary-1");
    assert_eq!(texts(cx, &view).0, "a\nb1\nb2\nc\n");
    press_line(cx, window, PARENT, 1);
    press(cx, window, "secondary-3");
    assert_eq!(texts(cx, &view).0, "a\nB1\nB2\nB3\nc\n");
}

/// Spec §6.3: a selection's toolbar shows its labels from 710 px, 738 px with the executable
/// button, as it has no conflict controls and no badge.
const SELECTION_LABELS: gpui_kit::Pixels = gpui_kit::px(710.);
const EXECUTABLE_LABELS: gpui_kit::Pixels = gpui_kit::px(738.);
const ONE: gpui_kit::Pixels = gpui_kit::px(1.);

#[gpui_kit::test]
fn a_selection_shows_its_labels_from_its_own_width(cx: &mut TestAppContext) {
    let (window, _) = common::open(cx, selection(BEFORE, AFTER));
    let at = |cx: &mut TestAppContext, width| {
        crate::tools::toolbar_at(cx, window, width, Tool::Left, [SAVE_ID, SAVE_AND_EXIT_ID])
    };
    assert_eq!(at(cx, SELECTION_LABELS), (true, true));
    assert!(!at(cx, SELECTION_LABELS - ONE).0);
}

#[gpui_kit::test]
fn a_selection_with_the_executable_button_shows_its_labels_from_its_own_width(
    cx: &mut TestAppContext,
) {
    let (window, _) = common::open(cx, selection_of(BEFORE, AFTER, FileChange::Executable));
    let at = |cx: &mut TestAppContext, width| {
        crate::tools::toolbar_at(cx, window, width, Tool::Left, [SAVE_ID, SAVE_AND_EXIT_ID])
    };
    assert_eq!(at(cx, EXECUTABLE_LABELS), (true, true));
    assert!(!at(cx, EXECUTABLE_LABELS - ONE).0);
}
