use super::*;

/// Lines the left has above the right's first line, so the right starts with spacers.
const LEFT_ONLY: usize = 3;

#[gpui_kit::test]
fn scrolling_one_pane_scrolls_the_other_to_the_same_row(cx: &mut TestAppContext) {
    let files = Files::new(&numbered(0), &numbered(LEFT_ONLY));
    let o = open(cx, &files);
    let (_, _, line) = scroll_tops(cx, &o.view);
    wheel(cx, &o, Side::Left, line * 10.);
    assert_eq!(scroll_tops(cx, &o.view), (line * 10., line * 10., line));
    wheel(cx, &o, Side::Right, line * 4.);
    assert_eq!(scroll_tops(cx, &o.view), (line * 14., line * 14., line));
    // Back up past the top: both stop at 0.
    wheel(cx, &o, Side::Right, line * -100.);
    assert_eq!(scroll_tops(cx, &o.view).0, gpui_kit::px(0.));
    assert_eq!(scroll_tops(cx, &o.view).1, gpui_kit::px(0.));
}

#[gpui_kit::test]
fn a_caret_that_scrolls_its_pane_scrolls_the_other(cx: &mut TestAppContext) {
    let files = Files::new(&numbered(0), &numbered(LEFT_ONLY));
    let o = open(cx, &files);
    // The right's last line, then one step left so the editor scrolls to the caret.
    let end = numbered(LEFT_ONLY).len();
    focus_at(cx, &o, Side::Right, end);
    press(cx, &o, "left");
    settle_scroll(cx, o.window);
    let (left, right, _) = scroll_tops(cx, &o.view);
    assert_ne!(right, gpui_kit::px(0.), "the right scrolled to its caret");
    assert_eq!(left, right);
}

fn toggle_scroll_sync(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o.window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::ToggleScrollSync), cx);
    });
    settle_scroll(cx, o.window);
}

#[gpui_kit::test]
fn the_scroll_sync_toggle_leaves_the_diff_panes_scrolling_together(cx: &mut TestAppContext) {
    let o = open_set(cx, &Files::new(&numbered(0), &numbered(LEFT_ONLY)), &DiffSettings::default());
    // Spacer rows face each other only while the panes share a top (spec §5).
    toggle_scroll_sync(cx, &o);
    wheel(cx, &o, Side::Left, LINE * 10.);
    assert_eq!(scroll_tops(cx, &o.view), (LINE * 10., LINE * 10., LINE));
    toggle_scroll_sync(cx, &o);
    wheel(cx, &o, Side::Right, LINE * 4.);
    assert_eq!(scroll_tops(cx, &o.view), (LINE * 14., LINE * 14., LINE));
}

#[gpui_kit::test]
fn the_panes_scroll_sideways_by_default(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)));
    scroll_right(cx, &o, Side::Left, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Left), SIDEWAYS);
}

#[gpui_kit::test]
fn scrolling_one_pane_sideways_moves_the_other(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)));
    scroll_right(cx, &o, Side::Left, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Right), SIDEWAYS);
    scroll_right(cx, &o, Side::Right, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Left), SIDEWAYS * 2.);
}

#[gpui_kit::test]
fn a_pane_held_at_its_end_does_not_pull_the_other_back(cx: &mut TestAppContext) {
    // The right side is a quarter as wide: it stops well short of the left's end.
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 100)));
    scroll_right(cx, &o, Side::Left, FAR);
    let left = pane_left(cx, &o.view, Side::Left);
    let right = pane_left(cx, &o.view, Side::Right);
    assert!(right < left, "the right stops first: {right:?} < {left:?}");
    settle_scroll(cx, o.window);
    assert_eq!(
        (pane_left(cx, &o.view, Side::Left), pane_left(cx, &o.view, Side::Right)),
        (left, right)
    );
}

/// A file `SCROLL_LINES` long whose first line is `width` characters wide.
fn wide_and_tall(width: usize) -> String {
    format!("{}\n{}", "x".repeat(width), numbered(1))
}

/// How far `side`'s pane is scrolled right and down.
fn pane_offset(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> (Pixels, Pixels) {
    cx.read(|cx| {
        let offset = view.read(cx).editor(side).read(cx).scroll_offset();
        (-offset.x, -offset.y)
    })
}

#[gpui_kit::test]
fn a_diagonal_scroll_moves_the_other_pane_both_ways(cx: &mut TestAppContext) {
    // A trackpad swipe sideways drifts down a little, and one down drifts sideways.
    let down = LINE * 10.;
    let half = SIDEWAYS / 2.;
    for side in SIDES_OF_TEST {
        let o = open(cx, &Files::new(&wide_and_tall(400), &wide_and_tall(400)));
        // Off the left edge, which holds a move as steep as this one.
        scroll_right(cx, &o, side, half);
        act(cx, o.window, |window, cx| {
            window.scroll(pane_id(side), ScrollDelta::Pixels(point(-half, -down)), cx);
        });
        settle_scroll(cx, o.window);
        assert_eq!(pane_offset(cx, &o.view, side), (SIDEWAYS, down), "{side:?} itself");
        assert_eq!(pane_offset(cx, &o.view, side.other()), (SIDEWAYS, down), "from {side:?}");
    }
}

/// Packets in one gesture, each 5 px right: 50 px, past what leaves the left edge.
const DRIFTING_PACKETS: u8 = 10;

#[gpui_kit::test]
fn a_vertical_scroll_that_drifts_leaves_the_diff_panes_at_the_left_edge(cx: &mut TestAppContext) {
    for side in SIDES_OF_TEST {
        let o = open(cx, &Files::new(&wide_and_tall(400), &wide_and_tall(400)));
        for _ in 0..DRIFTING_PACKETS {
            act(cx, o.window, |window, cx| {
                window.scroll(pane_id(side), ScrollDelta::Pixels(point(px(-5.), -LINE)), cx);
            });
            settle_scroll(cx, o.window);
        }
        let down = LINE * f32::from(DRIFTING_PACKETS);
        assert_eq!(pane_offset(cx, &o.view, side), (px(0.), down), "{side:?} itself");
        assert_eq!(pane_offset(cx, &o.view, side.other()), (px(0.), down), "from {side:?}");
    }
}

#[gpui_kit::test]
fn a_vertical_scroll_that_drifts_leaves_the_unified_pane_at_the_left_edge(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_and_tall(400), &wide_and_tall(400)));
    toggle_unified(cx, &o);
    settle_scroll(cx, o.window);
    for _ in 0..DRIFTING_PACKETS {
        act(cx, o.window, |window, cx| {
            let drift = ScrollDelta::Pixels(point(px(-5.), -LINE));
            window.scroll(merge_app::diff_window::UNIFIED_PANE_ID, drift, cx);
        });
        settle_scroll(cx, o.window);
    }
    let offset = cx.read(|cx| {
        o.view.read(cx).unified_editor().expect("the unified pane shows").read(cx).scroll_offset()
    });
    assert_eq!((-offset.x, -offset.y), (px(0.), LINE * f32::from(DRIFTING_PACKETS)));
}

#[gpui_kit::test]
fn the_scroll_sync_toggle_leaves_the_diff_panes_scrolling_sideways_together(
    cx: &mut TestAppContext,
) {
    let o = open_set(
        cx,
        &Files::new(&wide_file("a", 400), &wide_file("b", 400)),
        &DiffSettings::default(),
    );
    toggle_scroll_sync(cx, &o);
    scroll_right(cx, &o, Side::Left, SIDEWAYS);
    assert_eq!(
        (pane_left(cx, &o.view, Side::Left), pane_left(cx, &o.view, Side::Right)),
        (SIDEWAYS, SIDEWAYS)
    );
}
