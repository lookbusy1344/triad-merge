use super::*;

#[test]
fn a_snapshot_saves_as_the_document_stood_and_carries_no_history() {
    let mut d = conflict();
    d.apply(Command::Pick { region: RegionIx::new(1), sources: vec![L] }).expect("picks");
    let mut snapshot = d.snapshot();
    assert_eq!(snapshot.output(), Output::Resolved("a\nL\nc\n".to_owned()));
    assert_eq!(snapshot.apply(Command::Undo).expect("applies"), Applied::default());
    assert_eq!(snapshot.text(), "a\nL\nc\n");
    // The document keeps its own history, and a change to it leaves the snapshot alone.
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(d.text(), format!("a\n{UNRESOLVED}c\n"));
    assert_eq!(snapshot.text(), "a\nL\nc\n");
}

#[test]
fn an_unresolved_conflict_shows_left_then_right_and_saves_diff3_markers() {
    let d = conflict();
    assert_eq!(d.text(), "a\nL\nR\nc\n");
    assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    assert_eq!(d.resolutions(), [Resolution::Auto, Resolution::Unresolved, Resolution::Auto]);
    assert_eq!(
        (
            d.region_bytes(RegionIx::new(0)),
            d.region_bytes(RegionIx::new(1)),
            d.region_bytes(RegionIx::new(2))
        ),
        (0..2, 2..UNRESOLVED_END, UNRESOLVED_END..UNRESOLVED_END + 2)
    );
}

#[test]
fn an_empty_label_leaves_its_marker_bare() {
    let inputs = three("b\n", "L\n", "R\n");
    let d = MergeDocument::new(inputs, MergeOptions::default(), Labels::three_way("ours", "", ""))
        .expect("three labels fit");
    assert_eq!(d.output().into_text(), "<<<<<<< ours\nL\n|||||||\nb\n=======\nR\n>>>>>>>\n");
}

#[test]
fn a_label_ends_at_its_first_line_break() {
    // Without the cut, the label would write a separator and an end marker of its own.
    let inputs = three("b\n", "L\n", "R\n");
    let labels = Labels::three_way("ours\n=======\nx\n>>>>>>>", "base\r\nmore", "\rtheirs");
    let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
    assert_eq!(d.output().into_text(), "<<<<<<< ours\nL\n||||||| base\nb\n=======\nR\n>>>>>>>\n");
    assert_eq!(d.labels(), &Labels::three_way("ours", "base", ""));
}

#[test]
fn a_label_the_output_encoding_cannot_hold_leaves_its_marker_bare() {
    // Windows-1252 inputs: `ł` has no byte there, `é` has.
    let w = |bytes: &[u8]| Text::decode(bytes.to_vec()).expect("Windows-1252 decodes");
    let inputs = Inputs::three_way(w(b"b\xE9\n"), w(b"L\xE9\n"), w(b"R\xE9\n"));
    let labels = Labels::three_way("Zdzisław", "base", "café");
    let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
    assert_eq!(
        d.output().into_text(),
        "<<<<<<<\nLé\n||||||| base\nbé\n=======\nRé\n>>>>>>> café\n"
    );
    // The pane titles keep every label.
    assert_eq!(d.labels(), &Labels::three_way("Zdzisław", "base", "café"));
}

#[test]
fn an_empty_snapshot_label_falls_back_to_a_number() {
    let abc = "a\nb\n";
    let inputs =
        Inputs::new(vec![text("a\nX\n"), text(abc), text("a\nY\n")], vec![text(abc), text(abc)])
            .expect("three sides");
    let labels = Labels::new(
        vec![String::new(), "s1".to_owned(), "s2".to_owned()],
        vec!["b0".to_owned(), String::new()],
    );
    let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
    assert_eq!(
        d.output().into_text(),
        "a\n<<<<<<< conflict\n+++++++ side #1\nX\n------- b0\nb\n+++++++ s1\nb\n\
         ------- base #2\nb\n+++++++ s2\nY\n>>>>>>> conflict ends\n"
    );
}

#[test]
fn markers_grow_past_a_marker_like_input_line() {
    let d = doc("a\n", "<<<<<<< x\n", "b\n");
    assert_eq!(d.marker_length(), 8);
    assert_eq!(
        d.output().into_text(),
        "<<<<<<<< left\n<<<<<<< x\n|||||||| base\na\n========\nb\n>>>>>>>> right\n"
    );
}

#[test]
fn marker_bytes_count_each_marker_line_of_a_diff3_conflict() {
    // `<<<<<<<< left\n` 14, `|||||||| base\n` 14, `========\n` 9, `>>>>>>>> right\n` 15.
    assert_eq!(doc("a\n", "<<<<<<< x\n", "b\n").marker_bytes(), 52);
    assert_eq!(doc("a\n", "a\n", "a\n").marker_bytes(), 0);
}

#[test]
fn marker_bytes_count_every_conflict_in_its_own_line_ending() {
    // Per conflict: `<<<<<<< left\r\n` 14, `||||||| base\r\n` 14, `=======\r\n` 9,
    // `>>>>>>> right\r\n` 15.
    let d =
        doc("a\r\nb\r\nc\r\nd\r\ne\r\n", "a\r\nL\r\nc\r\nM\r\ne\r\n", "a\r\nR\r\nc\r\nN\r\ne\r\n");
    assert_eq!(d.marker_bytes(), 2 * 52);
}

#[test]
fn marker_bytes_of_merge_style_leave_out_the_base_line() {
    // `<<<<<<< left\n` 13, `=======\n` 8, `>>>>>>> right\n` 14.
    assert_eq!(doc_with("a\nb\n", "a\nL\n", "a\nR\n", merge_style()).marker_bytes(), 35);
}

#[test]
fn marker_bytes_of_snapshot_markers_count_the_default_names() {
    let abc = "a\nb\n";
    let inputs =
        Inputs::new(vec![text("a\nX\n"), text(abc), text("a\nY\n")], vec![text(abc), text(abc)])
            .expect("three sides");
    let d = MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
    // `<<<<<<< conflict\n` 17, five of `+++++++ side #1\n` and the like at 16,
    // `>>>>>>> conflict ends\n` 22.
    assert_eq!(d.marker_bytes(), 17 + 5 * 16 + 22);
}

#[test]
fn marker_bytes_grow_with_the_width_without_building_the_markers() {
    const RUN: usize = 100_000;
    let left = format!("{}\n", "<".repeat(RUN));
    let d = doc("a\n", &left, "b\n");
    let width = (RUN + 1) as u64;
    // Four marker lines; labels ` left`, ` base`, ` right`; four newlines.
    assert_eq!(d.marker_bytes(), 4 * width + 5 + 5 + 6 + 4);
}

#[test]
fn marker_length_follows_the_longest_run_in_any_input() {
    assert_eq!(doc("=========\na\n", "=========\nL\n", "=========\nR\n").marker_length(), 10);
    assert_eq!(doc("a\n", "<<<<<<\n", ">>>>>>\n").marker_length(), DEFAULT_MARKER_LENGTH);
    assert_eq!(doc("a\n", "|||||||\n", "b\n").marker_length(), 8);
    // A run counts only at the start of a line, and only of one character.
    assert_eq!(doc("a\n", "x<<<<<<<<\n", "<<<<===\n").marker_length(), DEFAULT_MARKER_LENGTH);
}

#[test]
fn a_longer_requested_length_wins_and_a_shorter_one_still_grows() {
    let with = |marker_length| {
        let options = MergeOptions { marker_length, ..MergeOptions::default() };
        doc_with("a\n", "<<<<<<<\n", "<<<<<\n", options).marker_length()
    };
    assert_eq!(with(9), 9);
    assert_eq!(with(5), 8);
    assert_eq!(with(8), 8);
}

#[test]
fn merge_style_drops_the_base_section_and_its_marker() {
    let d = doc_with("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n", merge_style());
    assert_eq!(
        d.output(),
        Output::Conflicted("a\n<<<<<<< left\nL\n=======\nR\n>>>>>>> right\nc\n".to_owned())
    );
}

#[test]
fn merge_style_keeps_crlf_markers_and_an_empty_side() {
    let d = doc_with("a\r\nb\r\n", "a\r\n", "a\r\nR\r\n", merge_style());
    assert_eq!(d.output().into_text(), "a\r\n<<<<<<< left\r\n=======\r\nR\r\n>>>>>>> right\r\n");
}

#[test]
fn merge_style_leaves_a_resolved_merge_alone() {
    let d = doc_with("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n", merge_style());
    assert_eq!(d.output(), Output::Resolved("A\nb\nC\n".to_owned()));
}

#[test]
fn the_default_marker_style_is_diff3() {
    assert_eq!(MergeOptions::default().marker_style, MarkerStyle::Diff3);
}

#[test]
fn more_than_two_sides_keep_jj_snapshot_markers_in_merge_style() {
    let abc = "a\nb\n";
    let inputs =
        Inputs::new(vec![text("a\nX\n"), text(abc), text("a\nY\n")], vec![text(abc), text(abc)])
            .expect("three sides");
    let d = MergeDocument::new(inputs, merge_style(), Labels::none()).expect("no labels");
    assert_eq!(
        d.output().into_text(),
        "a\n<<<<<<< conflict\n+++++++ side #1\nX\n------- base #1\nb\n+++++++ side #2\nb\n\
         ------- base #2\nb\n+++++++ side #3\nY\n>>>>>>> conflict ends\n"
    );
}

#[test]
fn crlf_file_gets_crlf_markers() {
    let d = doc("a\r\nb\r\n", "a\r\nL\r\n", "a\r\nR\r\n");
    assert_eq!(
        d.output().into_text(),
        "a\r\n<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n>>>>>>> right\r\n"
    );
}

#[test]
fn a_side_whose_line_before_the_conflict_ends_in_lf_gives_lf_markers() {
    // Only a whitespace mode lets the line before a conflict differ between sides. The
    // unchanged first line also takes right's bytes, as right changed it.
    let options = MergeOptions {
        diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
        ..MergeOptions::default()
    };
    let d = doc_with("a\r\nb\r\n", "a\r\nL\r\n", "a\nR\r\n", options);
    assert_eq!(
        d.output().into_text(),
        "a\n<<<<<<< left\nL\r\n||||||| base\nb\r\n=======\nR\r\n>>>>>>> right\n"
    );
}

#[test]
fn a_conflict_at_the_first_line_reads_each_sides_first_line() {
    let crlf = doc("b\r\n", "L\r\n", "R\r\n");
    assert_eq!(
        crlf.output().into_text(),
        "<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n>>>>>>> right\r\n"
    );
    let lf = doc("b\r\n", "L\r\n", "R\n");
    assert_eq!(
        lf.output().into_text(),
        "<<<<<<< left\nL\r\n||||||| base\nb\r\n=======\nR\n>>>>>>> right\n"
    );
}

#[test]
fn a_line_without_a_newline_settles_nothing() {
    let d = doc("b\r\n", "L", "R\r\n");
    assert_eq!(
        d.output().into_text(),
        "<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n>>>>>>> right\r\n"
    );
}

#[test]
fn add_add_markers_end_in_lf_because_base_has_no_first_line() {
    let d = doc("", "L\r\n", "R\r\n");
    assert_eq!(
        d.output().into_text(),
        "<<<<<<< left\nL\r\n||||||| base\n=======\nR\r\n>>>>>>> right\n"
    );
}

#[test]
fn a_section_without_a_final_newline_gets_one_in_the_markers_ending() {
    let d = doc("a\nb", "a\nL", "a\nR");
    assert_eq!(
        d.output().into_text(),
        "a\n<<<<<<< left\nL\n||||||| base\nb\n=======\nR\n>>>>>>> right\n"
    );
}

#[test]
fn more_than_two_sides_use_jj_snapshot_markers() {
    let abc = "a\nb\n";
    let inputs =
        Inputs::new(vec![text("a\nX\n"), text(abc), text("a\nY\n")], vec![text(abc), text(abc)])
            .expect("three sides");
    let mut d =
        MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
    assert_eq!(
        d.output(),
        Output::Conflicted(
            "a\n<<<<<<< conflict\n+++++++ side #1\nX\n------- base #1\nb\n+++++++ side #2\nb\n\
             ------- base #2\nb\n+++++++ side #3\nY\n>>>>>>> conflict ends\n"
                .to_owned()
        )
    );
    d.apply(toggle(1, Source::Side(2))).expect("side 2");
    d.apply(toggle(1, Source::Base(1))).expect("base 1");
    assert_eq!(d.output(), Output::Resolved("a\nY\nb\n".to_owned()));
}

#[test]
fn snapshot_markers_grow_past_their_own_characters_and_diff3_markers_do_not() {
    let ab = "a\nb\n";
    let inputs =
        Inputs::new(vec![text("+++++++\nX\n"), text(ab), text(ab)], vec![text(ab), text(ab)])
            .expect("three sides");
    let d = MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
    assert_eq!(d.marker_length(), 8);
    assert_eq!(doc("a\n", "+++++++\n", "-------\n").marker_length(), 7);
}

#[test]
fn snapshot_markers_use_labels_when_given() {
    let abc = "a\nb\n";
    let inputs =
        Inputs::new(vec![text("a\nX\n"), text(abc), text("a\nY\n")], vec![text(abc), text(abc)])
            .expect("three sides");
    let labels = Labels::new(
        vec!["s0".to_owned(), "s1".to_owned(), "s2".to_owned()],
        vec!["b0".to_owned(), "b1".to_owned()],
    );
    let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
    assert_eq!(
        d.output().into_text(),
        "a\n<<<<<<< conflict\n+++++++ s0\nX\n------- b0\nb\n+++++++ s1\nb\n------- b1\nb\n\
         +++++++ s2\nY\n>>>>>>> conflict ends\n"
    );
}

#[test]
fn labels_give_only_non_empty_names_in_range() {
    let l = Labels::new(vec!["L".to_owned(), String::new()], vec!["B".to_owned()]);
    assert_eq!(
        [l.side(0), l.side(1), l.side(2)],
        [Some("L"), None, None],
        "named, empty, out of range"
    );
    assert_eq!([l.base(0), l.base(1)], [Some("B"), None]);
    let none = Labels::none();
    assert_eq!([none.side(0), none.base(0)], [None, None]);
}
