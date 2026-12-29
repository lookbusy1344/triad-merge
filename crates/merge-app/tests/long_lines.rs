//! Headless tests of long lines in the top panes (spec §5, Long lines): a pane draws only the
//! part of a long line that it shows, and a press still finds the byte under the pointer.

use crate::common;

use common::{act, doc, label, settle_scroll};
use gpui_kit::test::{ClickOptions, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, Entity, Pixels, ScrollDelta, TestAppContext, point, px};
use merge_app::window::{cell_id, cell_text_id};
use merge_app::{MergeWindow, ToggleWhitespace, WindowSettings};
use merge_config::settings::DEFAULT_FONT_SIZE;
use merge_core::merge3::Source;
use merge_view::rows::RowIx;
use merge_view::selection::InputSelection;

const PANE: usize = 0;
const LEFT: Source = Source::Side(0);
const ROW: RowIx = RowIx::new(0);
/// The headless text system advances each character of the basic plane 0.6 em.
const CHAR_EMS: f32 = 0.6;
/// The count of numbered words in a long line.
const WORDS: usize = 10_000;
/// The characters of one word: `w01234 `.
const WORD_CHARS: usize = 7;
/// The most characters a cell's name can hold: far fewer than the line, and more than any
/// window shows.
const MOST_NAMED: usize = 10_000;

fn column_width() -> Pixels {
    px(DEFAULT_FONT_SIZE * CHAR_EMS)
}

/// A line of [`WORDS`] numbered words, each after `lead`.
fn numbered(lead: &str) -> String {
    (0..WORDS).fold(String::new(), |line, n| line + &format!("{lead}{n:05} "))
}

/// Open a merge whose first line is `line` in each input, scrolled `columns` to the right.
fn scrolled(
    cx: &mut TestAppContext,
    line: &str,
    columns: f32,
) -> (AnyWindowHandle, Entity<MergeWindow>) {
    let text = |last: &str| format!("{line}\n{last}\n");
    let (window, view, _) =
        common::open_with(cx, doc(&text("b"), &text("l"), &text("r")), &WindowSettings::default());
    cx.run_until_parked();
    settle_scroll(cx, window);
    act(cx, window, |window, cx| {
        let by = point(-column_width() * columns, px(0.));
        window.scroll(cell_text_id(PANE, ROW), ScrollDelta::Pixels(by), cx);
    });
    cx.run_until_parked();
    settle_scroll(cx, window);
    (window, view)
}

/// The selection after a press in the middle of the character `column` columns from the left
/// edge of the pane, `count` times.
fn press(
    cx: &mut TestAppContext,
    (window, view): &(AnyWindowHandle, Entity<MergeWindow>),
    column: f32,
    count: usize,
) -> InputSelection {
    act(cx, *window, |window, cx| {
        let height = window.find(cell_text_id(PANE, ROW)).bounds().size.height;
        let options = ClickOptions::new()
            .with_offset(point(column_width() * (column + 0.25), height / 2.))
            .with_count(count);
        window.click_with_options(cell_text_id(PANE, ROW), options, cx);
    });
    cx.run_until_parked();
    cx.read(|cx| view.read(cx).input_selection()).expect("a press selects")
}

#[gpui_kit::test]
fn a_scrolled_long_line_names_only_the_part_it_shows(cx: &mut TestAppContext) {
    // Word 5000 starts at column 35000.
    let (window, _) = scrolled(cx, &numbered("w"), 35_000.);
    let name = label(cx, window, cell_id(PANE, ROW));
    assert!(name.contains("w05000 w05001 w05002"), "{name}");
    assert!(!name.contains("w00000") && !name.contains("w09999"));
    assert!(name.chars().count() < MOST_NAMED, "{} characters", name.chars().count());
}

/// Spec §6.5: a cell's name holds its text. The pane draws only a part of this line.
#[gpui_kit::test]
fn a_long_line_of_up_to_16_kib_names_all_its_text(cx: &mut TestAppContext) {
    const KIB: usize = 1024;
    for (length, whole) in [(16 * KIB, true), (16 * KIB + 1, false)] {
        // The line feed counts too.
        let line = format!("start{}end", "x".repeat(length - "start".len() - "end".len() - 1));
        let (window, _) = scrolled(cx, &line, 0.);
        let name = label(cx, window, cell_id(PANE, ROW));
        assert!(name.contains(": startx"), "{length}");
        assert_eq!(name.ends_with("xend"), whole, "{length}");
    }
}

#[gpui_kit::test]
fn an_unscrolled_long_line_names_its_start(cx: &mut TestAppContext) {
    let (window, _) = scrolled(cx, &numbered("w"), 0.);
    let name = label(cx, window, cell_id(PANE, ROW));
    assert!(name.contains("w00000 w00001") && !name.contains("w09999"), "{name}");
}

#[gpui_kit::test]
fn a_press_in_a_scrolled_long_line_finds_the_byte_under_it(cx: &mut TestAppContext) {
    let open = scrolled(cx, &numbered("w"), 35_000.);
    // Column 35010 is the `0` at offset 3 of word 5001, which starts at byte 35007.
    assert_eq!(press(cx, &open, 10., 1), InputSelection::caret(LEFT, 35_010));
    // A press jumps to its region, which takes the panes back to the left edge.
    let open = scrolled(cx, &numbered("w"), 35_000.);
    assert_eq!(press(cx, &open, 10., 2), InputSelection::new(LEFT, 35_007, 35_013));
}

#[gpui_kit::test]
fn a_press_counts_the_bytes_of_wide_utf8_and_the_columns_of_tabs(cx: &mut TestAppContext) {
    // `é` takes 2 bytes. Each word takes 8 bytes and 7 columns.
    let open = scrolled(cx, &numbered("é"), 35_000.);
    assert_eq!(press(cx, &open, 7., 1), InputSelection::caret(LEFT, 5001 * 8));
    // `abc\t` takes 4 bytes and 4 columns, then `\t` 1 byte and 4 columns: 8 columns, 5 bytes.
    let open = scrolled(cx, &"abc\t\t".repeat(WORDS), 40_000.);
    assert_eq!(press(cx, &open, 9., 1), InputSelection::caret(LEFT, 5001 * 5 + 1));
}

#[gpui_kit::test]
fn the_end_of_a_long_line_shows_at_the_end_of_the_scroll(cx: &mut TestAppContext) {
    let line = numbered("w");
    let open = scrolled(cx, &line, 1_000_000.);
    let name = label(cx, open.0, cell_id(PANE, ROW));
    assert!(name.contains("w09999") && !name.contains("w05000"), "{name}");
    // A press right of the text takes its end.
    assert_eq!(line.len(), WORDS * WORD_CHARS);
    act(cx, open.0, |window, cx| {
        let bounds = window.find(cell_text_id(PANE, ROW)).bounds();
        let options = ClickOptions::new()
            .with_offset(point(bounds.size.width - px(1.), bounds.size.height / 2.));
        window.click_with_options(cell_text_id(PANE, ROW), options, cx);
    });
    cx.run_until_parked();
    let end = cx.read(|cx| open.1.read(cx).input_selection()).expect("a press selects");
    assert_eq!(end, InputSelection::caret(LEFT, line.len()));
}

#[gpui_kit::test]
fn a_line_off_the_columns_draws_whole_once_it_scrolls(cx: &mut TestAppContext) {
    // An emoji is two columns wide in the headless text system.
    let line = format!("{}😀", numbered("w"));
    let (window, _) = scrolled(cx, &line, 0.);
    assert!(!label(cx, window, cell_id(PANE, ROW)).contains("w09999"), "unscrolled");
    let open = scrolled(cx, &line, 35_000.);
    let name = label(cx, open.0, cell_id(PANE, ROW));
    assert!(name.contains("w00000") && name.contains("w09999"));
    assert_eq!(press(cx, &open, 10., 1), InputSelection::caret(LEFT, 35_010));
}

/// A combining mark does not make a pane draw the whole of a long line.
#[gpui_kit::test]
fn an_unscrolled_line_with_combining_marks_draws_a_part(cx: &mut TestAppContext) {
    let (window, _) = scrolled(cx, &numbered("ที่"), 0.);
    let name = label(cx, window, cell_id(PANE, ROW));
    assert!(name.contains("ที่00000 ที่00001") && !name.contains("ที่09999"));
}

/// Marks that all draw on one character do not make a pane draw the whole of a long line.
#[gpui_kit::test]
fn an_unscrolled_line_with_a_long_run_of_marks_draws_a_part(cx: &mut TestAppContext) {
    let marks = "\u{0301}".repeat(100_000);
    for lead in ["x", ""] {
        let (window, _) = scrolled(cx, &format!("{lead}{marks}end"), 0.);
        let name = label(cx, window, cell_id(PANE, ROW));
        assert!(name.contains('\u{0301}') && !name.ends_with("end"), "{lead}");
        assert!(name.chars().count() < MOST_NAMED, "{} characters", name.chars().count());
    }
}

#[gpui_kit::test]
fn an_unscrolled_right_to_left_line_draws_whole(cx: &mut TestAppContext) {
    let (window, _) = scrolled(cx, &numbered("ש"), 0.);
    let name = label(cx, window, cell_id(PANE, ROW));
    assert!(name.contains("ש00000") && name.contains("ש09999"));
}

/// Where the sideways scroll of a line of 300 columns without a newline ends, after `toggles`
/// of Show Whitespace with no wait between them.
fn end_after_toggles(cx: &mut TestAppContext, toggles: usize) -> f32 {
    let text = "x".repeat(300);
    let (window, view, _) =
        common::open_with(cx, doc(&text, &text, &text), &WindowSettings::default());
    cx.run_until_parked();
    act(cx, window, |window, cx| {
        for _ in 0..toggles {
            window.dispatch_action(Box::new(ToggleWhitespace), cx);
        }
    });
    cx.run_until_parked();
    settle_scroll(cx, window);
    act(cx, window, |window, cx| {
        let by = point(px(-1_000_000.), px(0.));
        window.scroll(cell_text_id(PANE, ROW), ScrollDelta::Pixels(by), cx);
    });
    cx.run_until_parked();
    settle_scroll(cx, window);
    f32::from(cx.read(|cx| view.read(cx).rows_scroll_left()))
}

#[gpui_kit::test(iterations = 20)]
fn the_last_of_quick_whitespace_toggles_sets_the_end_of_the_scroll(cx: &mut TestAppContext) {
    const TOLERANCE: f32 = 0.01;
    let hidden = end_after_toggles(cx, 0);
    let moved = |end: f32| end - hidden;
    // The symbol of the missing newline takes one column.
    let shown = moved(end_after_toggles(cx, 1));
    assert!((shown - f32::from(column_width())).abs() < TOLERANCE, "shown: {shown}");
    let hidden_again = moved(end_after_toggles(cx, 2));
    assert!(hidden_again.abs() < TOLERANCE, "hidden again: {hidden_again}");
}
