//! Headless tests of the columns of a merge with more than two sides (spec §5): a side
//! collapses to a strip, and opens again.

use gpui_kit::{AnyWindowHandle, Entity, Pixels, TestAppContext, px, size};
use merge_app::MergeWindow;
use merge_app::window::{
    CONFLICT_BADGE_ID, cell_id, collapse_id, input_match_next_id, strip_cell_id, strip_heading_id,
    strip_mark_id, strip_number_id,
};
use merge_core::document::{Labels, MergeDocument, MergeOptions};
use merge_core::merge3::Inputs;
use merge_view::rows::RowIx;

use crate::common::{bounds, click_and_wait, doc, label, open, shown, text, viewport_width};
use crate::input_find::{searching, set_query};

/// STYLE.md § Top panes: the strip of a collapsed side.
const STRIP: Pixels = px(24.);
/// The columns share a width that is not a whole number of pixels for each.
const ROUNDING: Pixels = px(1.);

/// Rows: 0 a conflict of all three sides, 1 `k`, 2 a conflict of sides 0 and 1 over `d`, which
/// side 2 keeps.
fn three_sides() -> MergeDocument {
    labelled(Labels::none())
}

/// [`three_sides`] with these labels.
fn labelled(labels: Labels) -> MergeDocument {
    let sides = ["X\nk\nP\n", "Y\nk\nQ\n", "Z\nk\nd\n"].map(text).to_vec();
    let bases = ["b\nk\nd\n"; 2].map(text).to_vec();
    let inputs = Inputs::new(sides, bases).expect("three sides, two bases");
    MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels for each input")
}

fn titles(cx: &mut TestAppContext, view: &Entity<MergeWindow>) -> Vec<String> {
    cx.read(|cx| view.read(cx).pane_titles().map(ToString::to_string).collect())
}

fn widths<const N: usize>(cx: &mut TestAppContext, window: AnyWindowHandle) -> [Pixels; N] {
    std::array::from_fn(|pane| bounds(cx, window, cell_id(pane, RowIx::new(0))).size.width)
}

#[gpui_kit::test]
fn a_collapsed_side_gives_its_width_to_the_others_and_opens_again(cx: &mut TestAppContext) {
    let (window, view) = open(cx, three_sides());
    let badge = label(cx, window, CONFLICT_BADGE_ID);
    click_and_wait(cx, window, collapse_id(1));
    assert_eq!(titles(cx, &view), ["Side 1", "Side 3"]);
    let each = (viewport_width(cx, window) - STRIP) / 2.;
    for width in widths::<2>(cx, window) {
        assert!((width - each).abs() <= ROUNDING, "{width:?}, not {each:?}");
    }
    // The strip is between the panes, in the headings and in the rows.
    let strips = [strip_heading_id(1), strip_cell_id(1, 0)].map(|id| bounds(cx, window, id));
    let [left, right] = [0, 1].map(|pane| bounds(cx, window, cell_id(pane, RowIx::new(0))));
    for strip in strips {
        assert_eq!(strip.size.width, STRIP);
        assert_eq!((strip.left(), strip.right()), (left.right(), right.left()));
    }
    assert_eq!(label(cx, window, strip_heading_id(1)), "Expand Side 2");
    // The button is beside the short title, in the left half of its heading.
    let button = bounds(cx, window, collapse_id(0));
    assert!(button.right() < left.center().x);
    // The merge does not change.
    assert_eq!(label(cx, window, CONFLICT_BADGE_ID), badge);

    click_and_wait(cx, window, strip_heading_id(1));
    assert_eq!(titles(cx, &view), ["Side 1", "Side 2", "Side 3"]);
    assert!(!shown(cx, window, strip_heading_id(1)));
}

#[gpui_kit::test]
fn a_strip_marks_only_the_conflicts_of_its_side(cx: &mut TestAppContext) {
    let (window, view) = open(cx, three_sides());
    click_and_wait(cx, window, collapse_id(2));
    let marks = [0, 1, 2].map(|row| shown(cx, window, strip_mark_id(2, RowIx::new(row))));
    assert_eq!(marks, [true, false, false]);
    // A click on a row of the strip opens the side too.
    click_and_wait(cx, window, strip_cell_id(2, 1));
    assert_eq!(titles(cx, &view).len(), 3);
}

#[gpui_kit::test]
fn the_last_open_side_has_no_button(cx: &mut TestAppContext) {
    let (window, view) = open(cx, three_sides());
    let top = bounds(cx, window, cell_id(0, RowIx::new(0))).top();
    click_and_wait(cx, window, collapse_id(0));
    click_and_wait(cx, window, collapse_id(1));
    assert_eq!(titles(cx, &view), ["Side 3"]);
    assert!(!shown(cx, window, collapse_id(2)));
    // The headings keep their height, so the rows do not move.
    assert_eq!(bounds(cx, window, cell_id(0, RowIx::new(0))).top(), top);
}

#[gpui_kit::test]
fn a_three_way_merge_has_no_button(cx: &mut TestAppContext) {
    let (window, _) = open(cx, doc("a\n", "b\n", "c\n"));
    assert!(!shown(cx, window, collapse_id(0)));
    assert!(!shown(cx, window, collapse_id(1)));
}

#[gpui_kit::test]
fn a_long_title_leaves_the_button_and_the_controls_of_a_search_in_view(cx: &mut TestAppContext) {
    let long = |n: usize| vec!["a long label ".repeat(20); n];
    let (window, view) = searching(cx, labelled(Labels::new(long(3), long(2))));
    set_query(cx, &view, "k", false);
    cx.simulate_window_resize(window, size(px(600.), px(600.)));
    assert!(shown(cx, window, input_match_next_id(0)));
    for pane in 0..3 {
        let column = bounds(cx, window, cell_id(pane, RowIx::new(0)));
        let button = bounds(cx, window, collapse_id(pane));
        assert_eq!(button.size.width, px(18.));
        assert!(button.left() >= column.left() && button.right() <= column.right(), "{pane}");
    }
}

/// A side that no copy of a divergent change gives has one number on its strip and in the
/// gutter of the result, and copy `/1` does not have it.
#[gpui_kit::test]
fn the_strip_of_a_side_without_a_copy_has_its_number_in_the_gutter(cx: &mut TestAppContext) {
    let mut doc = three_sides();
    doc.number_copies(vec![None, None, Some(1)]);
    let (window, view) = open(cx, doc);
    assert_eq!(titles(cx, &view), ["Side 2", "Side 3", "Side 1"]);
    click_and_wait(cx, window, collapse_id(0));
    assert_eq!(label(cx, window, strip_number_id(0)), "2");
}
