use super::*;

#[test]
fn line_count_counts_an_unterminated_last_line() {
    assert_eq!(doc("", "", "").line_count(), 0);
    assert_eq!(doc("a\n", "a\n", "a\n").line_count(), 1);
    assert_eq!(doc("a\nb", "a\nb", "a\nb").line_count(), 2);
    assert_eq!(doc("a\n\n", "a\n\n", "a\n\n").line_count(), 2);
}

#[test]
fn a_position_past_the_end_is_in_no_region() {
    // Result "a\nB\n": region 0 holds bytes 0..2, region 1 holds 2..4.
    let d = doc("a\nb\n", "a\nB\n", "a\nb\n");
    let at = |offset| d.region_at(ByteOffset::new(offset)).map(RegionIx::get);
    assert_eq!([0, 1, 2, 3, 4, 5].map(at), [Some(0), Some(0), Some(1), Some(1), Some(1), None]);
}

#[test]
fn a_region_starts_after_the_bytes_of_those_before_it() {
    let d = doc("a\nb\n", "a\nB\n", "a\nb\n");
    assert_eq!(d.regions().len(), 2);
    assert_eq!(d.region_start(RegionIx::new(0)), ByteOffset::new(0));
    assert_eq!(d.region_start(RegionIx::new(1)), ByteOffset::new(2));
}

#[test]
fn byte_of_line_gives_line_starts_and_the_end() {
    let d = doc("a\nbc\n", "a\nbc\n", "a\nbc\n");
    assert_eq!([0, 1, 2].map(|line| d.byte_of_line(Line::new(line)).get()), [0, 2, 5]);
}

#[test]
fn a_duplicate_holds_while_both_copies_take_their_sides_text() {
    // Result: `a b c` (lines 0–2), right's `m1 m2` (3–4), `d e` (5–6), left's `m1 m2`
    // (7–8). Regions: 0 both delete, 1 `a b c`, 2 right's copy, 3 `d e`, 4 left's copy.
    let mut d =
        doc("m1\nm2\na\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\nm1\nm2\n", "a\nb\nc\nm1\nm2\nd\ne\n");
    assert_eq!(d.duplicates(), [Duplicate { left: 5..7, right: 3..5 }]);
    let held = |d: &MergeDocument| d.held_duplicates().collect::<Vec<[Range<usize>; 2]>>();
    assert_eq!(held(&d), [[7..9, 3..5]]);
    let right_copy = RegionIx::new(2);
    d.apply(Command::Pick { region: right_copy, sources: vec![R] }).expect("picks");
    assert_eq!(held(&d), [[7..9, 3..5]], "picking right alone keeps right's text");
    d.apply(Command::Pick { region: right_copy, sources: vec![B] }).expect("picks");
    assert_eq!(held(&d), Vec::<[Range<usize>; 2]>::new(), "base drops right's copy");
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(held(&d), [[7..9, 3..5]]);
    let left_copy = d.region_bytes(RegionIx::new(4));
    d.apply(Command::Edit(EditBatch(vec![patch(left_copy.start..left_copy.start, "x")])))
        .expect("edits");
    assert_eq!(held(&d), Vec::<[Range<usize>; 2]>::new(), "an edit of left's copy ends it");
    assert_eq!(d.duplicates(), [Duplicate { left: 5..7, right: 3..5 }], "found at load");
}

#[test]
fn a_copy_partway_into_its_region_maps_to_its_own_result_lines() {
    // Left inserts `n x1 x2` after `a` (result lines 1–3); right inserts `x1 x2` before
    // `e` (result lines 7–8). Left's copy is its lines 2–3, result lines 2–3.
    let d = doc("a\nb\nc\nd\ne\n", "a\nn\nx1\nx2\nb\nc\nd\ne\n", "a\nb\nc\nd\nx1\nx2\ne\n");
    assert_eq!(d.held_duplicates().collect::<Vec<_>>(), [[2..4, 7..9]]);
}

#[test]
fn moves_found_at_load_outlive_an_edit_that_joins_regions() {
    let mut d = doc("m1\nm2\na\nb\nc\n", "a\nb\nc\nm1\nm2\n", "m1\nm2\na\nb\nc\n");
    let left_move = SideMove { side: LEFT, base: 0..2, lines: 3..5 };
    assert_eq!(d.moves(), std::slice::from_ref(&left_move));
    assert_eq!(d.regions().len(), 3);
    let whole = 0..d.text().len();
    d.apply(Command::Edit(EditBatch(vec![patch(whole, "x\n")]))).expect("applies");
    // Left's deletion holds no bytes and stays; the edit joins `a b c` and the insertion.
    assert_eq!(d.regions().len(), 2);
    assert_eq!(d.moves(), [left_move]);
}

#[test]
fn the_text_slice_holds_the_result_pane_text() {
    let mut d = conflict();
    d.apply(Command::Pick { region: RegionIx::new(1), sources: vec![L] }).expect("picks");
    let slice = d.text_slice();
    assert_eq!(slice.len_bytes(), 6);
    assert_eq!(slice.to_string(), "a\nL\nc\n");
}

#[test]
fn blocks_give_each_source_its_bytes_in_pick_order() {
    let mut d = conflict();
    assert_eq!(d.blocks(RegionIx::new(1)), [(L, 2..4), (R, 4..6)]);
    assert_eq!(d.blocks(RegionIx::new(0)), []);
    d.apply(pick(1, &[R, B, L])).expect("right, base, left");
    assert_eq!(d.blocks(RegionIx::new(1)), [(R, 2..4), (B, 4..6), (L, 6..8)]);
    d.apply(pick(1, &[])).expect("nothing");
    assert_eq!(d.blocks(RegionIx::new(1)), []);
}

#[test]
fn a_joining_newline_belongs_to_the_block_before_it() {
    let mut d = doc("a\nb", "a\nL", "a\nR");
    assert_eq!(d.blocks(RegionIx::new(1)), [(L, 2..4), (R, 4..5)]);
    d.apply(pick(1, &[R, L])).expect("right, left");
    assert_eq!(d.text(), "a\nR\nL");
    assert_eq!(d.blocks(RegionIx::new(1)), [(R, 2..4), (L, 4..5)]);
}

#[test]
fn blocks_skip_sources_without_text() {
    let d = doc("a\nb\nc\n", "a\nc\n", "a\nR\nc\n");
    assert_eq!(d.blocks(RegionIx::new(1)), [(R, 2..4)]);
}

#[test]
fn edited_and_automatic_regions_have_no_blocks() {
    let mut d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
    assert_eq!(d.blocks(RegionIx::new(0)), []);
    d.apply(pick(2, &[R])).expect("right");
    assert_eq!(d.blocks(RegionIx::new(2)), [(R, 4..6)]);
    let mut c = conflict();
    c.apply(Command::Edit(EditBatch(vec![patch(3..3, "x")]))).expect("type");
    assert_eq!(c.resolutions()[1], Resolution::Edited);
    assert_eq!(c.blocks(RegionIx::new(1)), []);
}

#[test]
fn region_at_byte_skips_empty_regions_and_ends_on_the_last() {
    let mut d = conflict();
    let at = |d: &MergeDocument, offsets: &[usize]| -> Vec<usize> {
        offsets.iter().map(|&o| d.region_at_byte(ByteOffset::new(o)).get()).collect()
    };
    assert_eq!(at(&d, &[0, 1, 2, 5, 6, 7, 8]), [0, 0, 1, 1, 2, 2, 2]);
    d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
    assert_eq!(at(&d, &[0, 1, 2, 3, 4]), [0, 0, 2, 2, 2]);
}

#[test]
#[should_panic(expected = "byte 9 is past the end of the result (8 bytes)")]
fn region_at_byte_past_the_end_panics() {
    let _ = conflict().region_at_byte(ByteOffset::new(UNRESOLVED_END + 3));
}

#[test]
fn line_of_byte_counts_only_lf() {
    let d = doc("a\rb\nc\n", "a\rb\nc\n", "a\rb\nc\n");
    let lines: Vec<usize> = (0..=6).map(|o| d.line_of_byte(ByteOffset::new(o)).get()).collect();
    assert_eq!(lines, [0, 0, 0, 0, 1, 1, 2]);
}

#[test]
fn typed_ending_comes_from_base() {
    assert_eq!(doc("a\r\n", "a\n", "a\n").typed_ending(), LineEnding::CrLf);
    assert_eq!(doc("", "a\r\n", "b\r\n").typed_ending(), LineEnding::CrLf);
    assert_eq!(doc("a", "b", "c").typed_ending(), LineEnding::Lf);
}

/// Every region's [`MergeDocument::region_lines`], as plain line numbers.
fn region_lines_of(d: &MergeDocument) -> Vec<Range<usize>> {
    d.region_ixs()
        .map(|r| {
            let lines = d.region_lines(r);
            lines.start.get()..lines.end.get()
        })
        .collect()
}

/// The lines of each region by looking up its bytes in the text: the oracle for
/// [`MergeDocument::region_lines`].
fn region_lines_by_lookup(d: &MergeDocument) -> Vec<Range<usize>> {
    d.region_ixs()
        .map(|r| {
            let bytes = d.region_bytes(r);
            let line_of = |byte: usize| d.line_of_byte(ByteOffset::new(byte)).get();
            let start = line_of(bytes.start);
            if bytes.is_empty() { start..start } else { start..line_of(bytes.end - 1) + 1 }
        })
        .collect()
}

#[test]
fn region_lines_follow_picks_clears_and_undo() {
    let mut d = conflict();
    // `a\n`, then `L\nR\n` unresolved, then `c\n`.
    assert_eq!(region_lines_of(&d), [0..1, 1..3, 3..4]);
    d.apply(pick(1, &[L])).expect("picks");
    assert_eq!(region_lines_of(&d), [0..1, 1..2, 2..3]);
    d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clears");
    // An empty region has no lines, at the line it would start on.
    assert_eq!(region_lines_of(&d), [0..1, 1..1, 1..2]);
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(region_lines_of(&d), [0..1, 1..2, 2..3]);
    d.apply(Command::Redo).expect("redoes");
    assert_eq!(region_lines_of(&d), [0..1, 1..1, 1..2]);
}

#[test]
fn region_lines_follow_edits() {
    let mut d = conflict();
    // `a\n` becomes `a\nx\n`: region 0 gains a line and the rest move down one.
    d.apply(edit(&[(1..1, "\nx")])).expect("edits");
    assert_eq!(region_lines_of(&d), [0..2, 2..4, 4..5]);
    // Deleting `c`'s newline leaves an unterminated last line, which counts.
    let end = text_of(&d).len();
    d.apply(edit(&[(end - 1..end, "")])).expect("edits");
    assert_eq!(text_of(&d), "a\nx\nL\nR\nc");
    assert_eq!(region_lines_of(&d), [0..2, 2..4, 4..5]);
    // `a\nx\nL\n` becomes `z`: regions 0 and 1 merge into `zR\n`, on line 0.
    d.apply(edit(&[(0..6, "z")])).expect("edits");
    assert_eq!(text_of(&d), "zR\nc");
    assert_eq!(region_lines_of(&d), [0..1, 1..2]);
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(region_lines_of(&d), [0..2, 2..4, 4..5]);
}

#[test]
fn region_lines_match_a_lookup_of_their_bytes_through_every_command() {
    const LINES: usize = 4000;
    const SEED: u64 = 7;
    let t = crate::testing::generate(LINES, SEED);
    let mut d = doc(&t.base, &t.left, &t.right);
    let check = |d: &MergeDocument, step: &str| {
        assert_eq!(region_lines_of(d), region_lines_by_lookup(d), "after {step}");
    };
    check(&d, "loading");
    let conflicts: Vec<usize> =
        d.region_ixs().filter(|&r| d.region(r).kind == Kind::Conflict).map(RegionIx::get).collect();
    assert!(conflicts.len() >= 2, "the seed gives conflicts to pick");
    d.apply(pick(conflicts[0], &[L, R])).expect("picks");
    check(&d, "a pick of two sources");
    d.apply(Command::Clear { region: RegionIx::new(conflicts[1]) }).expect("clears");
    check(&d, "a clear");
    // Typing a newline inside a line, a deletion across several regions, and an
    // insertion at the very end.
    d.apply(edit(&[(5..5, "\n")])).expect("edits");
    check(&d, "a newline mid-line");
    let len = text_of(&d).len();
    d.apply(edit(&[(len / 3..2 * len / 3, "joined\n")])).expect("edits");
    check(&d, "a deletion across regions");
    let len = text_of(&d).len();
    d.apply(edit(&[(len..len, "tail")])).expect("edits");
    check(&d, "an insertion at the end");
    // One batch: the first patch joins the regions of a span into one, so the second
    // patch's region, further on, moves down the region list.
    let len = text_of(&d).len();
    let (cut, typed) = (len / 6..len / 4, 3 * len / 4);
    d.apply(edit(&[(cut, ""), (typed..typed, "\n\n")])).expect("edits");
    check(&d, "a batch that joins regions before another patch");
    d.apply(Command::PickAll { scope: PickScope::Unresolved, sources: vec![R] })
        .expect("picks all");
    check(&d, "a pick of every unresolved conflict");
    for step in ["undo 1", "undo 2", "undo 3", "undo 4", "undo 5"] {
        d.apply(Command::Undo).expect("undoes");
        check(&d, step);
    }
    d.apply(Command::Redo).expect("redoes");
    check(&d, "redo");
    let len = text_of(&d).len();
    d.apply(edit(&[(0..len, "")])).expect("edits");
    check(&d, "deleting everything");
}
