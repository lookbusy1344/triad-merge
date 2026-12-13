use super::*;

/// 10 pt text at 1.5 lines (spec §6.4).
const DIFF_LINE_HEIGHT: f32 = 15.;

#[gpui_kit::test]
fn the_ruler_goes_to_a_marked_region_and_scrolls_elsewhere(cx: &mut TestAppContext) {
    let files = Files::new(&thousand(false), &thousand(true));
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 500.5);
    // Lines l0-l9 take 3 bytes, l10-l99 4 and l100-l499 5: line 500 starts at byte 2390.
    assert_eq!(carets(cx, &o.view), (2390, 2390));
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 100.5);
    let (top, view) = cx.read(|cx| {
        let state = o.view.read(cx).editor(Side::Right).read(cx);
        (-state.scroll_offset().y, f32::from(state.input_bounds().size.height))
    });
    // Line 100 in the middle of the view; the carets stay.
    assert_eq!(top, px(100. * DIFF_LINE_HEIGHT - view / 2.));
    assert_eq!(carets(cx, &o.view).1, 0);
}

#[gpui_kit::test]
fn the_ruler_scrolls_to_a_line_past_folds(cx: &mut TestAppContext) {
    // 100 lines of context round the change at 500: 0..400 and 601..1000 fold.
    let o = open_collapsed(cx, &Files::new(&thousand(false), &thousand(true)), 100);
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 550.5);
    let (top, view) = cx.read(|cx| {
        let state = o.view.read(cx).editor(Side::Right).read(cx);
        (-state.scroll_offset().y, f32::from(state.input_bounds().size.height))
    });
    // A fold row, 400..500, 500, 501..551: line 550 is row 151, in the middle of the view.
    assert_eq!(top, px(151. * DIFF_LINE_HEIGHT - view / 2.));
}

/// Inside the left pane's vertical bar: its thumb is 6 px wide, 4 px in from the pane's edge.
const BAR_FROM_RIGHT: Pixels = px(7.);

/// Click `side`'s pane `from_right` in from its right edge and `from_bottom` up from its foot.
fn click_pane(
    cx: &mut TestAppContext,
    o: &Opened,
    side: Side,
    from_right: Pixels,
    from_bottom: Pixels,
) {
    act(cx, o.window, |window, cx| {
        let pane = window.find(pane_id(side)).bounds().size;
        window.click_at(
            pane_id(side),
            point(pane.width - from_right, pane.height - from_bottom),
            cx,
        );
    });
    settle_scroll(cx, o.window);
}

fn pane_top_and_view(cx: &mut TestAppContext, o: &Opened, side: Side) -> (Pixels, Pixels) {
    cx.read(|cx| {
        let state = o.view.read(cx).editor(side).read(cx);
        (-state.scroll_offset().y, state.input_bounds().size.height)
    })
}

#[gpui_kit::test]
fn the_left_panes_bar_shows_by_default_so_a_click_at_its_foot_scrolls_to_the_end(
    cx: &mut TestAppContext,
) {
    let files = Files::new(&thousand(false), &thousand(false));
    let o = open(cx, &files);
    // The end of the scroll, where the wheel stops.
    act(cx, o.window, |window, cx| {
        window.scroll(pane_id(Side::Left), ScrollDelta::Pixels(point(px(0.), px(-1_000_000.))), cx);
    });
    settle_scroll(cx, o.window);
    let end = pane_top_and_view(cx, &o, Side::Left).0;
    o.view.update(cx, |view, cx| {
        view.editor(Side::Left).update(cx, |state, cx| {
            state.set_scroll_offset(point(Pixels::ZERO, Pixels::ZERO), cx);
        });
    });
    settle_scroll(cx, o.window);
    assert_eq!(pane_top_and_view(cx, &o, Side::Left).0, Pixels::ZERO);
    click_pane(cx, &o, Side::Left, BAR_FROM_RIGHT, px(1.));
    assert_eq!(pane_top_and_view(cx, &o, Side::Left).0, end);
}

#[gpui_kit::test]
fn the_right_panes_vertical_bar_is_its_ruler(cx: &mut TestAppContext) {
    let files = Files::new(&thousand(false), &thousand(false));
    let o = open(cx, &files);
    // Where the right pane's own vertical bar would take a click halfway down; the caret
    // lands in view, so nothing else scrolls.
    let half = pane_top_and_view(cx, &o, Side::Right).1 / 2.;
    click_pane(cx, &o, Side::Right, BAR_FROM_RIGHT, half);
    assert_eq!(pane_top_and_view(cx, &o, Side::Right).0, Pixels::ZERO);
}
