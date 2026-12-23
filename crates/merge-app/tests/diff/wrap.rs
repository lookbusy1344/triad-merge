use super::*;

fn toggle_soft_wrap(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o.window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::ToggleSoftWrap), cx);
    });
    settle_scroll(cx, o.window);
}

#[gpui_kit::test]
fn the_soft_wrap_setting_wraps_both_panes(cx: &mut TestAppContext) {
    let settings = DiffSettings { soft_wrap: true, ..DiffSettings::default() };
    let o = open_set(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)), &settings);
    for side in SIDES_OF_TEST {
        scroll_right(cx, &o, side, SIDEWAYS);
        assert_eq!(pane_left(cx, &o.view, side), px(0.), "{side:?}");
    }
}

#[gpui_kit::test]
fn the_action_turns_soft_wrap_on_and_off_in_both_panes(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)));
    toggle_soft_wrap(cx, &o);
    for side in SIDES_OF_TEST {
        scroll_right(cx, &o, side, SIDEWAYS);
        assert_eq!(pane_left(cx, &o.view, side), px(0.), "{side:?} wrapped");
    }
    toggle_soft_wrap(cx, &o);
    scroll_right(cx, &o, Side::Right, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Right), SIDEWAYS, "unwrapped");
}

/// `side`'s display row of buffer line `line`, and its display row count.
fn display_row(
    cx: &mut TestAppContext,
    view: &Entity<DiffWindow>,
    side: Side,
    line: usize,
) -> (usize, usize) {
    cx.read(|cx| {
        let map = view.read(cx).editor(side).read(cx).display_map();
        (map.buffer_line_to_display_row(line), map.display_row_count())
    })
}

/// The display rows `side`'s buffer line `line` wraps to.
fn wrap_rows(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side, line: usize) -> usize {
    cx.read(|cx| {
        view.read(cx)
            .editor(side)
            .read(cx)
            .display_map()
            .visible_wrap_row_count_for_buffer_line(line)
    })
}

/// A long line on the left against a short one on the right, between equal lines: one
/// changed region whose sides have one line each.
fn long_against_short() -> Files {
    Files::new(&wide_file("a", 400), "a\nshort\nend\n")
}

#[gpui_kit::test]
fn wrapped_panes_stay_level_below_a_long_changed_line(cx: &mut TestAppContext) {
    let settings = DiffSettings { soft_wrap: true, ..DiffSettings::default() };
    let o = open_set(cx, &long_against_short(), &settings);
    settle_scroll(cx, o.window);
    let wrapped = wrap_rows(cx, &o.view, Side::Left, 1);
    assert!(wrapped > 1, "the long line wraps: {wrapped} rows");
    // `end`, line 2 on both sides, sits on the same display row; the right pane takes the
    // long line's extra rows as spacers above it.
    assert_eq!(display_row(cx, &o.view, Side::Right, 2), display_row(cx, &o.view, Side::Left, 2));
    assert_eq!(rows(cx, &o.view, Side::Right).0, [(2, wrapped - 1)]);
    assert_eq!(rows(cx, &o.view, Side::Left).0, []);
}

#[gpui_kit::test]
fn turning_wrap_on_and_off_levels_the_panes_each_time(cx: &mut TestAppContext) {
    let o = open(cx, &long_against_short());
    assert_eq!(rows(cx, &o.view, Side::Right).0, [], "one line each, unwrapped");
    toggle_soft_wrap(cx, &o);
    let wrapped = wrap_rows(cx, &o.view, Side::Left, 1);
    assert!(wrapped > 1, "the long line wraps: {wrapped} rows");
    assert_eq!(rows(cx, &o.view, Side::Right).0, [(2, wrapped - 1)]);
    assert_eq!(display_row(cx, &o.view, Side::Right, 2), display_row(cx, &o.view, Side::Left, 2));
    toggle_soft_wrap(cx, &o);
    assert_eq!(rows(cx, &o.view, Side::Right).0, [], "unwrapped again");
    assert_eq!(display_row(cx, &o.view, Side::Right, 2), (2, 4));
}

/// Equal long lines above the panes' one change, so the rows above it wrap.
const WRAPPED_ABOVE: usize = 30;

#[gpui_kit::test]
fn navigation_reveals_a_change_below_wrapped_lines(cx: &mut TestAppContext) {
    let long = format!("{}\n", "x".repeat(400)).repeat(WRAPPED_ABOVE);
    let files = Files::new(&format!("{long}left\nend\n"), &format!("{long}right\nend\n"));
    let settings = DiffSettings { soft_wrap: true, ..DiffSettings::default() };
    let o = open_set(cx, &files, &settings);
    settle_scroll(cx, o.window);
    assert!(wrap_rows(cx, &o.view, Side::Left, 0) > 1, "the lines above wrap");
    act(cx, o.window, |window, cx| {
        window.click(Tool::NextDifference.id(), cx);
    });
    settle_scroll(cx, o.window);
    let (row, _) = display_row(cx, &o.view, Side::Left, WRAPPED_ABOVE);
    let change_top = LINE * f32::from(u16::try_from(row).expect("a few hundred rows"));
    let view = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).input_bounds().size.height);
    let (left, right, _) = scroll_tops(cx, &o.view);
    assert_eq!(left, right);
    assert!(
        left <= change_top && change_top + LINE <= left + view,
        "the change, rows {change_top:?}.., shows in the pane, {left:?}..{:?}",
        left + view
    );
}

/// Changed lines, enough that the editor wraps them over more than one frame after a resize.
const CHANGED_LINES: usize = 2_000;
/// Frames in which the editor wraps all of them.
const RESIZE_FRAMES: usize = 200;

/// After a resize, the editor wraps the lines off screen over the next frames.
#[gpui_kit::test]
fn a_resize_levels_the_panes_below_lines_off_screen(cx: &mut TestAppContext) {
    let long = "some words to wrap ".repeat(20);
    let side = |changed: &str| format!("{changed}\nequal\n").repeat(CHANGED_LINES);
    let settings = DiffSettings { soft_wrap: true, ..DiffSettings::default() };
    let o = open_set(cx, &Files::new(&side(&long), &side("short")), &settings);
    settle_scroll(cx, o.window);
    let last = CHANGED_LINES * 2 - 1;
    let before = display_row(cx, &o.view, Side::Left, last);
    assert_eq!(display_row(cx, &o.view, Side::Right, last), before);

    let window = gpui_kit::VisualTestContext::from_window(o.window, cx);
    window.simulate_resize(gpui_kit::size(px(700.), px(500.)));
    for _ in 0..RESIZE_FRAMES {
        act(cx, o.window, gpui_kit::test::TestWindowExt::render_frame);
    }

    let after = display_row(cx, &o.view, Side::Left, last);
    assert!(after > before, "narrower panes take more rows: {before:?}, then {after:?}");
    assert_eq!(display_row(cx, &o.view, Side::Right, last), after);
    let wrapped = wrap_rows(cx, &o.view, Side::Left, last - 1);
    assert_eq!(rows(cx, &o.view, Side::Right).0.last(), Some(&(last, wrapped - 1)));
}
