//! Headless tests of lookalike characters in the merge window (spec §5): every pane frames a
//! character other than ASCII that looks like an ASCII character, and punctuation only in
//! code, its comments and strings included.
#![expect(clippy::single_range_in_vec_init, reason = "a line can hold one frame")]

use std::ops::Range;
use std::path::Path;

use crate::common;

use common::{act, doc, open, open_with, set_caret, type_text};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::origin_column::Visibility;
use merge_app::window::lookalike_frames_id;
use merge_app::{MergeWindow, WindowSettings};
use merge_view::rows::RowIx;
use merge_view::status::FileNames;

const FIRST_ROW: RowIx = RowIx::new(0);
/// The left and right panes; the base pane is hidden.
const TOP_PANES: [usize; 2] = [0, 1];

/// No frame.
const NONE: Vec<Range<usize>> = Vec::new();

/// `is_аdmin`, with Cyrillic а at bytes 3..5.
const MIXED: &str = "is_\u{0430}dmin = 1\n";
/// An en dash in code at bytes 10..13, and one in a comment at 22..25.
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
    cx.run_until_parked();
    assert_eq!(top_frames(cx, &view), [vec![3..5], vec![3..5]]);
    assert_eq!(result_frames(cx, &view), [3..5]);
    assert_eq!(drawn(cx, window), [true, true]);
}

#[gpui_kit::test]
fn the_result_hover_names_a_lookalike_and_its_ascii(cx: &mut TestAppContext) {
    let (window, view) = open(cx, doc(MIXED, MIXED, MIXED));
    cx.run_until_parked();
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
    cx.run_until_parked();
    assert_eq!(top_frames(cx, &view), [NONE, NONE]);
    assert_eq!(result_frames(cx, &view), NONE);
    assert_eq!(drawn(cx, window), [false, false]);
    assert_eq!(result_hover(cx, window, &view, 3), None);
}

#[gpui_kit::test]
fn a_typed_lookalike_takes_a_frame_at_once(cx: &mut TestAppContext) {
    let (window, view) = open(cx, doc("a\n", "a\n", "a\n"));
    cx.run_until_parked();
    set_caret(cx, &view, 0);
    // Cyrillic о and `_x` before `a`: `о_xa` is a word with ASCII.
    type_text(cx, window, "\u{043E}_x");
    assert_eq!(result_frames(cx, &view), [0..2]);
}

#[gpui_kit::test]
fn code_frames_punctuation_in_its_comments_too(cx: &mut TestAppContext) {
    let (_, view, _) = open_with(cx, doc(DASHES, DASHES, DASHES), &named("a.rs"));
    cx.run_until_parked();
    assert_eq!(top_frames(cx, &view), [vec![10..13, 22..25], vec![10..13, 22..25]]);
    assert_eq!(result_frames(cx, &view), [10..13, 22..25]);
}

#[gpui_kit::test]
fn prose_and_plain_text_frame_no_punctuation(cx: &mut TestAppContext) {
    for name in ["a.md", "a.txt"] {
        let (_, view, _) = open_with(cx, doc(DASHES, DASHES, DASHES), &named(name));
        cx.run_until_parked();
        assert_eq!(top_frames(cx, &view), [NONE, NONE], "{name}");
        assert_eq!(result_frames(cx, &view), NONE, "{name}");
    }
}
