//! Headless tests of the merge window (DESIGN.md §A6.2).

use crate::common;
use merge_core::index::RegionIx;

use common::{act, caret, doc, open, open_with, set_caret, shown, texts};
use gpui_kit::Action as _;
use gpui_kit::base::input::AddCursorBelow;
use gpui_kit::component::input::RangeDecoration;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Entity, Pixels, Size, TestAppContext, px, size};
use merge_app::window::{
    RESULT_ID, cell_frame_id, cell_id, cell_text_id, edge_bar_id, input_mark_id, line_pick_id,
    pick_glyph_id,
};
use merge_app::{MergeWindow, WindowSettings};
use merge_config::settings::DEFAULT_FONT_SIZE;
use merge_core::document::Labels;
use merge_view::rows::RowIx;
use merge_view::status::FileNames;
use std::ops::Range;
use std::path::Path;
use std::time::Duration;
use vcs::RepoKind;

fn titles(cx: &mut TestAppContext, view: &gpui_kit::Entity<merge_app::MergeWindow>) -> Vec<String> {
    cx.read(|cx| view.read(cx).pane_titles().map(ToString::to_string).collect())
}

/// git's temporary names, as `git mergetool` passes them.
fn git_names() -> WindowSettings {
    WindowSettings {
        file_names: FileNames::three_way(
            Path::new("./foo_BASE_1234.c"),
            Path::new("./foo_LOCAL_1234.c"),
            Path::new("./foo_REMOTE_1234.c"),
        ),
        ..WindowSettings::default()
    }
}

/// The size `window` opened at.
fn window_size(cx: &mut TestAppContext, window: gpui_kit::AnyWindowHandle) -> Size<Pixels> {
    let mut opened = None;
    act(cx, window, |window, _| opened = Some(window.bounds().size));
    opened.expect("the window reports its bounds")
}

#[gpui_kit::test]
fn the_window_opens_at_1400_by_900_by_default(cx: &mut TestAppContext) {
    let (window, _) = open(cx, doc("a\n", "b\n", "c\n"));
    assert_eq!(window_size(cx, window), size(px(1400.), px(900.)));
}

#[gpui_kit::test]
fn the_window_opens_at_the_settings_size(cx: &mut TestAppContext) {
    let settings =
        WindowSettings { window_size: size(px(1024.), px(768.)), ..WindowSettings::default() };
    let (window, _, _) = open_with(cx, doc("a\n", "b\n", "c\n"), &settings);
    assert_eq!(window_size(cx, window), size(px(1024.), px(768.)));
}

#[gpui_kit::test]
fn a_window_wider_than_its_display_opens_as_wide_as_the_display(cx: &mut TestAppContext) {
    // GPUI's test display is 1920 × 1080.
    let settings =
        WindowSettings { window_size: size(px(3000.), px(800.)), ..WindowSettings::default() };
    let (window, _, _) = open_with(cx, doc("a\n", "b\n", "c\n"), &settings);
    assert_eq!(window_size(cx, window), size(px(1920.), px(800.)));
}

#[gpui_kit::test]
fn panes_without_labels_show_their_file_names(cx: &mut TestAppContext) {
    let (window, view, _) = open_with(cx, doc("a\n", "b\n", "c\n"), &git_names());
    assert_eq!(titles(cx, &view), ["foo_LOCAL_1234.c", "foo_REMOTE_1234.c"]);
    // The base pane, shown later, takes its name too.
    act(cx, window, |window, cx| window.press("secondary-b", cx));
    assert_eq!(titles(cx, &view), ["foo_LOCAL_1234.c", "foo_BASE_1234.c", "foo_REMOTE_1234.c"]);
}

#[gpui_kit::test]
fn labels_title_their_panes_and_markers_ignore_file_names(cx: &mut TestAppContext) {
    let labelled = merge_core::document::MergeDocument::new(
        merge_core::merge3::Inputs::three_way(
            common::text("a\n"),
            common::text("b\n"),
            common::text("c\n"),
        ),
        merge_core::document::MergeOptions::default(),
        Labels::three_way("ours", "", ""),
    )
    .expect("three labels");
    let (_, view, _) = open_with(cx, labelled, &git_names());
    assert_eq!(titles(cx, &view), ["ours", "foo_REMOTE_1234.c"]);
    let (_, core) = texts(cx, &view);
    assert_eq!(core, "b\nc\n");
    let saved = cx.read(|cx| view.read(cx).document().output().into_text());
    assert_eq!(saved, "<<<<<<< ours\nb\n|||||||\na\n=======\nc\n>>>>>>>\n");
}

#[gpui_kit::test]
fn the_result_pane_shows_the_output_file_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let settings = WindowSettings {
        destination: Some(merge_session::resolve::Destination::file_at(dir.path().join("foo.c"))),
        ..git_names()
    };
    let (_, view, _) = open_with(cx, doc("a\n", "b\n", "c\n"), &settings);
    let title = cx.read(|cx| view.read(cx).result_title().to_string());
    assert_eq!(title, "foo.c");
}

#[gpui_kit::test]
fn the_result_pane_without_an_output_is_titled_result(cx: &mut TestAppContext) {
    let (_, view) = open(cx, doc("a\n", "b\n", "c\n"));
    let title = cx.read(|cx| view.read(cx).result_title().to_string());
    assert_eq!(title, "Result");
}

#[gpui_kit::test]
fn the_result_starts_as_the_automatic_merge(cx: &mut TestAppContext) {
    let (window, view) = open(cx, doc("a\nb\nc\n", "a\nB\nc\n", "a\nb\nc\n"));
    act(cx, window, TestWindowExt::render_frame);
    let (editor, core) = texts(cx, &view);
    assert_eq!(editor, "a\nB\nc\n");
    assert_eq!(core, "a\nB\nc\n", "the first parse records no edit");
    let status = cx.read(|cx| view.read(cx).status_text().clone());
    assert_eq!(
        status.as_ref(),
        "no repo · git merge · 1 difference · 0 conflicts · 0 unresolved · UTF-8 · LF · whitespace significant"
    );
}

#[gpui_kit::test]
fn the_status_names_the_repository_before_and_after_an_edit(cx: &mut TestAppContext) {
    let settings = WindowSettings { repo: Some(RepoKind::Jj), ..WindowSettings::default() };
    let (window, view, _) = open_with(cx, doc("a\nb\n", "a\nB\n", "a\nb\n"), &settings);
    let status = |cx: &mut TestAppContext| cx.read(|cx| view.read(cx).status_text().to_string());
    assert_eq!(
        status(cx),
        "jj repo · git merge · 1 difference · 0 conflicts · 0 unresolved · UTF-8 · LF · \
         whitespace significant"
    );
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 0);
    act(cx, window, |window, cx| window.input("x", cx));
    assert_eq!(texts(cx, &view).1, "xa\nB\n", "the edit reached the core");
    assert!(status(cx).starts_with("jj repo · git merge · "), "{}", status(cx));
}

#[gpui_kit::test]
fn typing_in_a_crlf_file_inserts_crlf(cx: &mut TestAppContext) {
    let crlf = "one\r\ntwo\r\n";
    let (window, view) = open(cx, doc(crlf, crlf, crlf));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    // After "one".
    set_caret(cx, &view, 3);
    // Each keystroke is its own event, as in the running app.
    act(cx, window, |window, cx| window.press("enter", cx));
    act(cx, window, |window, cx| window.input("x", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, "one\r\nx\r\ntwo\r\n");
    assert_eq!(editor, core);
    assert_eq!(caret(cx, &view), "one\r\nx".len());
}

#[gpui_kit::test]
fn a_three_cursor_edit_undoes_in_one_step(cx: &mut TestAppContext) {
    let lines = "a\nb\nc\nd\n";
    let (window, view) = open(cx, doc(lines, lines, lines));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 0);
    // The editor's own key for this is ⌘⌥↓ on macOS, which triad takes for navigation.
    for _ in 0..2 {
        act(cx, window, |window, cx| {
            window.dispatch_action(AddCursorBelow.boxed_clone(), cx);
        });
    }
    act(cx, window, |window, cx| window.input("x", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, "xa\nxb\nxc\nd\n");
    assert_eq!(editor, core);
    act(cx, window, |window, cx| window.press("secondary-z", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, lines, "one undo removes all three");
    assert_eq!(editor, lines);
    act(cx, window, |window, cx| {
        window.press("secondary-shift-z", cx);
    });
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, "xa\nxb\nxc\nd\n");
    assert_eq!(editor, core);
}

#[gpui_kit::test]
fn a_patch_after_a_multibyte_character_lands_at_its_utf16_offset(cx: &mut TestAppContext) {
    // "é" is two bytes and one UTF-16 unit; "𝄞" is four bytes and two units.
    let start = "é𝄞\nz\n";
    let (window, view) = open(cx, doc(start, start, start));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    let after = "é𝄞".len();
    set_caret(cx, &view, after);
    act(cx, window, |window, cx| window.input("x", cx));
    assert_eq!(texts(cx, &view).1, "é𝄞x\nz\n");
    // Undo's patch removes bytes 6..7, which are UTF-16 units 3..4.
    act(cx, window, |window, cx| window.press("secondary-z", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, start);
    assert_eq!(editor, start);
    assert_eq!(caret(cx, &view), after);
    act(cx, window, |window, cx| {
        window.press("secondary-shift-z", cx);
    });
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, "é𝄞x\nz\n");
    assert_eq!(editor, core);
    assert_eq!(caret(cx, &view), after + 1);
}

#[gpui_kit::test]
fn the_editors_own_undo_does_not_run(cx: &mut TestAppContext) {
    let lines = "a\n";
    let (window, view) = open(cx, doc(lines, lines, lines));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 1);
    act(cx, window, |window, cx| window.input("x", cx));
    act(cx, window, |window, cx| window.input("y", cx));
    // The core joins typing into one step; the editor would undo one character.
    act(cx, window, |window, cx| window.press("secondary-z", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, lines);
    assert_eq!(editor, lines);
    // Nothing is left to undo, so a second press changes nothing.
    act(cx, window, |window, cx| window.press("secondary-z", cx));
    assert_eq!(texts(cx, &view), (lines.to_owned(), lines.to_owned()));
}

#[gpui_kit::test]
fn a_multi_line_paste_into_a_crlf_file_gets_crlf_and_leaves_the_caret_after_it(
    cx: &mut TestAppContext,
) {
    let crlf = "one\r\ntwo\r\n";
    let (window, view) = open(cx, doc(crlf, crlf, crlf));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    // After "one\r\n".
    set_caret(cx, &view, 5);
    act(cx, window, |window, cx| window.input("x\ny\nz\n", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, "one\r\nx\r\ny\r\nz\r\ntwo\r\n");
    assert_eq!(editor, core);
    assert_eq!(caret(cx, &view), "one\r\nx\r\ny\r\nz\r\n".len());
}

/// The editor's text and the core's output are both `expected`, and the caret sits at `at`.
fn assert_result(cx: &mut TestAppContext, view: &Entity<MergeWindow>, expected: &str, at: usize) {
    let (editor, core) = texts(cx, view);
    assert_eq!(core, expected);
    assert_eq!(editor, expected);
    assert_eq!(caret(cx, view), at);
}

#[gpui_kit::test]
fn a_paste_of_mixed_endings_gets_the_files_ending_through_undo_and_redo(cx: &mut TestAppContext) {
    let crlf = "one\r\ntwo\r\n";
    let (window, view) = open(cx, doc(crlf, crlf, crlf));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    // After "one\r\n". The paste's first and last breaks need a `\r`; the middle one has it.
    set_caret(cx, &view, 5);
    act(cx, window, |window, cx| window.input("x\ny\r\nz\n", cx));
    let pasted = "one\r\nx\r\ny\r\nz\r\ntwo\r\n";
    assert_result(cx, &view, pasted, "one\r\nx\r\ny\r\nz\r\n".len());
    act(cx, window, |window, cx| window.press("secondary-z", cx));
    assert_result(cx, &view, crlf, 5);
    act(cx, window, |window, cx| window.press("secondary-shift-z", cx));
    assert_result(cx, &view, pasted, "one\r\nx\r\ny\r\nz\r\n".len());
}

#[gpui_kit::test]
fn a_paste_of_crlf_into_an_lf_file_loses_carriage_returns_through_undo_and_redo(
    cx: &mut TestAppContext,
) {
    let lf = "one\ntwo\n";
    let (window, view) = open(cx, doc(lf, lf, lf));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 4);
    // A lone `\r` is no line break and stays.
    act(cx, window, |window, cx| window.input("\rx\r\ny\nz\r\n", cx));
    let pasted = "one\n\rx\ny\nz\ntwo\n";
    assert_result(cx, &view, pasted, "one\n\rx\ny\nz\n".len());
    act(cx, window, |window, cx| window.press("secondary-z", cx));
    assert_result(cx, &view, lf, 4);
    act(cx, window, |window, cx| window.press("secondary-shift-z", cx));
    assert_result(cx, &view, pasted, "one\n\rx\ny\nz\n".len());
}

#[gpui_kit::test]
fn a_paste_at_three_carets_corrects_each_and_undoes_in_one_step(cx: &mut TestAppContext) {
    let crlf = "a\r\nb\r\nc\r\nd\r\n";
    let (window, view) = open(cx, doc(crlf, crlf, crlf));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 0);
    for _ in 0..2 {
        act(cx, window, |window, cx| {
            window.dispatch_action(AddCursorBelow.boxed_clone(), cx);
        });
    }
    // One batch of three patches, each with a bare `\n` before and after a `\r\n`.
    act(cx, window, |window, cx| window.input("p\nq\r\nr\n", cx));
    let each = "p\r\nq\r\nr\r\n";
    let pasted = format!("{each}a\r\n{each}b\r\n{each}c\r\nd\r\n");
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, pasted);
    assert_eq!(editor, pasted);
    act(cx, window, |window, cx| window.press("secondary-z", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, crlf, "one undo removes all three");
    assert_eq!(editor, crlf);
    act(cx, window, |window, cx| window.press("secondary-shift-z", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, pasted);
    assert_eq!(editor, pasted);
}

#[gpui_kit::test]
fn edits_that_arrive_together_keep_the_editor_and_core_equal(cx: &mut TestAppContext) {
    let crlf = "one\r\ntwo\r\n";
    let (window, view) = open(cx, doc(crlf, crlf, crlf));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 3);
    // Both keystrokes reach the window in one batch; the first needs a correction.
    act(cx, window, |window, cx| {
        window.press("enter", cx);
        window.input("x", cx);
    });
    let (editor, core) = texts(cx, &view);
    assert_eq!(editor, core);
    assert_eq!(core.matches("\r\n").count(), 3, "every newline is CRLF: {core:?}");
    assert!(!core.contains("\n\r"), "no bare LF before a CR: {core:?}");
}

#[gpui_kit::test]
fn undo_sends_waiting_edits_first(cx: &mut TestAppContext) {
    let lines = "a\n";
    let (window, view) = open(cx, doc(lines, lines, lines));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 1);
    act(cx, window, |window, cx| {
        window.input("x", cx);
        window.press("secondary-z", cx);
    });
    assert_eq!(texts(cx, &view), (lines.to_owned(), lines.to_owned()));
}

#[gpui_kit::test]
fn theme_settings_hold_the_merge_window_light_or_dark(cx: &mut TestAppContext) {
    use gpui_kit::component::ActiveTheme as _;
    use merge_config::settings::Theme;
    let lines = "a\n";
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        let settings = merge_app::WindowSettings { theme, ..merge_app::WindowSettings::default() };
        let _opened = common::open_with(cx, doc(lines, lines, lines), &settings);
        assert_eq!(cx.read(|cx| cx.theme().is_dark()), dark, "{theme:?}");
    }
}

#[gpui_kit::test]
fn the_tab_key_types_the_tab_width_in_spaces(cx: &mut TestAppContext) {
    const TAB_WIDTH: usize = 6;
    let settings = merge_app::WindowSettings {
        typography: merge_app::Typography {
            tab_width: TAB_WIDTH,
            ..merge_app::Typography::default()
        },
        ..merge_app::WindowSettings::default()
    };
    let lines = "a\n";
    let (window, view, _) = common::open_with(cx, doc(lines, lines, lines), &settings);
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 0);
    act(cx, window, |window, cx| window.press("tab", cx));
    let (editor, core) = texts(cx, &view);
    assert_eq!(core, "      a\n");
    assert_eq!(editor, core);
}

#[gpui_kit::test]
fn the_tab_key_types_four_spaces_by_default(cx: &mut TestAppContext) {
    let lines = "a\n";
    let (window, view) = open(cx, doc(lines, lines, lines));
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    set_caret(cx, &view, 0);
    act(cx, window, |window, cx| window.press("tab", cx));
    assert_eq!(texts(cx, &view).1, "    a\n");
}

#[gpui_kit::test]
fn the_region_holding_the_caret_is_highlighted_unless_unchanged(cx: &mut TestAppContext) {
    // Regions: 0 a, 1 conflict, 2 c, 3 D (left only), 4 e.
    // Result bytes: a\n 0..2, L\nR\n 2..6, c\n 6..8, D\n 8..10, e\n 10..12.
    let (window, view) = open(cx, doc("a\nb\nc\nd\ne\n", "a\nL\nc\nD\ne\n", "a\nR\nc\nd\ne\n"));
    // The window opens on the conflict; start in unchanged `a`.
    set_caret(cx, &view, 0);
    let highlighted = |cx: &mut TestAppContext| cx.read(|cx| view.read(cx).highlighted());
    assert_eq!(highlighted(cx), None, "the caret starts in unchanged `a`");
    act(cx, window, |window, cx| {
        window.press("secondary-alt-down", cx);
    });
    assert_eq!(highlighted(cx), Some((RegionIx::new(1), 2..6)));
    // Picking left shrinks the conflict to L\n, and the highlight with it.
    act(cx, window, |window, cx| window.press("secondary-1", cx));
    assert_eq!(highlighted(cx), Some((RegionIx::new(1), 2..4)));
    // Now: a\n 0..2, L\n 2..4, c\n 4..6, D\n 6..8, e\n 8..10.
    set_caret(cx, &view, 6);
    assert_eq!(highlighted(cx), Some((RegionIx::new(3), 6..8)), "a one-sided change");
    set_caret(cx, &view, 4);
    assert_eq!(highlighted(cx), None, "unchanged `c`");
}

/// After a jump the current region's frame and bars blink for 500 ms (spec §5): shown and
/// hidden in turn, each for `BLINK`, starting shown and ending hidden. The bars stay after.
const BLINK: Duration = Duration::from_millis(100);

/// The result's edge bar and frame: `(flashing, bar, frame)`. The result holds one of each
/// at most.
type ResultMarks = (bool, Option<Range<usize>>, Option<Range<usize>>);

fn result_marks(cx: &mut TestAppContext, view: &Entity<MergeWindow>) -> ResultMarks {
    let one = |ranges: Vec<Range<usize>>| {
        assert!(ranges.len() <= 1, "more than one mark: {ranges:?}");
        ranges.into_iter().next()
    };
    cx.read(|cx| {
        let view = view.read(cx);
        (view.flashing(), one(view.result_edge_bars(cx)), one(view.result_frames(cx)))
    })
}

fn wait_blink(cx: &mut TestAppContext) {
    cx.executor().advance_clock(BLINK);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_jump_blinks_the_frame_and_bar_then_leaves_the_bar(cx: &mut TestAppContext) {
    // Regions: 0 a, 1 conflict, 2 c, 3 conflict, 4 e.
    // Result bytes: a\n 0..2, L\nR\n 2..6, c\n 6..8, M\nN\n 8..12, e\n 12..14.
    let (window, view) = open(cx, doc("a\nb\nc\nd\ne\n", "a\nL\nc\nM\ne\n", "a\nR\nc\nN\ne\n"));
    // The window opens on the first conflict: the bar at rest, no frame.
    assert_eq!(result_marks(cx, &view), (false, Some(2..6), None));
    set_caret(cx, &view, 0);
    assert_eq!(result_marks(cx, &view), (false, None, None), "unchanged `a`");
    let press = |cx: &mut TestAppContext, key: &str| {
        act(cx, window, |window, cx| window.press(key, cx));
    };
    press(cx, "secondary-alt-down");
    let mut seen = vec![result_marks(cx, &view)];
    for _ in 0..5 {
        wait_blink(cx);
        seen.push(result_marks(cx, &view));
    }
    let lit = (true, Some(2..6), Some(2..6));
    let dark = (true, None, None);
    assert_eq!(
        seen,
        [lit.clone(), dark.clone(), lit.clone(), dark.clone(), lit, (false, Some(2..6), None)]
    );
    // A jump to conflict 2, then back to conflict 1 mid-blink, starts the half second
    // again: four blinks later the first would be over.
    press(cx, "secondary-alt-down");
    wait_blink(cx);
    wait_blink(cx);
    press(cx, "secondary-alt-up");
    assert_eq!(result_marks(cx, &view), (true, Some(2..6), Some(2..6)));
    for _ in 0..4 {
        wait_blink(cx);
    }
    assert_eq!(result_marks(cx, &view), (true, Some(2..6), Some(2..6)), "restarted");
    wait_blink(cx);
    assert_eq!(result_marks(cx, &view), (false, Some(2..6), None));
    // No earlier conflict: the caret stays and nothing blinks.
    press(cx, "secondary-alt-up");
    assert_eq!(result_marks(cx, &view), (false, Some(2..6), None));
}

/// The top panes' rows framed now, as `(pane, row)`, over `panes` panes and `rows` rows.
fn framed_cells(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    panes: usize,
    rows: usize,
) -> Vec<(usize, usize)> {
    let mut framed = Vec::new();
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        framed = (0..panes)
            .flat_map(|pane| (0..rows).map(move |row| (pane, row)))
            .filter(|&(pane, row)| {
                window.try_find(cell_frame_id(pane, RowIx::new(row), 0)).is_some()
            })
            .collect();
    });
    framed
}

#[gpui_kit::test]
fn a_jump_frames_the_regions_rows_in_each_top_pane_while_it_blinks(cx: &mut TestAppContext) {
    // Rows: 0 a, 1–2 the conflict, 3 c. The base pane hides: panes 0 left, 1 right.
    const PANES: usize = 2;
    const ROWS: usize = 4;
    let (window, view) = open(cx, doc("a\nb\nb2\nc\n", "a\nL\nL2\nc\n", "a\nR\nR2\nc\n"));
    assert_eq!(framed_cells(cx, window, PANES, ROWS), [], "no frame at rest");
    set_caret(cx, &view, 0);
    act(cx, window, |window, cx| window.press("secondary-alt-down", cx));
    let framed = [(0, 1), (0, 2), (1, 1), (1, 2)];
    assert_eq!(framed_cells(cx, window, PANES, ROWS), framed, "shown at the jump");
    wait_blink(cx);
    assert_eq!(framed_cells(cx, window, PANES, ROWS), [], "hidden on the next step");
    wait_blink(cx);
    assert_eq!(framed_cells(cx, window, PANES, ROWS), framed);
    for _ in 0..3 {
        wait_blink(cx);
    }
    assert_eq!(framed_cells(cx, window, PANES, ROWS), [], "gone after the blink");
}

const BAD_LINES: [&str; 2] = [
    "/c/config.triad:2: tab-width 0 is outside 1–16",
    "/c/config.triad:5: unknown setting `scrol-sync`",
];

/// The role and accessible label of the element `id`; none when it is not drawn.
fn element(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    id: &'static str,
) -> Option<(Option<gpui_kit::Role>, Option<String>)> {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        window.try_find(id).map(|e| (e.role(), e.label().map(str::to_owned)))
    })
}

fn set_errors(
    cx: &mut TestAppContext,
    view: &gpui_kit::Entity<merge_app::MergeWindow>,
    lines: &[&str],
) {
    let lines: Vec<String> = lines.iter().map(|&l| l.to_owned()).collect();
    view.update(cx, |view, cx| view.set_settings_errors(&lines, cx));
}

#[gpui_kit::test]
fn settings_errors_show_in_an_alert_banner(cx: &mut TestAppContext) {
    use merge_app::settings_banner::BANNER_ID;
    let lines = "a\n";
    let (window, view) = open(cx, doc(lines, lines, lines));
    assert_eq!(element(cx, window, BANNER_ID), None, "no banner at first");
    set_errors(cx, &view, &BAD_LINES);
    assert_eq!(
        cx.read(|cx| view.read(cx).settings_banner().map(ToString::to_string)),
        Some(BAD_LINES.join("\n"))
    );
    assert_eq!(
        element(cx, window, BANNER_ID),
        Some((
            Some(gpui_kit::Role::Alert),
            Some(format!("The config file has errors: {}", BAD_LINES.join("; ")))
        ))
    );
}

#[gpui_kit::test]
fn the_settings_banner_closes_with_its_button_and_reopens_on_new_errors(cx: &mut TestAppContext) {
    use merge_app::settings_banner::{BANNER_ID, CLOSE_ID};
    let lines = "a\n";
    let (window, view) = open(cx, doc(lines, lines, lines));
    set_errors(cx, &view, &BAD_LINES);
    assert_eq!(
        element(cx, window, CLOSE_ID),
        Some((Some(gpui_kit::Role::Button), Some("Close".to_owned())))
    );
    act(cx, window, |window, cx| window.click(CLOSE_ID, cx));
    assert_eq!(element(cx, window, BANNER_ID), None);
    assert_eq!(cx.read(|cx| view.read(cx).settings_banner().cloned()), None);
    set_errors(cx, &view, &BAD_LINES[..1]);
    assert_eq!(
        cx.read(|cx| view.read(cx).settings_banner().map(ToString::to_string)),
        Some(BAD_LINES[0].to_owned())
    );
}

#[gpui_kit::test]
fn a_clean_reload_closes_the_settings_banner(cx: &mut TestAppContext) {
    use merge_app::settings_banner::BANNER_ID;
    let lines = "a\n";
    let (window, view) = open(cx, doc(lines, lines, lines));
    set_errors(cx, &view, &BAD_LINES);
    set_errors(cx, &view, &[]);
    assert_eq!(element(cx, window, BANNER_ID), None);
}

/// The result's bands as the editor tracks them, and as a rebuild from the core gives them.
fn bands_and_rebuild(
    cx: &mut TestAppContext,
    view: &gpui_kit::Entity<merge_app::MergeWindow>,
) -> (Vec<RangeDecoration>, Vec<RangeDecoration>) {
    cx.read(|cx| {
        let window = view.read(cx);
        (window.result_bands(cx), window.core_result_bands(cx))
    })
}

#[gpui_kit::test]
fn the_result_bands_follow_edits_picks_and_undo(cx: &mut TestAppContext) {
    // Left changes line 1; line 3 conflicts. The result reads `a\nB\nc\nD\nE\n`.
    let (window, view) = open(cx, doc("a\nb\nc\nd\n", "a\nB\nc\nD\n", "a\nb\nc\nE\n"));
    let check = |cx: &mut TestAppContext, step: &str| {
        let (tracked, rebuilt) = bands_and_rebuild(cx, &view);
        assert_eq!(tracked, rebuilt, "after {step}");
    };
    check(cx, "opening");
    act(cx, window, |window, cx| window.click(RESULT_ID, cx));
    // Inside left's band, after `B`, then again at the same place.
    set_caret(cx, &view, 3);
    act(cx, window, |window, cx| window.input("x", cx));
    check(cx, "a key inside a band");
    act(cx, window, |window, cx| window.input("y", cx));
    check(cx, "a second key inside the band");
    act(cx, window, |window, cx| window.press("enter", cx));
    check(cx, "a newline inside the band");
    // At the start of the conflict's first line: the core gives the key to the conflict,
    // which the editor's tracking leaves out.
    let conflict = cx.read(|cx| {
        let doc = view.read(cx).document();
        doc.region_ixs()
            .find(|&r| doc.region(r).kind == merge_core::merge3::Kind::Conflict)
            .map(|r| doc.region_bytes(r).start)
            .expect("one conflict")
    });
    set_caret(cx, &view, conflict);
    act(cx, window, |window, cx| window.input("z", cx));
    check(cx, "a key at the start of a band");
    act(cx, window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::Undo), cx);
    });
    check(cx, "undo");
    act(cx, window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::TakeLeft), cx);
    });
    check(cx, "a pick");
}

#[gpui_kit::test]
fn a_window_size_the_user_picks_stays(cx: &mut TestAppContext) {
    let (window, _) = open(cx, doc("a\n", "b\n", "c\n"));
    let picked = size(px(900.), px(600.));
    cx.simulate_window_resize(window, picked);
    act(cx, window, TestWindowExt::render_frame);
    cx.run_until_parked();
    act(cx, window, |window, _| assert_eq!(window.window_bounds().get_bounds().size, picked));
}

/// The headless text system advances every character 0.6 em.
const CHAR_EMS: f32 = 0.6;
/// The bar's inset and width, then the pick target's width, before a top pane's line
/// numbers (`docs/STYLE.md` § Top panes).
const PICK_SLOT: f32 = 6. + 3. + 18.;
/// After the line numbers, as in the result's gutter: the mark's label and strip, then the
/// editors' gutter margin before the text.
const AFTER_NUMBERS: f32 = 12. + 3. + 6.;
/// The divider on the left edge of each top pane after the first.
const DIVIDER: f32 = 1.;

/// `lines` numbered lines, each terminated.
fn numbered(lines: usize) -> String {
    (0..lines).map(|n| n.to_string() + "\n").collect()
}

/// The distance from the left edge of each of `panes` top panes to its text on the first row.
fn text_offsets(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    panes: usize,
) -> Vec<f32> {
    let mut offsets = Vec::new();
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        let row = RowIx::new(0);
        offsets = (0..panes)
            .map(|pane| {
                let cell = window.find(cell_id(pane, row)).bounds();
                let text = window.find(cell_text_id(pane, row)).bounds();
                f32::from(text.origin.x - cell.origin.x)
            })
            .collect();
    });
    offsets
}

/// Each of `panes` panes' text offset when the line numbers take `digits` digits.
fn expected_offsets(digits: usize, panes: usize) -> Vec<f32> {
    #[expect(clippy::cast_precision_loss, reason = "a handful of digits")]
    let numbers = digits as f32 * DEFAULT_FONT_SIZE * CHAR_EMS;
    let offset = PICK_SLOT + numbers + AFTER_NUMBERS;
    (0..panes).map(|pane| if pane == 0 { offset } else { offset + DIVIDER }).collect()
}

/// The space between a pane's left edge and a pick target's glyph (`docs/STYLE.md`
/// § Top panes): the 6 px inset, the bar's 3 px, then 2 px.
const PICK_GLYPH_LEFT: f32 = 6. + 3. + 2.;

#[gpui_kit::test]
fn the_top_panes_bar_stands_as_far_in_as_the_results(cx: &mut TestAppContext) {
    // Row 1 is the conflict, the current region. The result's editor draws its bar at the
    // left of its content, inset from the pane.
    let (window, view) = open(cx, doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n"));
    let mut seen = (0., Vec::new());
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        let result = window.find(RESULT_ID).bounds();
        let content = view.read(cx).result_editor().read(cx).input_bounds();
        let row = RowIx::new(1);
        let bars = (0..2)
            .map(|pane| {
                let cell = window.find(cell_id(pane, row)).bounds();
                let bar = window.find(edge_bar_id(pane, row, 0)).bounds();
                (f32::from(bar.origin.x - cell.origin.x), f32::from(bar.size.width))
            })
            .collect();
        seen = (f32::from(content.origin.x - result.origin.x), bars);
    });
    let (inset, bars) = seen;
    assert_eq!(inset, 6., "the result's bar inset (`docs/STYLE.md`)");
    assert_eq!(bars, [(inset, 3.), (inset + DIVIDER, 3.)]);
}

#[gpui_kit::test]
fn a_pick_targets_glyph_stands_clear_of_the_current_regions_bar(cx: &mut TestAppContext) {
    // Row 1 is the conflict, the current region, so the bar shows beside its pick targets.
    let (window, _) = open(cx, doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n"));
    let mut offsets = Vec::new();
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        let row = RowIx::new(1);
        offsets = (0..2)
            .map(|pane| {
                let cell = window.find(cell_id(pane, row)).bounds();
                let glyph = window.find(pick_glyph_id(pane, row)).bounds();
                f32::from(glyph.origin.x - cell.origin.x)
            })
            .collect();
    });
    assert_eq!(offsets, [PICK_GLYPH_LEFT, PICK_GLYPH_LEFT + DIVIDER]);
}

#[gpui_kit::test]
fn short_inputs_number_their_lines_in_three_digits_beside_the_text(cx: &mut TestAppContext) {
    // 999 lines: the last number still takes three digits (spec §5 Gutters).
    let short = numbered(999);
    let (window, _) = open(cx, doc(&short, &short, "x\n"));
    assert_eq!(text_offsets(cx, window, 2), expected_offsets(3, 2));
}

#[gpui_kit::test]
fn the_longest_input_sets_one_number_width_for_every_top_pane(cx: &mut TestAppContext) {
    // Right holds 1,000 lines; left one. Both panes take four digits, so their text lines up.
    let (window, _) = open(cx, doc("x\n", "x\n", &numbered(1000)));
    assert_eq!(text_offsets(cx, window, 2), expected_offsets(4, 2));
    act(cx, window, |window, cx| {
        window.dispatch_action(merge_app::ToggleBasePane.boxed_clone(), cx);
    });
    assert_eq!(text_offsets(cx, window, 3), expected_offsets(4, 3));
}

#[gpui_kit::test]
fn a_long_base_widens_the_numbers_while_its_pane_is_hidden(cx: &mut TestAppContext) {
    // The width holds across the base pane's toggle, so the sides' text never shifts.
    let (window, _) = open(cx, doc(&numbered(10_000), "x\n", "y\n"));
    assert_eq!(text_offsets(cx, window, 2), expected_offsets(5, 2));
}

#[gpui_kit::test]
fn line_numbers_follow_the_pick_target_and_precede_the_conflict_mark(cx: &mut TestAppContext) {
    // Row 1 is the conflict, whose line numbers pick their lines. The result's order: the
    // number, then the mark, then the text.
    let (window, _) = open(cx, doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n"));
    let row = RowIx::new(1);
    let mut found = Vec::new();
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        found = (0..2)
            .map(|pane| {
                let cell = window.find(cell_id(pane, row)).bounds();
                let number = window.find(line_pick_id(pane, row)).bounds();
                let text = window.find(cell_text_id(pane, row)).bounds();
                (
                    f32::from(number.origin.x - cell.origin.x),
                    f32::from(number.size.width),
                    f32::from(text.origin.x - number.right()),
                )
            })
            .collect();
    });
    let digits = 3. * DEFAULT_FONT_SIZE * CHAR_EMS;
    assert_eq!(
        found,
        [(PICK_SLOT, digits, AFTER_NUMBERS), (PICK_SLOT + DIVIDER, digits, AFTER_NUMBERS)]
    );
}

#[gpui_kit::test]
fn a_top_pane_marks_a_conflict_on_its_first_row(cx: &mut TestAppContext) {
    // Row 0 is `a`, rows 1 to 3 are the conflict.
    let (window, _) = open(cx, doc("a\n1\n2\n3\nz\n", "a\nL\nL\nL\nz\n", "a\nR\nR\nR\nz\n"));
    for pane in 0..2 {
        let marks =
            [0, 1, 2, 3, 4].map(|row| shown(cx, window, input_mark_id(pane, RowIx::new(row))));
        assert_eq!(marks, [false, true, false, false, false], "pane {pane}");
    }
}

/// The caret blinks every 500 ms and rests, shown, 10 s after the last key, click or focus
/// (spec §9), so an idle window draws nothing; the theme carries the policy to every editor.
#[gpui_kit::test]
fn the_caret_blinks_then_rests_after_ten_seconds(cx: &mut TestAppContext) {
    use gpui_kit::base::input::CursorBlink;
    cx.update(common::init);
    let expected = CursorBlink::blinking(Duration::from_millis(500))
        .with_idle_timeout(Duration::from_secs(10));
    cx.update(|cx| assert_eq!(gpui_kit::base::Theme::global(cx).cursor_blink, expected));
    // A change of mode keeps it.
    cx.update(|cx| {
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        assert_eq!(gpui_kit::base::Theme::global(cx).cursor_blink, expected);
    });
}
