use super::*;

#[gpui_kit::test]
fn a_navigation_waiting_on_a_stale_diff_runs_after_the_next_one(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "y");
    run_to_a_diff(cx, &o);
    // Left becomes ya b xc: the diff running knows only the y.
    type_at(cx, &o, Side::Left, 5, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    // No clock advance: a waiting navigation does not wait out the debounce.
    cx.run_until_parked();
    // Line 2 starts at left byte 5 (ya b) and right byte 4 (a b).
    assert_eq!(carets(cx, &o.view), (5, 4));
}

#[gpui_kit::test]
fn next_and_previous_difference_move_both_carets(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6), "no change after the last");
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2), "no change before the first");
}

#[gpui_kit::test]
fn the_bracket_chords_go_to_differences(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-]");
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-]");
    assert_eq!(carets(cx, &o.view), (6, 6));
    press(cx, &o, "secondary-[");
    assert_eq!(carets(cx, &o.view), (2, 2));
}

#[gpui_kit::test]
fn an_empty_region_reached_by_navigation_stays_current(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6));
    // Right byte 6 starts line e, in region 4 by line; the pin keeps region 3 current.
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2));
}

#[gpui_kit::test]
fn a_moved_caret_drops_the_pin(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    // Caret on right line 0: region 0, so the next change is region 1.
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (2, 2));
}

#[gpui_kit::test]
fn navigation_sees_edits_not_yet_recomputed(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    cx.run_until_parked();
    assert_eq!(carets(cx, &o.view), (4, 4));
}

#[gpui_kit::test]
fn navigation_after_an_edit_waits_for_the_recompute_off_the_ui_thread(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    let before = carets(cx, &o.view);
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), before, "no diff ran on the UI thread");
    // No clock advance: navigation does not wait out the debounce.
    cx.run_until_parked();
    assert_eq!(carets(cx, &o.view), (4, 4));
    assert_eq!(
        regions(cx, &o.view),
        [region(Kind2::Unchanged, 0..2, 0..2), region(Kind2::Changed, 2..3, 2..3),]
    );
}

#[gpui_kit::test]
fn navigations_waiting_for_a_recompute_run_in_turn(cx: &mut TestAppContext) {
    // Left becomes a b xc d xe: changes on lines 2 and 4.
    let files = Files::new("a\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 8, "x");
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    cx.run_until_parked();
    // Line 4 starts at left byte 9 (a b xc d) and right byte 8 (a b c d).
    assert_eq!(carets(cx, &o.view), (9, 8));
}

#[gpui_kit::test]
fn an_edit_drops_a_navigation_waiting_for_the_recompute(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    type_at(cx, &o, Side::Left, 0, "y");
    wait(cx, DIFF_DEBOUNCE);
    let left = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).cursor());
    assert_eq!(left, 1, "the caret stays after the typed y");
}

#[gpui_kit::test]
fn regions_left_past_the_end_by_a_deletion_are_harmless_until_the_recompute(
    cx: &mut TestAppContext,
) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    // Delete left's lines b to e, bytes 2..10. Regions 3 and 4 now lie past left's end.
    focus_at(cx, &o, Side::Left, 2);
    o.view.update(cx, |view, cx| {
        view.editor(Side::Left).update(cx, |state, cx| state.set_selected_range(2..10, cx));
    });
    press(cx, &o, "backspace");
    act(cx, o.window, TestWindowExt::render_frame);
    assert_eq!(texts(cx, &o.view, Side::Left), ("a\n".into(), "a\n".into()));
    assert!(
        !has_copy(cx, &o, RegionIx::new(1), Side::Left)
            && !has_copy(cx, &o, RegionIx::new(3), Side::Left),
        "regions that lag the text offer no copy"
    );
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(
        regions(cx, &o.view),
        [region(Kind2::Unchanged, 0..1, 0..1), region(Kind2::Changed, 1..1, 1..5),]
    );
    copy(cx, &o, RegionIx::new(1), Side::Left);
    assert_eq!(texts(cx, &o.view, Side::Left), (SHRINK_RIGHT.into(), SHRINK_RIGHT.into()));
}

#[gpui_kit::test]
fn navigation_from_a_pin_past_the_end_after_an_undo(cx: &mut TestAppContext) {
    // Typing two lines at the end of left adds region 5; navigation pins it. Undo removes
    // the lines, so the pin's region and caret lie past the text until the recompute.
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    type_at(cx, &o, Side::Left, 10, "f\ng\n");
    wait(cx, DIFF_DEBOUNCE);
    focus_at(cx, &o, Side::Left, 0);
    for _ in 0..3 {
        press(cx, &o, "secondary-down");
    }
    assert_eq!(carets(cx, &o.view), (10, 10), "the added lines' region");
    press(cx, &o, "secondary-z");
    assert_eq!(texts(cx, &o.view, Side::Left), (SHRINK_LEFT.into(), SHRINK_LEFT.into()));
    press(cx, &o, "secondary-up");
    cx.run_until_parked();
    assert_eq!(carets(cx, &o.view), (6, 6), "region 3, the last change before the end");
}

#[gpui_kit::test]
fn navigation_keeps_typing_in_the_pane_it_started_from(cx: &mut TestAppContext) {
    for side in SIDES_OF_TEST {
        let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
        focus_at(cx, &o, side, 0);
        press(cx, &o, "secondary-down");
        assert_eq!(carets(cx, &o.view), (2, 2));
        act(cx, o.window, |window, cx| window.input("z", cx));
        let (typed, other) = match side {
            Side::Left => ("a\nzb\nc\nd\ne\n", SHRINK_RIGHT),
            Side::Right => ("a\nzB\nc\nD\ne\n", SHRINK_LEFT),
        };
        assert_eq!(texts(cx, &o.view, side).0, typed, "{side:?} takes the typing");
        assert_eq!(texts(cx, &o.view, side.other()).0, other);
        press(cx, &o, "secondary-z");
        let original = match side {
            Side::Left => SHRINK_LEFT,
            Side::Right => SHRINK_RIGHT,
        };
        assert_eq!(texts(cx, &o.view, side).0, original, "undo acts on {side:?}");
    }
}

const REVEAL_LINES: usize = 700;

/// A change shorter than the view and taller than half of it, at rows 100-139.
const SHORT_CHANGE: std::ops::Range<usize> = 100..140;

/// A change taller than the view, at rows 200-599.
const TALL_CHANGE: std::ops::Range<usize> = 200..600;

fn two_changes(changed: &str) -> String {
    use std::fmt::Write as _;
    (0..REVEAL_LINES).fold(String::new(), |mut text, n| {
        let prefix =
            if SHORT_CHANGE.contains(&n) || TALL_CHANGE.contains(&n) { changed } else { "l" };
        writeln!(text, "{prefix}{n}").expect("a String takes any write");
        text
    })
}

fn lines_tall(count: usize) -> gpui_kit::Pixels {
    #[expect(clippy::cast_precision_loss, reason = "a few hundred lines")]
    let count = count as f32;
    LINE * count
}

#[gpui_kit::test]
fn navigation_centres_a_change_that_fits_and_tops_one_that_does_not(cx: &mut TestAppContext) {
    let files = Files::new(&two_changes("L"), &two_changes("R"));
    let o = open(cx, &files);
    settle_scroll(cx, o.window);
    let height =
        cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).input_bounds().size.height);
    let short = lines_tall(SHORT_CHANGE.len());
    assert!(short <= height && short * 2. > height, "the short change fits, just");
    assert!(lines_tall(TALL_CHANGE.len()) > height, "the tall change does not fit");
    // Opening goes to the first change: centred, with the room left split above and below.
    let centred = lines_tall(SHORT_CHANGE.start) - (height - short) / 2.;
    assert_eq!(scroll_tops(cx, &o.view), (centred, centred, LINE));

    press(cx, &o, "secondary-down");
    settle_scroll(cx, o.window);
    let top = lines_tall(TALL_CHANGE.start);
    assert_eq!(scroll_tops(cx, &o.view), (top, top, LINE));

    press(cx, &o, "secondary-up");
    settle_scroll(cx, o.window);
    assert_eq!(scroll_tops(cx, &o.view), (centred, centred, LINE));
}

/// Two changes of 5 lines, 5 lines apart, both in view while the first is centred.
const NEAR_CHANGES: [std::ops::Range<usize>; 2] = [100..105, 110..115];

fn near_changes(changed: &str) -> String {
    use std::fmt::Write as _;
    (0..REVEAL_LINES).fold(String::new(), |mut text, n| {
        let prefix = if NEAR_CHANGES.iter().any(|c| c.contains(&n)) { changed } else { "l" };
        writeln!(text, "{prefix}{n}").expect("a String takes any write");
        text
    })
}

#[gpui_kit::test]
fn navigation_to_a_change_in_view_leaves_the_panes_still(cx: &mut TestAppContext) {
    let files = Files::new(&near_changes("L"), &near_changes("R"));
    let o = open(cx, &files);
    settle_scroll(cx, o.window);
    let height =
        cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).input_bounds().size.height);
    let [first, second] = NEAR_CHANGES;
    let centred = lines_tall(first.start) - (height - lines_tall(first.len())) / 2.;
    assert_eq!(scroll_tops(cx, &o.view), (centred, centred, LINE));
    assert!(lines_tall(second.end) <= centred + height, "the second change is in view");

    press(cx, &o, "secondary-down");
    settle_scroll(cx, o.window);
    let left = near_changes("L");
    let second_start: usize = left.split_inclusive('\n').take(second.start).map(str::len).sum();
    assert_eq!(carets(cx, &o.view).0, second_start, "the caret is on the second change");
    assert_eq!(scroll_tops(cx, &o.view), (centred, centred, LINE));
}
