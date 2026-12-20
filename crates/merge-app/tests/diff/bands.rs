//! The bands a recompute paints as it lands (spec §5). The editor keeps the bands that its
//! edits moved, and takes only the span that differs.

use super::*;

use gpui_kit::Hsla;

/// Typed: `jj-core`'s regex dependencies add `PartialEq<Span>` impls for `Range`.
const NO_RANGES: [Range<usize>; 0] = [];

fn bands(cx: &mut TestAppContext, o: &Opened, side: Side) -> Vec<Range<usize>> {
    cx.read(|cx| o.view.read(cx).band_ranges(side, cx))
}

fn band_at(cx: &mut TestAppContext, o: &Opened, side: Side, line: usize) -> Option<Hsla> {
    cx.read(|cx| o.view.read(cx).band_at(side, line, cx))
}

/// Let the recompute of the last edit wait out its debounce and land.
fn land(cx: &mut TestAppContext) {
    wait(cx, DIFF_DEBOUNCE);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_change_typed_between_two_others_gets_its_own_band(cx: &mut TestAppContext) {
    // Left lines start at a 0, B 2, c 4, d 6, e 8, F 10, g 12. Right is the same.
    let o = open(cx, &Files::new("a\nB\nc\nd\ne\nF\ng\n", "a\nb\nc\nd\ne\nf\ng\n"));
    assert_eq!(bands(cx, &o, Side::Left), [2..4, 10..12]);
    type_at(cx, &o, Side::Left, 6, "X");
    assert_eq!(bands(cx, &o, Side::Left), [2..4, 11..13], "the edit moves the bands after it");
    land(cx);
    // Left: B 2..4, Xd 6..9, F 11..13. Right: b 2..4, d 6..8, f 10..12.
    assert_eq!(bands(cx, &o, Side::Left), [2..4, 6..9, 11..13]);
    assert_eq!(bands(cx, &o, Side::Right), [2..4, 6..8, 10..12]);
}

#[gpui_kit::test]
fn a_changed_line_deleted_whole_leaves_the_band_of_the_next(cx: &mut TestAppContext) {
    // Left lines start at a 0, B 2, c 4, D 6, e 8. B and D are deletions.
    let o = open(cx, &Files::new("a\nB\nc\nD\ne\n", "a\nc\ne\n"));
    assert_eq!(bands(cx, &o, Side::Left), [2..4, 6..8]);
    focus_at(cx, &o, Side::Left, 0);
    o.view.update(cx, |view, cx| {
        view.editor(Side::Left).update(cx, |state, cx| state.set_selected_range(2..4, cx));
    });
    press(cx, &o, "backspace");
    land(cx);
    // Left "a\nc\nD\ne\n": D 4..6.
    assert_eq!(bands(cx, &o, Side::Left), [4..6]);
    assert_eq!(bands(cx, &o, Side::Right), NO_RANGES);
    type_at(cx, &o, Side::Right, 0, "Q\n");
    land(cx);
    assert_eq!(bands(cx, &o, Side::Left), [4..6]);
    assert_eq!(bands(cx, &o, Side::Right), [0..2]);
}

#[gpui_kit::test]
fn a_move_that_an_edit_completes_takes_the_move_tone_at_both_ends(cx: &mut TestAppContext) {
    // Right "a\nb\nc\nn\nm2\no\n" lacks m1. Typing it at m2, byte 8, gives
    // "a\nb\nc\nn\nm1\nm2\no\n": m1 m2 move from left lines 0..2 to right lines 4..6.
    let o = open(cx, &Files::new("m1\nm2\na\nb\nc\n", "a\nb\nc\nn\nm2\no\n"));
    type_at(cx, &o, Side::Right, 8, "m1\n");
    land(cx);
    // Left: m1 m2 at 0..6. Right: n 6..8, m1 m2 8..14, o 14..16.
    assert_eq!(bands(cx, &o, Side::Left), [0..6]);
    assert_eq!(bands(cx, &o, Side::Right), [6..8, 8..14, 14..16]);
    let moved = band_at(cx, &o, Side::Left, 0).expect("m1 has a band");
    assert_eq!(band_at(cx, &o, Side::Right, 4), Some(moved), "m1 on the right");
    assert_eq!(band_at(cx, &o, Side::Right, 5), Some(moved), "m2 on the right");
    let added = band_at(cx, &o, Side::Right, 3).expect("n has a band");
    assert_ne!(added, moved, "n is no part of the move");
    assert_eq!(band_at(cx, &o, Side::Right, 6), Some(added), "o is no part of the move");
}
