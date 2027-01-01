//! Headless tests of the columns of a merge with more than two sides (spec §5): a side
//! collapses to a strip, and opens again.

use gpui_kit::{AnyWindowHandle, Entity, Pixels, TestAppContext, px, size};
use merge_app::toolbar::Tool;
use merge_app::window::{
    CONFLICT_BADGE_ID, cell_id, collapse_id, input_match_next_id, strip_cell_id, strip_heading_id,
    strip_mark_id, strip_number_id,
};
use merge_app::{MergeWindow, ToggleBasePane, WindowSettings};
use merge_core::document::{Labels, MergeDocument, MergeOptions};
use merge_core::merge3::{Inputs, Source};
use merge_view::rows::RowIx;

use crate::common::{
    act, bounds, click_and_wait, doc, is_toggled, label, open, open_with, shown, text,
    viewport_width,
};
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
    click_and_wait(cx, window, collapse_id(Source::Side(1)));
    assert_eq!(titles(cx, &view), ["Side 1", "Side 3"]);
    let each = (viewport_width(cx, window) - STRIP) / 2.;
    for width in widths::<2>(cx, window) {
        assert!((width - each).abs() <= ROUNDING, "{width:?}, not {each:?}");
    }
    // The strip is between the panes, in the headings and in the rows.
    let strips = [strip_heading_id(Source::Side(1)), strip_cell_id(Source::Side(1), 0)]
        .map(|id| bounds(cx, window, id));
    let [left, right] = [0, 1].map(|pane| bounds(cx, window, cell_id(pane, RowIx::new(0))));
    for strip in strips {
        assert_eq!(strip.size.width, STRIP);
        assert_eq!((strip.left(), strip.right()), (left.right(), right.left()));
    }
    assert_eq!(label(cx, window, strip_heading_id(Source::Side(1))), "Expand Side 2");
    // The button is beside the short title, in the left half of its heading.
    let button = bounds(cx, window, collapse_id(Source::Side(0)));
    assert!(button.right() < left.center().x);
    // The merge does not change.
    assert_eq!(label(cx, window, CONFLICT_BADGE_ID), badge);

    click_and_wait(cx, window, strip_heading_id(Source::Side(1)));
    assert_eq!(titles(cx, &view), ["Side 1", "Side 2", "Side 3"]);
    assert!(!shown(cx, window, strip_heading_id(Source::Side(1))));
}

#[gpui_kit::test]
fn a_strip_marks_only_the_conflicts_of_its_side(cx: &mut TestAppContext) {
    let (window, view) = open(cx, three_sides());
    click_and_wait(cx, window, collapse_id(Source::Side(2)));
    let marks =
        [0, 1, 2].map(|row| shown(cx, window, strip_mark_id(Source::Side(2), RowIx::new(row))));
    assert_eq!(marks, [true, false, false]);
    // A click on a row of the strip opens the side too.
    click_and_wait(cx, window, strip_cell_id(Source::Side(2), 1));
    assert_eq!(titles(cx, &view).len(), 3);
}

#[gpui_kit::test]
fn a_strip_marks_a_conflict_of_three_lines_on_its_first_row(cx: &mut TestAppContext) {
    let sides = ["X\nX\nX\n", "Y\nY\nY\n", "Z\nZ\nZ\n"].map(text).to_vec();
    let inputs = Inputs::new(sides, ["a\nb\nc\n"; 2].map(text).to_vec()).expect("three sides");
    let doc = MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("a merge");
    let (window, _) = open(cx, doc);
    click_and_wait(cx, window, collapse_id(Source::Side(2)));
    let marks =
        [0, 1, 2].map(|row| shown(cx, window, strip_mark_id(Source::Side(2), RowIx::new(row))));
    assert_eq!(marks, [true, false, false]);
}

#[gpui_kit::test]
fn the_last_open_side_has_no_button(cx: &mut TestAppContext) {
    let (window, view) = open(cx, three_sides());
    let top = bounds(cx, window, cell_id(0, RowIx::new(0))).top();
    click_and_wait(cx, window, collapse_id(Source::Side(0)));
    click_and_wait(cx, window, collapse_id(Source::Side(1)));
    assert_eq!(titles(cx, &view), ["Side 3"]);
    assert!(!shown(cx, window, collapse_id(Source::Side(2))));
    // The headings keep their height, so the rows do not move.
    assert_eq!(bounds(cx, window, cell_id(0, RowIx::new(0))).top(), top);
}

#[gpui_kit::test]
fn a_three_way_merge_has_no_button(cx: &mut TestAppContext) {
    let (window, _) = open(cx, doc("a\n", "b\n", "c\n"));
    assert!(!shown(cx, window, collapse_id(Source::Side(0))));
    assert!(!shown(cx, window, collapse_id(Source::Side(1))));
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
        let button = bounds(cx, window, collapse_id(Source::Side(pane)));
        assert_eq!(button.size.width, px(18.));
        assert!(button.left() >= column.left() && button.right() <= column.right(), "{pane}");
    }
}

#[gpui_kit::test]
fn the_base_opens_at_the_left_once_for_all_equal_bases(cx: &mut TestAppContext) {
    let (window, view) = open(cx, three_sides());
    click_and_wait(cx, window, Tool::BasePane.id());
    assert_eq!(titles(cx, &view), ["Base", "Side 1", "Side 2", "Side 3"]);
    assert!(is_toggled(cx, window, Tool::BasePane.id()));
    // The base collapses as a side does, and its strip marks each conflict.
    click_and_wait(cx, window, collapse_id(Source::Base(0)));
    assert_eq!(titles(cx, &view), ["Side 1", "Side 2", "Side 3"]);
    assert_eq!(bounds(cx, window, strip_heading_id(Source::Base(0))).left(), px(0.));
    assert_eq!(label(cx, window, strip_heading_id(Source::Base(0))), "Expand Base");
    let marks =
        [0, 1, 2].map(|row| shown(cx, window, strip_mark_id(Source::Base(0), RowIx::new(row))));
    assert_eq!(marks, [true, false, true]);
    assert!(is_toggled(cx, window, Tool::BasePane.id()));

    click_and_wait(cx, window, Tool::BasePane.id());
    assert!(!shown(cx, window, strip_heading_id(Source::Base(0))));
    assert!(!is_toggled(cx, window, Tool::BasePane.id()));
}

#[gpui_kit::test]
fn different_bases_each_have_a_numbered_pane(cx: &mut TestAppContext) {
    let sides = ["X\n", "Y\n", "Z\n"].map(text).to_vec();
    let inputs = Inputs::new(sides, ["b\n", "c\n"].map(text).to_vec());
    let inputs = inputs.expect("three sides, two bases");
    let doc = MergeDocument::new(inputs, MergeOptions::default(), Labels::none());
    let settings = WindowSettings { base_pane: true, ..WindowSettings::default() };
    let (_, view, _) = open_with(cx, doc.expect("no labels"), &settings);
    assert_eq!(titles(cx, &view), ["Base 1", "Base 2", "Side 1", "Side 2", "Side 3"]);
}

/// Eight sides and seven different bases are 15 columns of 40 px each. The heading keeps the
/// whole button there, with or without the controls of a search.
#[gpui_kit::test]
fn many_narrow_panes_keep_their_buttons_in_view(cx: &mut TestAppContext) {
    let texts =
        |name: &str, n: usize| (0..n).map(|i| text(&format!("{name}{i}\nk\n"))).collect::<Vec<_>>();
    let inputs = Inputs::new(texts("side", 8), texts("base", 7)).expect("eight sides, seven bases");
    // A pane with a label has a role chip before its title.
    let named = |n: usize| (0..n).map(|i| format!("label {i}")).collect::<Vec<_>>();
    let labels = Labels::new(named(8), named(7));
    let doc = MergeDocument::new(inputs, MergeOptions::default(), labels);
    let (window, view) = searching(cx, doc.expect("a label for each input"));
    click_and_wait(cx, window, Tool::BasePane.id());
    let sources = (0..7).map(Source::Base).chain((0..8).map(Source::Side));
    let sources: Vec<Source> = sources.collect();
    for &source in &sources {
        if shown(cx, window, strip_heading_id(source)) {
            click_and_wait(cx, window, strip_heading_id(source));
        }
    }
    cx.simulate_window_resize(window, size(px(600.), px(600.)));
    for query in ["", "k"] {
        set_query(cx, &view, query, false);
        for (pane, &source) in sources.iter().enumerate() {
            let column = bounds(cx, window, cell_id(pane, RowIx::new(0)));
            let button = bounds(cx, window, collapse_id(source));
            assert_eq!(button.size.width, px(18.), "{query:?}, {source:?}");
            assert!(
                button.left() >= column.left() && button.right() <= column.right(),
                "{query:?}, {source:?}: {button:?} in {column:?}"
            );
        }
    }
    click_and_wait(cx, window, collapse_id(Source::Side(7)));
    assert!(shown(cx, window, strip_heading_id(Source::Side(7))));
}

/// A side that no copy of a divergent change gives has one number on its strip and in the
/// gutter of the result, and copy `/1` does not have it.
#[gpui_kit::test]
fn the_strip_of_a_side_without_a_copy_has_its_number_in_the_gutter(cx: &mut TestAppContext) {
    let mut doc = three_sides();
    doc.number_copies(vec![None, None, Some(1)]);
    let (window, view) = open(cx, doc);
    assert_eq!(titles(cx, &view), ["Side 2", "Side 3", "Side 1"]);
    click_and_wait(cx, window, collapse_id(Source::Side(0)));
    assert_eq!(label(cx, window, strip_number_id(Source::Side(0))), "2");
}

/// `n` sides, each different, over `n - 1` different bases.
fn wide(n: usize) -> MergeDocument {
    let texts = |name: &str, n: usize| (0..n).map(|i| text(&format!("{name}{i}\n"))).collect();
    let inputs = Inputs::new(texts("side", n), texts("base", n - 1)).expect("one base fewer");
    MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels")
}

fn sized(width: f32) -> WindowSettings {
    WindowSettings { window_size: size(px(width), px(800.)), ..WindowSettings::default() }
}

fn names(name: &str, numbers: std::ops::RangeInclusive<usize>) -> Vec<String> {
    numbers.map(|n| format!("{name} {n}")).collect()
}

/// Spec §7.4: at most five panes open, each at least 200 px wide beside strips of 24 px.
#[gpui_kit::test]
fn a_window_opens_as_many_sides_as_fit_up_to_five(cx: &mut TestAppContext) {
    // Five panes and three strips take 1072 px. Two panes and six strips take 544 px, and
    // three panes and five strips take 720 px.
    for (width, open) in [(1200., 5), (1072., 5), (1071., 4), (720., 3), (719., 2), (300., 1)] {
        let (window, view, _) = open_with(cx, wide(8), &sized(width));
        assert_eq!(viewport_width(cx, window), px(width));
        assert_eq!(titles(cx, &view), names("Side", 1..=open), "{width}");
        for side in open..8 {
            assert!(shown(cx, window, strip_heading_id(Source::Side(side))), "{width}, {side}");
        }
    }
}

#[gpui_kit::test]
fn the_bases_collapse_first(cx: &mut TestAppContext) {
    let settings = WindowSettings { base_pane: true, ..sized(1200.) };
    let (_, view, _) = open_with(cx, wide(4), &settings);
    let expected = [names("Base", 1..=1), names("Side", 1..=4)].concat();
    assert_eq!(titles(cx, &view), expected);
    // The button does as the setting does.
    let (window, view, _) = open_with(cx, wide(4), &sized(1200.));
    click_and_wait(cx, window, Tool::BasePane.id());
    assert_eq!(titles(cx, &view), expected);
    assert!(shown(cx, window, strip_heading_id(Source::Base(2))));
}

#[gpui_kit::test]
fn the_panes_that_the_user_opens_stay_open(cx: &mut TestAppContext) {
    let (window, view, _) = open_with(cx, wide(8), &sized(1200.));
    click_and_wait(cx, window, strip_heading_id(Source::Side(5)));
    assert_eq!(titles(cx, &view), names("Side", 1..=6));
    cx.simulate_window_resize(window, size(px(600.), px(800.)));
    assert_eq!(titles(cx, &view), names("Side", 1..=6));
    // The first base opens for the button, over the limit too. The others are strips.
    // The window is too narrow for the button, so the menu's action does it.
    act(cx, window, |window, cx| window.dispatch_action(Box::new(ToggleBasePane), cx));
    cx.run_until_parked();
    let with_base = [names("Base", 1..=1), names("Side", 1..=6)].concat();
    assert_eq!(titles(cx, &view), with_base);
    assert!(shown(cx, window, strip_heading_id(Source::Base(1))));
    // A wider window opens no pane.
    cx.simulate_window_resize(window, size(px(2400.), px(800.)));
    assert_eq!(titles(cx, &view), with_base);
}

/// Sixteen sides and fifteen bases are 31 columns. Thirty strips of 24 px take more than the
/// window, so they get narrower: 560 px beside a pane of 40 px.
#[gpui_kit::test]
fn each_strip_of_a_very_wide_merge_is_in_the_window(cx: &mut TestAppContext) {
    let settings = WindowSettings { base_pane: true, ..sized(600.) };
    let (window, view, _) = open_with(cx, wide(16), &settings);
    assert_eq!(titles(cx, &view), ["Side 1"]);
    let strips = (0..15).map(Source::Base).chain((1..16).map(Source::Side));
    for source in strips {
        for id in [strip_heading_id(source), strip_cell_id(source, 0)] {
            let strip = bounds(cx, window, id);
            assert!((strip.size.width - px(560. / 30.)).abs() <= ROUNDING, "{source:?} {strip:?}");
            assert!(strip.right() <= px(600.) + ROUNDING, "{source:?} {strip:?}");
        }
    }
    click_and_wait(cx, window, strip_heading_id(Source::Side(15)));
    assert_eq!(titles(cx, &view), ["Side 1", "Side 16"]);
    // In a wider window, the strips have their full width.
    cx.simulate_window_resize(window, size(px(1400.), px(800.)));
    assert_eq!(bounds(cx, window, strip_heading_id(Source::Base(0))).size.width, STRIP);
}

/// 32 sides and 31 bases are 63 columns in the narrowest window that the settings take.
#[gpui_kit::test]
fn the_strips_of_the_narrowest_window_stay_in_it(cx: &mut TestAppContext) {
    let settings = WindowSettings { base_pane: true, ..sized(400.) };
    let (window, view, _) = open_with(cx, wide(32), &settings);
    let last = bounds(cx, window, strip_heading_id(Source::Side(31)));
    assert!((last.size.width - px(360. / 62.)).abs() <= ROUNDING, "{last:?}");
    assert!(last.right() <= px(400.) + ROUNDING, "{last:?}");
    // Beside many open panes, a strip keeps half of an equal share.
    for side in 16..31 {
        click_and_wait(cx, window, strip_heading_id(Source::Side(side)));
    }
    assert_eq!(titles(cx, &view).len(), 16);
    let last = bounds(cx, window, strip_heading_id(Source::Side(31)));
    assert!((last.size.width - px(400. / 63. / 2.)).abs() <= ROUNDING, "{last:?}");
    assert!(last.right() <= px(400.) + ROUNDING, "{last:?}");
}
