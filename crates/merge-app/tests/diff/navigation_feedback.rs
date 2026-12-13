use super::*;

/// The framed byte range of the left and right panes. A pane holds one frame at most.
fn frames(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [Option<Range<usize>>; 2] {
    cx.read(|cx| {
        SIDES_OF_TEST.map(|side| {
            let frames = view.read(cx).flash_frames(side, cx);
            assert!(frames.len() <= 1, "{side:?} has frames {frames:?}");
            frames.into_iter().next()
        })
    })
}

fn flashing(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> bool {
    cx.read(|cx| view.read(cx).flashing())
}

/// The frames at the jump and after each `BLINK` that follows.
fn blink_samples(
    cx: &mut TestAppContext,
    view: &Entity<DiffWindow>,
) -> Vec<[Option<Range<usize>>; 2]> {
    let mut seen = vec![frames(cx, view)];
    for _ in 1..BLINK_SAMPLES {
        wait(cx, BLINK);
        seen.push(frames(cx, view));
    }
    seen
}

#[gpui_kit::test]
fn next_difference_blinks_the_region_in_both_panes(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    assert_eq!(frames(cx, &o.view), NO_FRAMES, "no jump yet");
    assert!(!flashing(cx, &o.view));
    press(cx, &o, "secondary-down");
    assert!(flashing(cx, &o.view));
    // Region 1: b\n at left 2..4, B\n at right 2..4.
    let on = [Some(2..4), Some(2..4)];
    assert_eq!(
        blink_samples(cx, &o.view),
        [on.clone(), NO_FRAMES, on.clone(), NO_FRAMES, on, NO_FRAMES]
    );
    assert!(!flashing(cx, &o.view), "the blink ends after 500 ms");
}

#[gpui_kit::test]
fn previous_difference_blinks_the_region_it_reaches(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    wait(cx, BLINK * 5);
    press(cx, &o, "secondary-up");
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
    assert!(flashing(cx, &o.view));
}

/// `side`'s filler runs that carry the edge bar: line, rows, framed.
fn filler_bars(cx: &mut TestAppContext, o: &Opened, side: Side) -> Vec<(usize, usize, bool)> {
    cx.read(|cx| o.view.read(cx).filler_bars(side, cx))
}

#[gpui_kit::test]
fn a_region_empty_on_one_side_blinks_its_filler_rows_there(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    // Region 3: d\n at left 6..8; on the right, one filler row above line 3, e.
    assert_eq!(frames(cx, &o.view), [Some(6..8), None]);
    assert_eq!(filler_bars(cx, &o, Side::Right), [(3, 1, true)]);
    assert_eq!(filler_bars(cx, &o, Side::Left), []);
    wait(cx, BLINK);
    assert_eq!(filler_bars(cx, &o, Side::Right), [], "hidden with the frame");
    wait(cx, BLINK * 4);
    assert!(!flashing(cx, &o.view));
    assert_eq!(filler_bars(cx, &o, Side::Right), [(3, 1, false)], "the bar stays, unframed");
}

#[gpui_kit::test]
fn a_shorter_sides_filler_rows_take_the_bar_without_the_frame(cx: &mut TestAppContext) {
    // b c on the left, B on the right: one filler row on the right above line 2, d.
    let files = Files::new("a\nb\nc\nd\n", "a\nB\nd\n");
    let o = open(cx, &files);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..6), Some(2..4)]);
    assert_eq!(filler_bars(cx, &o, Side::Right), [(2, 1, false)]);
    // A step past the only difference blinks it: the frame goes round B alone.
    press(cx, &o, "secondary-down");
    assert_eq!(frames(cx, &o.view), [Some(2..6), Some(2..4)]);
    assert_eq!(filler_bars(cx, &o, Side::Right), [(2, 1, false)]);
    // Left byte 0 is in a, unchanged: no bar anywhere.
    wait(cx, BLINK * 5);
    focus_at(cx, &o, Side::Left, 0);
    settle_scroll(cx, o.window);
    assert_eq!(filler_bars(cx, &o, Side::Right), []);
}

#[gpui_kit::test]
fn a_second_jump_restarts_the_blink(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    wait(cx, BLINK);
    press(cx, &o, "secondary-down");
    // 500 ms after the first jump, 400 ms after the second: the second's last shown step.
    wait(cx, BLINK * 4);
    assert!(flashing(cx, &o.view), "the first jump's timers are gone");
    assert_eq!(frames(cx, &o.view), [Some(6..8), None]);
    wait(cx, BLINK);
    assert!(!flashing(cx, &o.view));
    assert_eq!(frames(cx, &o.view), NO_FRAMES);
}

#[gpui_kit::test]
fn a_step_from_an_unchanged_region_that_finds_no_difference_does_not_blink(
    cx: &mut TestAppContext,
) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-up");
    assert!(!flashing(cx, &o.view), "nothing before a");
    assert_eq!(frames(cx, &o.view), NO_FRAMES);
    // Left byte 8 starts e, the unchanged region after the last difference.
    focus_at(cx, &o, Side::Left, 8);
    press(cx, &o, "secondary-down");
    assert!(!flashing(cx, &o.view), "nothing after e");
    assert_eq!(frames(cx, &o.view), NO_FRAMES);
}

#[gpui_kit::test]
fn a_step_past_the_last_difference_blinks_the_current_one(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    wait(cx, BLINK * 5);
    press(cx, &o, "secondary-down");
    assert!(flashing(cx, &o.view));
    assert_eq!(frames(cx, &o.view), [Some(6..8), None]);
    assert_eq!(carets(cx, &o.view), (6, 6), "the carets stay on it");
}

#[gpui_kit::test]
fn with_one_difference_both_steps_blink_it(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nB\nc\n");
    // The window opens with both carets on the difference.
    let o = open(cx, &files);
    press(cx, &o, "secondary-down");
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
    wait(cx, BLINK * 5);
    assert!(!flashing(cx, &o.view));
    press(cx, &o, "secondary-up");
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
}

#[gpui_kit::test]
fn the_toolbars_next_button_blinks_the_region(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    act(cx, o.window, |window, cx| {
        window.click(Tool::NextDifference.id(), cx);
    });
    assert!(flashing(cx, &o.view));
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
}

#[gpui_kit::test]
fn a_ruler_mark_blinks_its_region(cx: &mut TestAppContext) {
    let files = Files::new(&thousand(false), &thousand(true));
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 500.5);
    assert!(flashing(cx, &o.view));
    // Line 500 starts at byte 2390: l500\n on the left, X\n on the right.
    assert_eq!(frames(cx, &o.view), [Some(2390..2395), Some(2390..2392)]);
}

#[gpui_kit::test]
fn the_current_difference_takes_an_edge_bar_in_both_panes(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    // The window opens with both carets on the first difference: b\n and B\n at 2..4.
    let o = open(cx, &files);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..4), Some(2..4)]);
    // Left byte 0 is in a, unchanged: no bar.
    focus_at(cx, &o, Side::Left, 0);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), NO_FRAMES);
    // Left byte 6 is in d, which the right deletes: the right pane has no lines for it.
    focus_at(cx, &o, Side::Left, 6);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), [Some(6..8), None]);
    // The right's filler row for d, above line 3, takes the bar instead.
    assert_eq!(filler_bars(cx, &o, Side::Right), [(3, 1, false)]);
}

#[gpui_kit::test]
fn the_edge_bar_follows_the_focused_panes_caret(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 6);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), [Some(6..8), None]);
    // Right byte 2 starts B, the first difference; the left caret stays in d.
    focus_at(cx, &o, Side::Right, 2);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..4), Some(2..4)]);
}

#[gpui_kit::test]
fn the_edge_bar_blinks_with_the_frame_and_stays_after(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    let on = [Some(2..4), Some(2..4)];
    let mut seen = vec![edge_bars(cx, &o.view)];
    for _ in 1..BLINK_SAMPLES {
        wait(cx, BLINK);
        seen.push(edge_bars(cx, &o.view));
    }
    // Shown while the frame shows, then at rest once the frame has gone.
    assert_eq!(seen, [on.clone(), NO_FRAMES, on.clone(), NO_FRAMES, on.clone(), on]);
}
