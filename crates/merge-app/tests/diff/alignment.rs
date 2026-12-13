use super::*;

fn char_marks(cx: &mut TestAppContext, o: &Opened, side: Side) -> Vec<Range<usize>> {
    cx.read(|cx| o.view.read(cx).mark_ranges(side, cx))
}

#[gpui_kit::test]
fn the_characters_that_differ_are_marked_in_each_pane(cx: &mut TestAppContext) {
    // "a\n" is 2 bytes and "let " 4, so the name sits at byte 6 and the value at 10.
    let o = open(cx, &Files::new("a\nlet x = 1;\n", "a\nlet y = 2;\n"));
    cx.run_until_parked();
    assert_eq!(char_marks(cx, &o, Side::Left), [6..7, 10..11]);
    assert_eq!(char_marks(cx, &o, Side::Right), [6..7, 10..11]);
}

#[gpui_kit::test]
fn the_marks_follow_an_edit_once_the_regions_are_recomputed(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nlet x = 1;\n", "a\nlet y = 2;\n"));
    cx.run_until_parked();
    type_at(cx, &o, Side::Right, 2, "q");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(char_marks(cx, &o, Side::Left), [6..7, 10..11]);
    assert_eq!(char_marks(cx, &o, Side::Right), [2..3, 7..8, 11..12]);
}

#[gpui_kit::test]
fn unchanged_lines_and_whole_inserted_lines_get_no_marks(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nb\n", "a\nb\nnew line\n"));
    cx.run_until_parked();
    assert_eq!(char_marks(cx, &o, Side::Left), Vec::<Range<usize>>::new());
    assert_eq!(char_marks(cx, &o, Side::Right), Vec::<Range<usize>>::new());
}

#[gpui_kit::test]
fn the_shorter_side_of_a_change_gets_spacer_rows(cx: &mut TestAppContext) {
    // b against x y: left needs one row above c. Each editor has a last, empty line.
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![(2, 1)], 5));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![], 5));
}

#[gpui_kit::test]
fn spacers_follow_the_regions_once_typing_pauses(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    // A line typed before c levels the change: a b q c against a x y c.
    type_at(cx, &o, Side::Left, 4, "q\n");
    wait(cx, JUST_BEFORE);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![(2, 1)], 6), "not yet");
    wait(cx, ONE_MS);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![], 5));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![], 5));
    // Two more lines on the left: the right is now short by two above c.
    type_at(cx, &o, Side::Left, 6, "r\ns\n");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![], 7));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![(3, 2)], 7));
}

#[gpui_kit::test]
fn an_insertion_at_the_end_puts_spacers_after_the_last_line(cx: &mut TestAppContext) {
    // Left "a" has one line and no newline; right has three.
    let files = Files::new("a", "a\nb\nc");
    let o = open(cx, &files);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![(1, 2)], 3));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![], 3));
}
