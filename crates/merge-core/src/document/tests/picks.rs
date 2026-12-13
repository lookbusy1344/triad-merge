use super::*;

#[test]
fn a_fresh_merge_counts_its_conflicts_unresolved_and_nothing_changed() {
    let d = doc("a\nb\nc\nd\ne\n", "a\nL\nc\nM\ne\n", "a\nR\nc\nN\ne\n");
    assert_eq!(d.unresolved(), 2);
    assert!(!d.changed());
}

#[test]
fn a_pick_resolves_and_changes_and_its_undo_changes_nothing() {
    let mut d = conflict();
    d.apply(pick(1, &[L])).expect("picks");
    assert_eq!(d.unresolved(), 0);
    assert!(d.changed());
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(d.unresolved(), 1);
    assert!(!d.changed());
}

#[test]
fn a_clear_of_an_automatic_region_changes_it() {
    let mut d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
    d.apply(Command::Clear { region: RegionIx::new(0) }).expect("clears");
    assert_eq!(d.unresolved(), 0);
    assert!(d.changed());
}

#[test]
fn an_edit_changes_the_merge() {
    let mut d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
    d.apply(Command::Edit(EditBatch(vec![patch(0..0, "x")]))).expect("applies");
    assert!(d.changed());
}

#[test]
fn picking_for_all_unresolved_leaves_picked_and_edited_conflicts_alone() {
    let mut d = three_conflicts();
    d.apply(pick(1, &[R])).expect("applies");
    // Region 3, unresolved, shows "D1\nD2\n" from byte 7.
    d.apply(Command::Edit(EditBatch(vec![patch(7..7, "x")]))).expect("applies");
    d.apply(pick_all(PickScope::Unresolved, &[L])).expect("applies");
    assert_eq!(text_of(&d), "a\nB2\nc\nxD1\nD2\ne\nF1\ng\n");
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R]));
    assert_eq!(d.resolutions()[3], Resolution::Edited);
    assert_eq!(d.resolutions()[5], Resolution::Pick(vec![L]));
    assert_eq!(d.output(), Output::Resolved("a\nB2\nc\nxD1\nD2\ne\nF1\ng\n".to_owned()));
}

#[test]
fn picking_one_side_everywhere_gives_that_sides_bytes() {
    let (base, left, right) =
        ("a\r\nb\r\nc\r\nd\r\ne\r\n", "A\r\nb\r\nL\r\nd\r\ne", "a\r\nb\r\nR\r\nd\r\nE\r\n");
    let mut d = doc(base, left, right);
    // Region 1, unchanged "b\r\n", starts after left's "A\r\n".
    d.apply(Command::Edit(EditBatch(vec![patch(3..3, "x")]))).expect("applies");
    d.apply(pick_all(PickScope::All, &[L])).expect("applies");
    assert_eq!(d.output(), Output::Resolved(left.to_owned()));
    d.apply(pick_all(PickScope::All, &[R])).expect("applies");
    assert_eq!(d.output(), Output::Resolved(right.to_owned()));
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(text_of(&d), left);
    d.apply(pick_all(PickScope::All, &[B])).expect("applies");
    assert_eq!(text_of(&d), base);
}

#[test]
fn a_bulk_pick_with_nothing_to_change_adds_no_undo_step() {
    let mut d = three_conflicts();
    d.apply(pick_all(PickScope::Unresolved, &[L])).expect("applies");
    let after_first = text_of(&d);
    let again = d.apply(pick_all(PickScope::Unresolved, &[R])).expect("applies");
    assert_eq!(again, Applied::default(), "no conflict is unresolved");
    assert_eq!(text_of(&d), after_first);
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(text_of(&d), text_of(&three_conflicts()), "the first pick undone");

    // A left-only region already picks left.
    let mut left_only = doc("a\n", "b\n", "a\n");
    let applied = left_only.apply(pick_all(PickScope::All, &[L])).expect("applies");
    assert_eq!(applied, Applied::default());
    assert_eq!(left_only.resolutions(), [Resolution::Auto]);
}

#[test]
fn a_bulk_pick_of_a_missing_or_repeated_input_changes_nothing() {
    let mut d = three_conflicts();
    let before = text_of(&d);
    let missing = d
        .apply(pick_all(PickScope::Unresolved, &[Source::Side(2)]))
        .expect_err("a three-way merge has two sides");
    assert_eq!(missing, CommandError::NoInput { input: Source::Side(2) });
    let repeated = d.apply(pick_all(PickScope::All, &[L, L])).expect_err("left twice");
    assert_eq!(repeated, CommandError::RepeatedInput { input: L });
    assert_eq!(text_of(&d), before);
    assert_eq!(d.apply(Command::Undo).expect("undoes"), Applied::default());
}

#[test]
fn a_bulk_pick_takes_any_side_of_a_conflict_of_more_sides() {
    let inputs =
        Inputs::new(vec![text("a\n"), text("b\n"), text("c\n")], vec![text("x\n"), text("x\n")])
            .expect("three sides, two bases");
    let mut d =
        MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
    d.apply(pick_all(PickScope::Unresolved, &[Source::Side(2)])).expect("applies");
    assert_eq!(d.output(), Output::Resolved("c\n".to_owned()));
}

#[test]
fn pick_sets_the_sources_in_the_given_order() {
    let mut d = conflict();
    assert_eq!(d.apply(pick(1, &[R, L])), applied(vec![patch(2..UNRESOLVED_END, "R\nL\n")]));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R, L]));
    assert_eq!(d.output(), Output::Resolved("a\nR\nL\nc\n".to_owned()));
    assert_eq!(d.apply(pick(1, &[L])), applied(vec![patch(2..UNRESOLVED_END, "L\n")]));
    assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, "R\nL\n")]));
    assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..UNRESOLVED_END, "L\nR\n")]));
    assert_eq!(d.resolutions()[1], Resolution::Unresolved);
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
}

#[test]
fn pick_of_the_sides_in_order_resolves_a_conflict_without_changing_its_text() {
    let mut d = conflict();
    assert_eq!(d.apply(pick(1, &[L, R])), applied(vec![patch(2..UNRESOLVED_END, "L\nR\n")]));
    assert_eq!(d.output(), Output::Resolved("a\nL\nR\nc\n".to_owned()));
}

#[test]
fn a_refused_pick_changes_nothing() {
    let mut d = conflict();
    assert_eq!(d.apply(pick(1, &[L, R, L])), Err(CommandError::RepeatedInput { input: L }));
    assert_eq!(
        d.apply(pick(1, &[L, Source::Side(2)])),
        Err(CommandError::NoInput { input: Source::Side(2) })
    );
    assert_eq!(
        d.apply(pick(1, &[Source::Base(1)])),
        Err(CommandError::NoInput { input: Source::Base(1) })
    );
    assert_eq!(
        d.apply(pick(3, &[L])),
        Err(CommandError::NoRegion { region: RegionIx::new(3), regions: 3 })
    );
    assert_eq!(d.text(), "a\nL\nR\nc\n");
    assert_eq!(d.resolutions()[1], Resolution::Unresolved);
    assert_eq!(d.apply(Command::Undo), applied(vec![]));
}

#[test]
fn toggling_a_source_on_an_unresolved_conflict_picks_it() {
    let mut d = conflict();
    assert_eq!(d.apply(toggle(1, L)), applied(vec![patch(2..UNRESOLVED_END, "L\n")]));
    assert_eq!(d.output(), Output::Resolved("a\nL\nc\n".to_owned()));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
    assert_eq!(d.region_bytes(RegionIx::new(2)), 4..6);
}

#[test]
fn toggling_appends_and_removes_in_selection_order() {
    let mut d = conflict();
    d.apply(toggle(1, L)).expect("left");
    assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..4, "L\nR\n")]));
    assert_eq!(d.apply(toggle(1, L)), applied(vec![patch(2..6, "R\n")]));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R]));
    d.apply(toggle(1, L)).expect("left again");
    assert_eq!(text_of(&d), "a\nR\nL\nc\n");
    d.apply(toggle(1, B)).expect("base");
    assert_eq!(text_of(&d), "a\nR\nL\nb\nc\n");
    d.apply(toggle(1, L)).expect("left off");
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R, B]));
    assert_eq!(text_of(&d), "a\nR\nb\nc\n");
}

#[test]
fn base_alone_can_be_picked() {
    let mut d = conflict();
    d.apply(toggle(1, B)).expect("base");
    assert_eq!(d.output(), Output::Resolved("a\nb\nc\n".to_owned()));
}

#[test]
fn toggling_the_last_source_off_a_conflict_leaves_it_unresolved() {
    let mut d = conflict();
    d.apply(toggle(1, R)).expect("right");
    assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..4, UNRESOLVED)]));
    assert_eq!(d.resolutions()[1], Resolution::Unresolved);
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    d.apply(Command::Undo).expect("undo");
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R]));
    assert_eq!(text_of(&d), "a\nR\nc\n");
}

#[test]
fn toggling_off_the_last_of_several_sources_leaves_a_conflict_unresolved() {
    let mut d = conflict();
    d.apply(pick(1, &[L, B])).expect("left, base");
    d.apply(toggle(1, L)).expect("left off");
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![B]));
    d.apply(toggle(1, B)).expect("base off");
    assert_eq!(d.resolutions()[1], Resolution::Unresolved);
    assert_eq!(text_of(&d), "a\nL\nR\nc\n");
}

#[test]
fn clear_and_an_empty_pick_still_resolve_a_conflict_to_nothing() {
    let mut d = conflict();
    d.apply(pick(1, &[])).expect("empty pick");
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![]));
    assert_eq!(d.output(), Output::Resolved("a\nc\n".to_owned()));
}

#[test]
fn clear_picks_nothing() {
    let mut d = conflict();
    assert_eq!(
        d.apply(Command::Clear { region: RegionIx::new(1) }),
        applied(vec![patch(2..UNRESOLVED_END, "")])
    );
    assert_eq!(d.output(), Output::Resolved("a\nc\n".to_owned()));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![]));
    assert_eq!(d.region_bytes(RegionIx::new(1)), 2..2);
    assert_eq!(
        d.apply(Command::Clear { region: RegionIx::new(0) }),
        applied(vec![patch(0..2, "")])
    );
    assert_eq!(text_of(&d), "c\n");
}

/// Left changed `a`, right changed `c`: `LeftOnly`, `Unchanged`, `RightOnly`.
fn one_sided() -> MergeDocument {
    doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n")
}

#[test]
fn toggling_another_source_on_an_automatic_region_follows_the_side_it_takes() {
    let mut d = one_sided();
    assert_eq!(d.apply(toggle(0, R)), applied(vec![patch(0..2, "A\na\n")]));
    assert_eq!(d.resolutions()[0], Resolution::Pick(vec![L, R]));
    assert_eq!(text_of(&d), "A\na\nb\nC\n");
}

#[test]
fn toggling_the_side_an_automatic_region_takes_removes_it() {
    let mut d = one_sided();
    assert_eq!(d.apply(toggle(0, L)), applied(vec![patch(0..2, "")]));
    assert_eq!(d.resolutions()[0], Resolution::Pick(vec![]));
    assert_eq!(d.apply(toggle(2, R)), applied(vec![patch(2..4, "")]));
    assert_eq!(d.resolutions()[2], Resolution::Pick(vec![]));
    assert_eq!(text_of(&d), "b\n");
}

#[test]
fn a_same_change_region_takes_left() {
    let mut d = doc("a\n", "S\n", "S\n");
    assert_eq!(d.regions()[0].kind, Kind::AllSame);
    assert_eq!(picked(&d, 0), [true, false, false]);
    d.apply(toggle(0, R)).expect("right");
    assert_eq!(d.resolutions()[0], Resolution::Pick(vec![L, R]));
    assert_eq!(text_of(&d), "S\nS\n");
}

#[test]
fn an_automatic_region_has_the_side_it_takes_picked() {
    let d = one_sided();
    assert_eq!(picked(&d, 0), [true, false, false]);
    assert_eq!(picked(&d, 1), [false; 3], "an unchanged region has no pick");
    assert_eq!(picked(&d, 2), [false, false, true]);
}

#[test]
fn a_word_merged_region_has_nothing_picked() {
    let d = doc_with("a\nlet x = 1;\n", "a\nlet y = 1;\n", "a\nlet x = 2;\n", by_word());
    assert_eq!(d.regions()[1].kind, Kind::WordMerged);
    assert_eq!(picked(&d, 1), [false; 3]);
}

#[test]
fn picked_follows_an_explicit_pick_and_nothing_else() {
    let mut d = conflict();
    assert_eq!(picked(&d, 1), [false; 3], "unresolved");
    d.apply(pick(1, &[R, B])).expect("applies");
    assert_eq!(picked(&d, 1), [false, true, true]);
    d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clears");
    assert_eq!(picked(&d, 1), [false; 3], "an empty pick");
    let mut e = conflict();
    e.apply(Command::Edit(EditBatch(vec![patch(3..3, "x")]))).expect("type");
    assert_eq!(e.resolutions()[1], Resolution::Edited);
    assert_eq!(picked(&e, 1), [false; 3], "an edit");
}

#[test]
fn a_picked_source_without_a_final_newline_gets_one_before_the_next() {
    let mut d = doc("a\nb", "a\nL", "a\nR");
    d.apply(toggle(1, L)).expect("left");
    assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..3, "L\nR")]));
    let mut crlf = doc("a\r\nb", "a\r\nL", "a\r\nR");
    crlf.apply(toggle(1, L)).expect("left");
    crlf.apply(toggle(1, R)).expect("right");
    assert_eq!(text_of(&crlf), "a\r\nL\r\nR");
}

#[test]
fn an_empty_source_adds_no_newline_after_the_one_before() {
    // At the end of the file base's section is empty, so left's `L` stays last.
    let mut d = doc("a\n", "a\nL", "a\nR");
    d.apply(toggle(1, L)).expect("left");
    d.apply(toggle(1, B)).expect("base");
    assert_eq!(d.output(), Output::Resolved("a\nL".to_owned()));
}

/// `a b` before, `A b` after, in a file that became executable.
fn made_executable() -> MergeDocument {
    let options = MergeOptions {
        purpose: Purpose::Selection { file: FileChange::Executable },
        ..MergeOptions::default()
    };
    doc_with("a\nb\n", "a\nb\n", "A\nb\n", options)
}

fn pick_file(source: Source) -> Command {
    Command::PickFile { source }
}

#[test]
fn a_change_to_the_file_is_picked_apart_from_its_lines() {
    let mut d = made_executable();
    assert_eq!((d.file_kept(), d.executable(), d.kept()), (Some(true), Some(true), 2));
    assert!(!d.changed());
    d.apply(pick_file(L)).expect("drops");
    assert_eq!((d.file_kept(), d.executable(), d.kept()), (Some(false), Some(false), 1));
    assert!(d.changed());
    assert_eq!(text_of(&d), "A\nb\n");
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(d.file_kept(), Some(true));
    d.apply(Command::Redo).expect("redoes");
    assert_eq!(d.file_kept(), Some(false));
}

#[test]
fn a_pick_of_everything_takes_the_file_too_as_one_step() {
    let mut d = made_executable();
    let all = |source| Command::PickAll { scope: PickScope::All, sources: vec![source] };
    d.apply(all(L)).expect("drops");
    assert_eq!((text_of(&d).as_str(), d.file_kept(), d.kept()), ("a\nb\n", Some(false), 0));
    d.apply(Command::Undo).expect("undoes");
    assert_eq!((text_of(&d).as_str(), d.file_kept(), d.kept()), ("A\nb\n", Some(true), 2));
}

#[test]
fn a_selection_is_kept_whole_only_while_every_part_of_it_is() {
    let mut d = made_executable();
    assert_eq!(d.kept_whole(), Kept::All);
    d.apply(pick_file(L)).expect("drops the bit");
    assert_eq!(d.kept_whole(), Kept::Part);
    d.apply(pick(0, &[L])).expect("drops the lines");
    assert_eq!(d.kept_whole(), Kept::Nothing);
    d.apply(pick_file(R)).expect("keeps the bit");
    assert_eq!(d.kept_whole(), Kept::Part);
    d.apply(pick(0, &[R])).expect("keeps the lines");
    assert_eq!(d.kept_whole(), Kept::All);
}

#[test]
fn an_edit_of_an_unchanged_line_keeps_the_change_in_part() {
    let mut d = made_executable();
    d.apply(pick_all(PickScope::All, &[L])).expect("drops");
    // "b", after "a\n", is the same on both sides.
    d.apply(Command::Edit(EditBatch(vec![patch(2..3, "x")]))).expect("applies");
    assert_eq!((d.kept(), d.kept_whole()), (0, Kept::Part));
}

#[test]
fn a_repeated_pick_of_the_file_is_no_step() {
    let mut d = made_executable();
    d.apply(pick_file(L)).expect("drops");
    d.apply(pick_file(L)).expect("drops nothing more");
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(d.file_kept(), Some(true));
}

#[test]
fn a_pick_of_the_file_needs_a_change_to_it_and_one_of_its_two_sides() {
    let mut d = conflict();
    assert_eq!(d.apply(pick_file(L)), Err(CommandError::NoFileChange));
    assert_eq!((d.file_kept(), d.executable()), (None, None));
    let mut d = made_executable();
    assert_eq!(d.apply(pick_file(B)), Err(CommandError::NoInput { input: B }));
    let side = Source::Side(2);
    assert_eq!(d.apply(pick_file(side)), Err(CommandError::NoInput { input: side }));
    assert_eq!(d.file_kept(), Some(true));
}

#[test]
fn commands_on_missing_regions_or_sources_fail_and_change_nothing() {
    let mut d = conflict();
    assert_eq!(
        d.apply(toggle(3, L)),
        Err(CommandError::NoRegion { region: RegionIx::new(3), regions: 3 })
    );
    assert_eq!(
        d.apply(Command::Clear { region: RegionIx::new(9) }),
        Err(CommandError::NoRegion { region: RegionIx::new(9), regions: 3 })
    );
    for source in [Source::Side(2), Source::Base(1)] {
        assert_eq!(d.apply(toggle(1, source)), Err(CommandError::NoInput { input: source }));
    }
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    assert_eq!(d.apply(Command::Undo), applied(vec![]));
}
