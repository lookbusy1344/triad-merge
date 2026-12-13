use super::*;

#[test]
fn an_edit_inside_one_region_makes_it_edited() {
    let mut d = three_lines();
    assert_eq!(d.apply(insert(3, "x")), applied(vec![]));
    assert_eq!(d.output(), Output::Resolved("A\nbx\nC\n".to_owned()));
    assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..5, 5..7]);
    assert_eq!(d.apply(edit(&[(2..3, "yy")])), applied(vec![]));
    assert_eq!(text_of(&d), "A\nyyx\nC\n");
    assert_eq!(d.regions(), three_lines().regions());
}

#[test]
fn an_edit_across_a_boundary_merges_the_regions_it_touches() {
    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(1..3, "")])), restructured(vec![]));
    assert_eq!(d.output(), Output::Resolved("A\nC\n".to_owned()));
    assert_eq!(
        d.regions(),
        [
            Region { kind: Kind::OneSide(LEFT), bases: vec![0..2], sides: vec![0..2, 0..2] },
            three_lines().regions()[2].clone(),
        ]
    );
    assert_eq!(d.resolutions(), [EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..4]);
}

#[test]
fn a_merge_that_takes_in_a_conflict_is_a_conflict() {
    let mut d = conflict();
    assert_eq!(d.apply(edit(&[(1..3, "")])), restructured(vec![]));
    assert_eq!(d.output(), Output::Resolved("a\nR\nc\n".to_owned()));
    assert_eq!(
        d.regions()[0],
        Region { kind: Kind::Conflict, bases: vec![0..2], sides: vec![0..2, 0..2] }
    );
    assert_eq!(d.resolutions(), [EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..UNRESOLVED_END - 2, UNRESOLVED_END - 2..UNRESOLVED_END]);
}

#[test]
fn patches_that_share_a_region_merge_every_region_they_touch() {
    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(1..3, ""), (3..5, "")])), restructured(vec![]));
    assert_eq!(d.output(), Output::Resolved("A\n".to_owned()));
    assert_eq!(d.resolutions(), [EDITED]);
    assert_eq!(bytes(&d), [0..2]);

    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(1..3, ""), (4..4, "z")])), restructured(vec![]));
    assert_eq!(text_of(&d), "A\nzC\n");
    assert_eq!(d.resolutions(), [EDITED, EDITED]);
    assert_eq!(bytes(&d), [0..2, 2..5]);
}

#[test]
fn an_insertion_at_a_line_start_boundary_goes_to_the_region_after_it() {
    let cases = [
        (0, "xA\nb\nC\n", [EDITED, AUTO, AUTO]),
        (2, "A\nxb\nC\n", [AUTO, EDITED, AUTO]),
        (6, "A\nb\nC\nx", [AUTO, AUTO, EDITED]),
    ];
    for (at, text, resolutions) in cases {
        let mut d = three_lines();
        assert_eq!(d.apply(insert(at, "x")), applied(vec![]), "at {at}");
        assert_eq!(text_of(&d), text);
        assert_eq!(d.resolutions(), resolutions, "at {at}");
    }
}

#[test]
fn typing_into_an_empty_region_between_two_others_stays_in_it() {
    let mut d = conflict();
    d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
    d.apply(insert(2, "x")).expect("x");
    assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..3, 3..5]);
    // Mid-line, the text joins the region the line started in.
    d.apply(insert(3, "y")).expect("y");
    d.apply(insert(4, "\n")).expect("newline");
    assert_eq!(text_of(&d), "a\nxy\nc\n");
    assert_eq!(bytes(&d), [0..2, 2..5, 5..7]);
    // After the newline, the boundary is at a line start again.
    d.apply(insert(5, "z")).expect("z");
    assert_eq!(d.resolutions(), [AUTO, EDITED, EDITED]);
    assert_eq!(bytes(&d), [0..2, 2..5, 5..8]);
}

#[test]
fn an_insertion_goes_to_the_first_of_several_empty_regions() {
    let mut d = conflict();
    d.apply(Command::Clear { region: RegionIx::new(0) }).expect("clear 0");
    d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear 1");
    d.apply(insert(0, "x")).expect("x");
    assert_eq!(d.resolutions(), [EDITED, Resolution::Pick(vec![]), AUTO]);
    assert_eq!(bytes(&d), [0..1, 1..1, 1..3]);
}

#[test]
fn an_insertion_at_a_line_start_inside_a_region_stays_in_it() {
    let mut d = conflict();
    d.apply(toggle(1, L)).expect("left");
    d.apply(toggle(1, R)).expect("right");
    d.apply(Command::Clear { region: RegionIx::new(2) }).expect("clear");
    // The empty region 2 sits at 6, past the insertion.
    d.apply(insert(4, "x")).expect("x");
    assert_eq!(text_of(&d), "a\nL\nxR\n");
    assert_eq!(d.resolutions(), [AUTO, EDITED, Resolution::Pick(vec![])]);
    assert_eq!(bytes(&d), [0..2, 2..7, 7..7]);
}

#[test]
fn an_empty_last_region_takes_text_typed_at_the_end() {
    let mut d = doc("a\n", "a\nL\n", "a\nR\n");
    d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
    d.apply(insert(2, "x")).expect("x");
    assert_eq!(d.resolutions(), [AUTO, EDITED]);
    assert_eq!(bytes(&d), [0..2, 2..3]);
}

#[test]
fn an_insertion_at_a_mid_line_boundary_joins_the_region_before() {
    let mut d = three_lines();
    d.apply(edit(&[(1..2, "")])).expect("join lines");
    assert_eq!(text_of(&d), "Ab\nC\n");
    d.apply(insert(1, "z")).expect("z");
    assert_eq!(text_of(&d), "Azb\nC\n");
    assert_eq!(d.resolutions(), [EDITED, AUTO, AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..4, 4..6]);
}

#[test]
fn typing_into_an_unresolved_conflict_edits_the_text_it_shows() {
    let mut d = conflict();
    assert_eq!(d.apply(insert(3, "x")), applied(vec![]));
    assert_eq!(d.output(), Output::Resolved("a\nLx\nR\nc\n".to_owned()));
    assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
    assert_eq!(d.region_bytes(RegionIx::new(1)), 2..UNRESOLVED_END + 1);
    d.apply(Command::Undo).expect("undo");
    assert_eq!(d.resolutions()[1], Resolution::Unresolved);
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
}

#[test]
fn deleting_a_whole_region_leaves_an_empty_edited_region() {
    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(2..4, "")])), applied(vec![]));
    assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..2, 2..4]);
    d.apply(insert(2, "q")).expect("q");
    assert_eq!(text_of(&d), "A\nqC\n");
    assert_eq!(bytes(&d), [0..2, 2..3, 3..5]);
}

#[test]
fn a_paste_over_a_whole_region_edits_only_that_region() {
    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(2..4, "p\nq\n")])), applied(vec![]));
    assert_eq!(text_of(&d), "A\np\nq\nC\n");
    assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..6, 6..8]);
}

/// `a`, then left's `L` picked, in a CRLF file.
fn crlf_picked() -> MergeDocument {
    let mut d = doc("a\r\nb\r\n", "a\r\nL\r\n", "a\r\nR\r\n");
    d.apply(toggle(1, L)).expect("left");
    d
}

#[test]
fn a_newline_typed_into_a_crlf_file_gets_a_carriage_return() {
    let mut d = crlf_picked();
    assert_eq!(d.apply(insert(4, "\n")), applied(vec![patch(4..4, "\r")]));
    assert_eq!(text_of(&d), "a\r\nL\r\n\r\n");
    assert_eq!(d.region_bytes(RegionIx::new(1)), 3..8);
    assert_eq!(d.apply(Command::Undo), applied(vec![patch(4..6, "")]));
    assert_eq!(text_of(&d), "a\r\nL\r\n");
    assert_eq!(d.apply(Command::Redo), applied(vec![patch(4..4, "\r\n")]));
    assert_eq!(text_of(&d), "a\r\nL\r\n\r\n");
}

#[test]
fn a_paste_into_a_crlf_file_gets_crlf_endings() {
    let mut d = crlf_picked();
    assert_eq!(d.apply(insert(3, "x\ny\n")), applied(vec![patch(4..6, "\r\ny\r")]));
    assert_eq!(text_of(&d), "a\r\nx\r\ny\r\nL\r\n");
    assert_eq!(d.apply(insert(3, "u\r\n")), applied(vec![]));
    assert_eq!(text_of(&d), "a\r\nu\r\nx\r\ny\r\nL\r\n");
}

#[test]
fn a_paste_into_an_lf_file_gets_lf_endings_and_keeps_a_lone_cr() {
    let mut d = conflict();
    assert_eq!(d.apply(insert(2, "x\r\ny\r")), applied(vec![patch(3..4, "")]));
    assert_eq!(text_of(&d), format!("a\nx\ny\r{UNRESOLVED}c\n"));
    assert_eq!(d.region_bytes(RegionIx::new(1)), 2..UNRESOLVED_END + 4);
}

#[test]
fn empty_batches_and_empty_patches_change_nothing_and_record_nothing() {
    let mut d = conflict();
    d.apply(toggle(1, L)).expect("left");
    assert_eq!(d.apply(edit(&[])), applied(vec![]));
    assert_eq!(d.apply(edit(&[(3..3, "")])), applied(vec![]));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
    assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, UNRESOLVED)]));
}

#[test]
fn two_insertions_in_one_region_lengthen_it_by_both() {
    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(2..2, "x"), (3..3, "yz")])), applied(vec![]));
    assert_eq!(text_of(&d), "A\nxbyz\nC\n");
    assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..7, 7..9]);
}

#[test]
fn a_merged_run_is_as_long_as_every_patch_in_it_leaves() {
    // The first patch joins regions 0 and 1; the second inserts into region 1.
    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(1..3, "q"), (3..3, "yz")])), restructured(vec![]));
    assert_eq!(text_of(&d), "Aqyz\nC\n");
    assert_eq!(d.resolutions(), [EDITED, AUTO]);
    assert_eq!(bytes(&d), [0..5, 5..7]);
}

#[test]
fn malformed_batches_fail_and_change_nothing() {
    let mut d = conflict();
    let (start, end) = (3, 2);
    let cases = [
        (edit(&[(0..2, ""), (1..3, "")]), CommandError::Edit(BatchError::OutOfOrder { index: 1 })),
        (
            edit(&[(4..4, "x"), (2..2, "y")]),
            CommandError::Edit(BatchError::OutOfOrder { index: 1 }),
        ),
        (
            edit(&[(0..0, "x"), (57..59, "")]),
            CommandError::Edit(BatchError::BadRange { range: 57..59, len: UNRESOLVED_END + 2 }),
        ),
        (
            edit(&[(start..end, "")]),
            CommandError::Edit(BatchError::BadRange { range: start..end, len: UNRESOLVED_END + 2 }),
        ),
    ];
    for (command, error) in cases {
        assert_eq!(d.apply(command), Err(error));
    }
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    assert_eq!(d.apply(Command::Undo), applied(vec![]));
}

#[test]
fn an_edit_inside_a_character_fails() {
    let mut d = doc("é\n", "é\nL\n", "é\nR\n");
    let before = text_of(&d);
    assert_eq!(
        d.apply(insert(1, "x")),
        Err(CommandError::Edit(BatchError::NotCharBoundary { offset: 1 }))
    );
    assert_eq!(
        d.apply(edit(&[(0..1, "")])),
        Err(CommandError::Edit(BatchError::NotCharBoundary { offset: 1 }))
    );
    assert_eq!(text_of(&d), before);
}

#[test]
fn offsets_follow_a_sequence_of_edits() {
    let mut d = three_lines();
    d.apply(insert(2, "x\ry")).expect("lone CR stays");
    d.apply(edit(&[(0..2, "")])).expect("empty region 0");
    assert_eq!(text_of(&d), "x\ryb\nC\n");
    assert_eq!(bytes(&d), [0..0, 0..5, 5..7]);
    let at: Vec<usize> = (0..=7).map(|o| d.region_at_byte(ByteOffset::new(o)).get()).collect();
    assert_eq!(at, [1, 1, 1, 1, 1, 2, 2, 2]);
    let lines: Vec<usize> = (0..=7).map(|o| d.line_of_byte(ByteOffset::new(o)).get()).collect();
    assert_eq!(lines, [0, 0, 0, 0, 0, 1, 1, 2]);
    d.apply(insert(0, "w")).expect("into empty region 0");
    assert_eq!(bytes(&d), [0..1, 1..6, 6..8]);
}
