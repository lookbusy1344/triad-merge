use super::*;

/// `m1 m2` moves below `a b c`, among new lines `n` and `o`. Regions: 0 the deletion of
/// `m1 m2`, 1 `a b c`, 2 the insertion of `n m1 m2 o`. Left lines start at 0 3 6 8 10 12,
/// right lines at 0 2 4 6 8 11 14 16.
const MOVED_LEFT: &str = "m1\nm2\na\nb\nc\n";

const MOVED_RIGHT: &str = "a\nb\nc\nn\nm1\nm2\no\n";

fn click_gutter_mark(cx: &mut TestAppContext, o: &Opened, side: Side, line: usize) {
    o.view.update(cx, |view, cx| {
        view.editor(side).update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::GutterMarkClick {
                line,
                column: gpui_kit::base::input::GutterMarkColumn::Inner,
            });
        });
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_moved_block_has_its_own_band_at_each_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    let bands = |cx: &mut TestAppContext, side| cx.read(|cx| o.view.read(cx).band_ranges(side, cx));
    assert_eq!(bands(cx, Side::Left), [0..6]);
    assert_eq!(bands(cx, Side::Right), [6..8, 8..14, 14..16]);
}

#[gpui_kit::test]
fn a_click_on_a_move_mark_goes_to_the_other_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    focus_at(cx, &o, Side::Left, 0);
    click_gutter_mark(cx, &o, Side::Left, 1);
    assert_eq!(carets(cx, &o.view), (12, 8), "the left caret at region 2, the right on m1");
    click_gutter_mark(cx, &o, Side::Right, 4);
    assert_eq!(carets(cx, &o.view), (0, 0), "back at the start of region 0");
    act(cx, o.window, |window, cx| window.input("z", cx));
    assert_eq!(texts(cx, &o.view, Side::Left).0, format!("z{MOVED_LEFT}"), "the focus follows");
    assert_eq!(texts(cx, &o.view, Side::Right).0, MOVED_RIGHT);
}

#[gpui_kit::test]
fn a_click_beside_lines_no_move_holds_does_nothing(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    focus_at(cx, &o, Side::Right, 6);
    click_gutter_mark(cx, &o, Side::Right, 3);
    click_gutter_mark(cx, &o, Side::Right, 6);
    click_gutter_mark(cx, &o, Side::Left, 2);
    assert_eq!(carets(cx, &o.view), (0, 6));
}

/// The pill over `side`'s end of the move from region 0, if it shows.
fn move_pill(cx: &mut TestAppContext, o: &Opened, side: Side) -> Option<gpui_kit::Bounds<Pixels>> {
    let mut bounds = None;
    act(cx, o.window, |window, _| {
        bounds = window.try_find(move_pill_id(side, RegionIx::new(0))).map(|pill| pill.bounds());
    });
    bounds
}

#[gpui_kit::test]
fn each_end_of_a_move_shows_a_pill_naming_the_other_ends_line(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    assert_eq!(
        named(cx, o.window, move_pill_id(Side::Left, RegionIx::new(0))),
        (Some(Role::Button), Some("Moved block: go to its other end, right line 5".to_owned()))
    );
    assert_eq!(
        named(cx, o.window, move_pill_id(Side::Right, RegionIx::new(0))),
        (Some(Role::Button), Some("Moved block: go to its other end, left line 1".to_owned()))
    );
}

#[gpui_kit::test]
fn a_move_pill_sits_on_its_blocks_first_row_against_the_panes_right_edge(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    let left = move_pill(cx, &o, Side::Left).expect("the left pill shows");
    let right = move_pill(cx, &o, Side::Right).expect("the right pill shows");
    // Region 0 starts on row 0. Region 2 starts on row 5, below right's two spacer rows and
    // `a b c`; `m1` is right line 4, on row 6.
    assert_eq!(left.top(), copy_top(cx, &o, RegionIx::new(0), Side::Right));
    assert_eq!(right.top(), copy_top(cx, &o, RegionIx::new(2), Side::Right) + LINE);
    assert_eq!(left.size.height, LINE);
    let edge = |cx: &mut TestAppContext, side| {
        cx.read(|cx| o.view.read(cx).editor(side).read(cx).input_bounds().right())
    };
    assert_eq!(left.right(), edge(cx, Side::Left) - gpui_kit::px(16.));
    assert_eq!(right.right(), edge(cx, Side::Right) - gpui_kit::px(16.));
}

#[gpui_kit::test]
fn a_click_on_a_move_pill_goes_to_the_other_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    act(cx, o.window, |window, cx| window.click(move_pill_id(Side::Left, RegionIx::new(0)), cx));
    assert_eq!(carets(cx, &o.view), (12, 8), "the left caret at region 2, the right on m1");
    act(cx, o.window, |window, cx| window.click(move_pill_id(Side::Right, RegionIx::new(0)), cx));
    assert_eq!(carets(cx, &o.view), (0, 0), "back at the start of region 0");
}

#[gpui_kit::test]
fn move_pills_hide_while_the_regions_lag_the_text_and_return_after(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    type_at(cx, &o, Side::Left, MOVED_LEFT.len(), "x");
    act(cx, o.window, TestWindowExt::render_frame);
    assert_eq!(move_pill(cx, &o, Side::Left), None);
    assert_eq!(move_pill(cx, &o, Side::Right), None);
    wait(cx, DIFF_DEBOUNCE);
    act(cx, o.window, TestWindowExt::render_frame);
    assert!(move_pill(cx, &o, Side::Left).is_some(), "an edit outside the block keeps the move");
}

#[gpui_kit::test]
fn a_move_pill_scrolled_out_of_view_hides(cx: &mut TestAppContext) {
    // 200 lines after the block push its other end below the window.
    let tail = numbered(0);
    let o = open(cx, &Files::new(&format!("m1\nm2\n{tail}"), &format!("{tail}m1\nm2\n")));
    assert!(move_pill(cx, &o, Side::Left).is_some());
    assert_eq!(move_pill(cx, &o, Side::Right), None);
}

#[gpui_kit::test]
fn the_move_key_goes_from_the_caret_to_the_other_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    // Left byte 4 is inside `m2`.
    focus_at(cx, &o, Side::Left, 4);
    press(cx, &o, "secondary-shift-m");
    assert_eq!(carets(cx, &o.view), (12, 8), "the left caret at region 2, the right on m1");
    // The focus is now right; move its caret into `m1`, right byte 9.
    o.view.update(cx, |view, cx| {
        view.editor(Side::Right).update(cx, |state, cx| state.set_selected_range(9..9, cx));
    });
    press(cx, &o, "secondary-shift-m");
    assert_eq!(carets(cx, &o.view), (0, 0), "back at the start of region 0");
}

#[gpui_kit::test]
fn the_move_key_does_nothing_off_a_moved_block(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    // Right byte 6 starts `n`, new but not moved.
    focus_at(cx, &o, Side::Right, 6);
    press(cx, &o, "secondary-shift-m");
    assert_eq!(carets(cx, &o.view), (0, 6));
}

#[gpui_kit::test]
fn a_move_mark_does_nothing_while_the_regions_lag_the_text(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    type_at(cx, &o, Side::Right, 0, "z\n");
    focus_at(cx, &o, Side::Right, 0);
    click_gutter_mark(cx, &o, Side::Left, 0);
    assert_eq!(carets(cx, &o.view), (0, 0));
}
