//! Headless tests of lookalike characters in the merge window (spec §5): every pane frames a
//! character other than ASCII that looks like an ASCII character, and punctuation only in
//! code.
#![expect(clippy::single_range_in_vec_init, reason = "a line can hold one frame")]

use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use crate::common;

use common::{act, doc, open, open_with, set_caret, type_text, wait};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::origin_column::Visibility;
use merge_app::window::{LOOKALIKE_COUNT_ID, LOOKALIKE_UNCHECKED_ID, lookalike_frames_id};
use merge_app::{MergeWindow, WindowSettings};
use merge_view::rows::RowIx;
use merge_view::status::FileNames;

/// Longer than an editor's text rests before its frames are found again.
const PAST_SETTLE: Duration = Duration::from_secs(1);
const FIRST_ROW: RowIx = RowIx::new(0);
/// The left and right panes; the base pane is hidden.
const TOP_PANES: [usize; 2] = [0, 1];

/// No frame.
const NONE: Vec<Range<usize>> = Vec::new();

/// `is_аdmin`, with Cyrillic а at bytes 3..5.
const MIXED: &str = "is_\u{0430}dmin = 1\n";
/// An en dash in code at bytes 10..13, and one in a comment at 21..24.
const DASHES: &str = "let a = 1 \u{2013} 2; // x \u{2013} y\n";

fn result_frames(cx: &mut TestAppContext, view: &Entity<MergeWindow>) -> Vec<Range<usize>> {
    cx.read(|cx| view.read(cx).result_lookalike_frames(cx))
}

fn top_frames(cx: &mut TestAppContext, view: &Entity<MergeWindow>) -> Vec<Vec<Range<usize>>> {
    cx.read(|cx| {
        TOP_PANES.map(|pane| view.read(cx).cell_frames(pane, FIRST_ROW).expect("a line")).to_vec()
    })
}

/// Whether each top pane draws frames on its first row.
fn drawn(cx: &mut TestAppContext, window: AnyWindowHandle) -> [bool; 2] {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        TOP_PANES.map(|pane| window.try_find(lookalike_frames_id(pane, FIRST_ROW, 0)).is_some())
    })
}

/// The status bar's count of lookalike characters, or none while it hides.
fn count(cx: &mut TestAppContext, window: AnyWindowHandle) -> Option<String> {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        window
            .try_find(LOOKALIKE_COUNT_ID)
            .map(|count| count.label().unwrap_or_default().to_owned())
    })
}

/// The status bar's note that punctuation is not checked, or none while it hides.
fn unchecked_note(cx: &mut TestAppContext, window: AnyWindowHandle) -> Option<String> {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        window
            .try_find(LOOKALIKE_UNCHECKED_ID)
            .map(|note| note.label().unwrap_or_default().to_owned())
    })
}

/// A line of Rust with an error: an en dash, at bytes 3..6, is no Rust token.
const BROKEN_LINE: &str = " a \u{2013} b\n";

/// The lines of each chunk of the inputs: `CHUNK_LINES` of merge-syntax.
const CHUNK_LINES: usize = 2000;

/// The bytes of each comment line of [`broken_rust`].
const COMMENT_BYTES: usize = 300;

/// Two chunks of Rust, each with an error on its first line, then comments: 1.2 MB, past
/// the 1 MiB of unproven text after which the search stops its check. Then a third chunk
/// from line 4 000.
pub(crate) fn broken_rust() -> String {
    broken_rust_with(BROKEN_LINE)
}

/// [`broken_rust`] with `line`, a line of Rust with an error, first in each chunk. The
/// third chunk holds [`BROKEN_LINE`].
fn broken_rust_with(line: &str) -> String {
    let comment = format!("// {}\n", "x".repeat(COMMENT_BYTES));
    let chunk = format!("{line}{}", comment.repeat(CHUNK_LINES - 1));
    format!("{}{BROKEN_LINE}", chunk.repeat(2))
}

/// The text of the result editor's hover after it is asked about `offset`, or none.
fn result_hover(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    view: &Entity<MergeWindow>,
    offset: usize,
) -> Option<String> {
    let editor = cx.read(|cx| view.read(cx).result_editor().clone());
    act(cx, window, |window, cx| {
        editor.update(cx, |state, cx| {
            state.set_selected_range(offset..offset, cx);
            state.show_hover(window, cx);
        });
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let hover = editor.read(cx).hover_popover()?;
        // Another kind of hover shows as its debug text, which no assertion expects.
        Some(match &hover.hover.contents {
            lsp_types::HoverContents::Markup(markup) => markup.value.clone(),
            other => format!("{other:?}"),
        })
    })
}

/// Settings whose inputs are all named `name`.
fn named(name: &str) -> WindowSettings {
    let path = Path::new(name);
    WindowSettings {
        file_names: FileNames::three_way(path, path, path),
        ..WindowSettings::default()
    }
}

#[gpui_kit::test]
fn every_pane_frames_a_lookalike_letter(cx: &mut TestAppContext) {
    let (window, view) = open(cx, doc(MIXED, MIXED, MIXED));
    wait(cx, PAST_SETTLE);
    assert_eq!(top_frames(cx, &view), [vec![3..5], vec![3..5]]);
    assert_eq!(result_frames(cx, &view), [3..5]);
    assert_eq!(drawn(cx, window), [true, true]);
    assert_eq!(count(cx, window).as_deref(), Some("1 lookalike"));
}

#[gpui_kit::test]
fn the_result_hover_names_a_lookalike_and_its_ascii(cx: &mut TestAppContext) {
    let (window, view) = open(cx, doc(MIXED, MIXED, MIXED));
    wait(cx, PAST_SETTLE);
    // Markdown: every ASCII punctuation mark is escaped.
    let named = "U\\+0430 CYRILLIC SMALL LETTER A\\, not ASCII a";
    assert_eq!(result_hover(cx, window, &view, 3).as_deref(), Some(named));
    // The `i` of `is_`.
    assert_eq!(result_hover(cx, window, &view, 0), None);
}

#[gpui_kit::test]
fn the_setting_off_frames_nothing(cx: &mut TestAppContext) {
    let settings = WindowSettings { lookalikes: Visibility::Hidden, ..WindowSettings::default() };
    let (window, view, _) = open_with(cx, doc(MIXED, MIXED, MIXED), &settings);
    wait(cx, PAST_SETTLE);
    assert_eq!(top_frames(cx, &view), [NONE, NONE]);
    assert_eq!(result_frames(cx, &view), NONE);
    assert_eq!(drawn(cx, window), [false, false]);
    assert_eq!(count(cx, window), None);
    assert_eq!(result_hover(cx, window, &view, 3), None);
}

#[gpui_kit::test]
fn a_typed_lookalike_takes_a_frame_once_the_text_rests(cx: &mut TestAppContext) {
    let (window, view) = open(cx, doc("a\n", "a\n", "a\n"));
    wait(cx, PAST_SETTLE);
    set_caret(cx, &view, 0);
    // Cyrillic о and `_x` before `a`: `о_xa` is a word with ASCII.
    type_text(cx, window, "\u{043E}_x");
    assert_eq!(result_frames(cx, &view), NONE);
    assert_eq!(count(cx, window), None);
    wait(cx, PAST_SETTLE);
    assert_eq!(result_frames(cx, &view), [0..2]);
    assert_eq!(count(cx, window).as_deref(), Some("1 lookalike"));
}

/// The window redraws when a search lands, so that its count follows the text.
#[gpui_kit::test]
fn the_window_redraws_when_the_marks_land(cx: &mut TestAppContext) {
    let (window, view) = open(cx, doc("a\n", "a\n", "a\n"));
    wait(cx, PAST_SETTLE);
    set_caret(cx, &view, 0);
    type_text(cx, window, "\u{043E}_x");
    cx.run_until_parked();
    let redrawn = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = std::rc::Rc::clone(&redrawn);
    let _watch = cx.update(|cx| cx.observe(&view, move |_, _| seen.set(true)));
    wait(cx, PAST_SETTLE);
    assert!(redrawn.get(), "the window was not told to redraw");
}

#[gpui_kit::test]
fn code_frames_punctuation_outside_its_comments(cx: &mut TestAppContext) {
    let (_, view, _) = open_with(cx, doc(DASHES, DASHES, DASHES), &named("a.rs"));
    wait(cx, PAST_SETTLE);
    assert_eq!(top_frames(cx, &view), [vec![10..13], vec![10..13]]);
    assert_eq!(result_frames(cx, &view), [10..13]);
}

#[gpui_kit::test]
fn checked_punctuation_shows_no_unchecked_note(cx: &mut TestAppContext) {
    let (window, _, _) = open_with(cx, doc(DASHES, DASHES, DASHES), &named("a.rs"));
    wait(cx, PAST_SETTLE);
    assert_eq!(unchecked_note(cx, window), None);
}

#[gpui_kit::test]
fn a_result_that_does_not_parse_notes_its_unchecked_punctuation(cx: &mut TestAppContext) {
    // Only the right side changes, so the result takes its text.
    let plain = "fn a() {}\n";
    let (window, view, _) = open_with(cx, doc(plain, plain, &broken_rust()), &named("a.rs"));
    wait(cx, PAST_SETTLE);
    let note = unchecked_note(cx, window);
    assert_eq!(note.as_deref(), Some("Punctuation not checked: Right, Result"));
    // The dash on the first line is checked, in code, and marked.
    assert_eq!(result_frames(cx, &view).first(), Some(&(3..6)));
}

#[gpui_kit::test]
fn inputs_that_do_not_parse_note_their_unchecked_punctuation(cx: &mut TestAppContext) {
    // Only the right side changes, so the result takes its text, which parses.
    let (broken, plain) = (broken_rust(), "fn a() {}\n");
    let (window, _, _) = open_with(cx, doc(&broken, &broken, plain), &named("a.rs"));
    wait(cx, PAST_SETTLE);
    let note = unchecked_note(cx, window);
    assert_eq!(note.as_deref(), Some("Punctuation not checked: Left, Base"));
}

#[gpui_kit::test]
fn an_input_with_no_marks_before_its_unchecked_punctuation_shows_in_the_note(
    cx: &mut TestAppContext,
) {
    // Only an ASCII error before the cut at 4 000, so the left input marks nothing.
    let (broken, plain) = (broken_rust_with(" 0 fn f() {}\n"), "fn a() {}\n");
    let (window, _, _) = open_with(cx, doc(plain, &broken, plain), &named("a.rs"));
    wait(cx, PAST_SETTLE);
    let note = unchecked_note(cx, window);
    assert_eq!(note.as_deref(), Some("Punctuation not checked: Left, Result"));
}

#[gpui_kit::test]
fn prose_and_plain_text_frame_no_punctuation(cx: &mut TestAppContext) {
    for name in ["a.md", "a.txt"] {
        let (_, view, _) = open_with(cx, doc(DASHES, DASHES, DASHES), &named(name));
        wait(cx, PAST_SETTLE);
        assert_eq!(top_frames(cx, &view), [NONE, NONE], "{name}");
        assert_eq!(result_frames(cx, &view), NONE, "{name}");
    }
}
