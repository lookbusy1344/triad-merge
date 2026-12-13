use super::*;

#[test]
fn undoing_a_pick_on_a_word_merged_region_returns_to_the_merged_text() {
    let mut d = doc_with("a\nlet x = 1;\n", "a\nlet y = 1;\n", "a\nlet x = 2;\n", by_word());
    d.apply(pick(1, &[R])).expect("applies");
    assert_eq!(text_of(&d), "a\nlet x = 2;\n");
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(text_of(&d), "a\nlet y = 2;\n");
    assert_eq!(d.resolutions()[1], Resolution::Auto);
    d.apply(toggle(1, L)).expect("applies");
    assert_eq!(text_of(&d), "a\nlet y = 1;\n");
    d.apply(toggle(1, L)).expect("applies");
    assert_eq!(text_of(&d), "a\n", "an empty pick removes the text");
}

#[test]
fn one_undo_reverts_a_bulk_pick_and_one_redo_makes_it_again() {
    let mut d = three_conflicts();
    let before = text_of(&d);
    d.apply(pick_all(PickScope::Unresolved, &[R])).expect("applies");
    assert_eq!(text_of(&d), "a\nB2\nc\nD2\ne\nF2\ng\n");
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(text_of(&d), before);
    assert!(d.resolutions().iter().skip(1).step_by(2).all(|r| *r == Resolution::Unresolved));
    d.apply(Command::Redo).expect("redoes");
    assert_eq!(text_of(&d), "a\nB2\nc\nD2\ne\nF2\ng\n");
}

#[test]
fn undo_and_redo_walk_the_history() {
    let mut d = conflict();
    d.apply(toggle(1, L)).expect("left");
    d.apply(toggle(1, R)).expect("right");
    assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..6, "L\n")]));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
    assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, UNRESOLVED)]));
    assert_eq!(d.resolutions()[1], Resolution::Unresolved);
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    assert_eq!(d.apply(Command::Undo), applied(vec![]));
    assert_eq!(d.apply(Command::Redo), applied(vec![patch(2..UNRESOLVED_END, "L\n")]));
    assert_eq!(d.apply(Command::Redo), applied(vec![patch(2..4, "L\nR\n")]));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L, R]));
    assert_eq!(d.apply(Command::Redo), applied(vec![]));
    assert_eq!(text_of(&d), "a\nL\nR\nc\n");
}

#[test]
fn a_new_command_drops_the_redo_history() {
    let mut d = conflict();
    d.apply(toggle(1, L)).expect("left");
    d.apply(Command::Undo).expect("undo");
    d.apply(toggle(1, R)).expect("right");
    assert_eq!(d.apply(Command::Redo), applied(vec![]));
    assert_eq!(text_of(&d), "a\nR\nc\n");
}

#[test]
fn undo_restores_a_region_of_another_length_and_shifts_later_regions() {
    let mut d = conflict();
    d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
    d.apply(toggle(2, B)).expect("base");
    assert_eq!(d.region_bytes(RegionIx::new(2)), 2..4);
    d.apply(Command::Undo).expect("undo base");
    d.apply(Command::Undo).expect("undo clear");
    assert_eq!(d.region_bytes(RegionIx::new(2)), UNRESOLVED_END..UNRESOLVED_END + 2);
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
}

#[test]
fn undoing_a_delete_across_three_regions_restores_them() {
    let mut d = three_lines();
    d.apply(toggle(1, R)).expect("right");
    assert_eq!(d.apply(edit(&[(1..5, "")])), restructured(vec![]));
    assert_eq!(d.output(), Output::Resolved("A\n".to_owned()));
    assert_eq!(
        d.regions(),
        [Region { kind: Kind::OneSide(LEFT), bases: vec![0..3], sides: vec![0..3, 0..3] }]
    );
    assert_eq!(d.resolutions(), [EDITED]);
    assert_eq!(d.apply(Command::Undo), restructured(vec![patch(1..1, "\nb\nC")]));
    assert_eq!(d.regions(), three_lines().regions());
    assert_eq!(d.resolutions(), [AUTO, Resolution::Pick(vec![R]), AUTO]);
    assert_eq!(bytes(&d), [0..2, 2..4, 4..6]);
    assert_eq!(d.apply(Command::Redo), restructured(vec![patch(1..5, "")]));
    assert_eq!(d.resolutions(), [EDITED]);
    assert_eq!(bytes(&d), [0..2]);
}

#[test]
fn a_pick_replaces_an_edit_and_undo_restores_it() {
    let mut d = conflict();
    let edited = "Lx\nR\n";
    d.apply(insert(3, "x")).expect("x");
    assert_eq!(d.apply(toggle(1, L)), applied(vec![patch(2..UNRESOLVED_END + 1, "L\n")]));
    assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
    assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, edited)]));
    assert_eq!(d.resolutions()[1], EDITED);
}

#[test]
fn picks_and_edits_share_one_history() {
    let mut d = conflict();
    d.apply(toggle(1, L)).expect("left");
    d.apply(insert(3, "!")).expect("!");
    assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..5, "R\n")]));
    let steps = [
        (Command::Undo, patch(2..4, "L!\n"), EDITED),
        (Command::Undo, patch(3..4, ""), Resolution::Pick(vec![L])),
        (Command::Undo, patch(2..4, UNRESOLVED), Resolution::Unresolved),
        (Command::Redo, patch(2..UNRESOLVED_END, "L\n"), Resolution::Pick(vec![L])),
        (Command::Redo, patch(3..3, "!"), EDITED),
        (Command::Redo, patch(2..5, "R\n"), Resolution::Pick(vec![R])),
    ];
    for (n, (command, patch, resolution)) in steps.into_iter().enumerate() {
        assert_eq!(d.apply(command), applied(vec![patch]), "step {n}");
        assert_eq!(d.resolutions()[1], resolution, "step {n}");
    }
    assert_eq!(text_of(&d), "a\nR\nc\n");
}

#[test]
fn an_edit_drops_the_redo_history() {
    let mut d = conflict();
    d.apply(toggle(1, L)).expect("left");
    d.apply(Command::Undo).expect("undo");
    d.apply(insert(2, "x")).expect("x");
    assert_eq!(d.apply(Command::Redo), applied(vec![]));
    assert_eq!(text_of(&d), format!("a\nx{UNRESOLVED}c\n"));
}

fn undo_all(d: &mut MergeDocument) -> Vec<Vec<TextPatch>> {
    std::iter::from_fn(|| {
        let applied = d.apply(Command::Undo).expect("undo");
        (!applied.patches.is_empty()).then_some(applied.patches)
    })
    .collect()
}

#[test]
fn typing_abc_is_one_undo_step() {
    let mut d = conflict();
    for (at, c) in [(2, "a"), (3, "b"), (4, "c")] {
        d.apply(insert(at, c)).expect("typed");
    }
    assert_eq!(undo_all(&mut d), [vec![patch(2..5, "")]]);
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    assert_eq!(d.resolutions()[1], Resolution::Unresolved);
}

#[test]
fn a_newline_breaks_typing_into_three_undo_steps() {
    let mut d = conflict();
    for (at, c) in [(2, "a"), (3, "b"), (4, "\n"), (5, "c")] {
        d.apply(insert(at, c)).expect("typed");
    }
    assert_eq!(
        undo_all(&mut d),
        [vec![patch(5..6, "")], vec![patch(4..5, "")], vec![patch(2..4, "")]]
    );
}

#[test]
fn a_paste_is_one_undo_step() {
    let mut d = conflict();
    d.apply(insert(2, "x\ny\n")).expect("paste");
    assert_eq!(undo_all(&mut d), [vec![patch(2..6, "")]]);
}

#[test]
fn typing_away_from_the_caret_starts_a_new_step() {
    let mut d = conflict();
    d.apply(insert(2, "a")).expect("a");
    d.apply(insert(4, "b")).expect("b");
    assert_eq!(undo_all(&mut d), [vec![patch(4..5, "")], vec![patch(2..3, "")]]);
}

#[test]
fn typing_after_another_command_starts_a_new_step() {
    let mut d = conflict();
    d.apply(insert(2, "a")).expect("a");
    d.apply(toggle(2, B)).expect("base");
    d.apply(Command::Undo).expect("undo base");
    d.apply(insert(3, "b")).expect("b");
    assert_eq!(undo_all(&mut d), [vec![patch(3..4, "")], vec![patch(2..3, "")]]);
}

#[test]
fn typing_after_undo_and_redo_starts_a_new_step() {
    let mut d = conflict();
    d.apply(insert(2, "a")).expect("a");
    d.apply(Command::Undo).expect("undo");
    d.apply(Command::Redo).expect("redo");
    d.apply(insert(3, "b")).expect("b");
    assert_eq!(undo_all(&mut d), [vec![patch(3..4, "")], vec![patch(2..3, "")]]);
}

#[test]
fn a_three_cursor_batch_is_one_undo_step() {
    let mut d = three_lines();
    assert_eq!(d.apply(edit(&[(0..0, "x"), (2..2, "x"), (4..4, "x")])), applied(vec![]));
    assert_eq!(text_of(&d), "xA\nxb\nxC\n");
    assert_eq!(d.resolutions(), [EDITED, EDITED, EDITED]);
    assert_eq!(undo_all(&mut d), [vec![patch(0..1, ""), patch(3..4, ""), patch(6..7, "")]]);
    assert_eq!(d.output(), Output::Resolved("A\nb\nC\n".to_owned()));
    assert_eq!(d.resolutions(), [AUTO, AUTO, AUTO]);
}
