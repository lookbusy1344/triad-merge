use super::*;

const ENDINGS: [OutputEnding; 4] =
    [OutputEnding::Keep, OutputEnding::Base, OutputEnding::Lf, OutputEnding::CrLf];

fn saved(d: &MergeDocument, ending: OutputEnding) -> String {
    d.output_with(ending).into_text()
}

/// Base in CRLF; left changes `b` to `B` with LF; right keeps base.
fn crlf_base_lf_edit() -> MergeDocument {
    doc("a\r\nb\r\nc\r\n", "a\r\nB\nc\r\n", "a\r\nb\r\nc\r\n")
}

#[test]
fn keep_takes_each_regions_bytes_and_the_others_make_one_ending() {
    let d = crlf_base_lf_edit();
    assert_eq!(saved(&d, OutputEnding::Keep), "a\r\nB\nc\r\n");
    assert_eq!(saved(&d, OutputEnding::Base), "a\r\nB\r\nc\r\n");
    assert_eq!(saved(&d, OutputEnding::Lf), "a\nB\nc\n");
    assert_eq!(saved(&d, OutputEnding::CrLf), "a\r\nB\r\nc\r\n");
    assert!(d.output_with(OutputEnding::Lf).is_resolved());
}

#[test]
fn markers_and_sections_of_a_conflict_take_the_ending_too() {
    let output = conflict().output_with(OutputEnding::CrLf);
    assert_eq!(
        output,
        Output::Conflicted(
            "a\r\n<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n\
             >>>>>>> right\r\nc\r\n"
                .to_owned()
        )
    );
}

#[test]
fn a_last_line_without_a_newline_stays_without_one() {
    let d = doc("a\nb", "a\nb", "a\nb");
    for ending in ENDINGS {
        assert!(saved(&d, ending).ends_with('b'), "{ending:?}");
    }
    assert_eq!(saved(&d, OutputEnding::CrLf), "a\r\nb");
}

/// The sides and bases jj-lib reads back from `output` with `sides` sides.
fn jj_reads(output: &str, sides: usize) -> (Vec<String>, Vec<String>) {
    let hunks = jj_core::conflicts::parse_conflict(output.as_bytes(), sides, DEFAULT_MARKER_LENGTH)
        .expect("jj parses the markers");
    let mut adds = vec![String::new(); sides];
    let mut removes = vec![String::new(); sides - 1];
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).expect("UTF-8");
    for hunk in &hunks {
        if let Some(resolved) = hunk.as_resolved() {
            adds.iter_mut().chain(&mut removes).for_each(|t| t.push_str(&text(resolved)));
        } else {
            adds.iter_mut().zip(hunk.adds()).for_each(|(t, add)| t.push_str(&text(add)));
            removes.iter_mut().zip(hunk.removes()).for_each(|(t, r)| t.push_str(&text(r)));
        }
    }
    (adds, removes)
}

fn jj_options() -> MergeOptions {
    MergeOptions { semantics: Semantics::Jj, refine: Refine::Off, ..MergeOptions::default() }
}

#[test]
fn under_jj_a_last_conflict_with_a_side_lacking_its_newline_spreads_one_to_every_section() {
    // jj's rule: every section takes a newline, and the end marker none.
    let d = doc_with("a\nb\n", "a\nL", "a\nR\n", jj_options());
    let Output::Conflicted(output) = d.output() else { panic!("conflicted") };
    assert_eq!(output, "a\n<<<<<<< left\nL\n||||||| base\nb\n\n=======\nR\n\n>>>>>>> right");
    assert_eq!(
        jj_reads(&output, 2),
        (vec!["a\nL".to_owned(), "a\nR\n".to_owned()], vec!["a\nb\n".to_owned()])
    );
}

#[test]
fn under_jj_the_spread_newline_takes_the_markers_crlf_and_spares_an_empty_section() {
    let d = doc_with("a\r\nb", "a\r\n", "a\r\nR\r\n", jj_options());
    let Output::Conflicted(output) = d.output() else { panic!("conflicted") };
    assert_eq!(
        output,
        "a\r\n<<<<<<< left\r\n\r\n||||||| base\r\nb\r\n=======\r\nR\r\n\r\n>>>>>>> right"
    );
    assert_eq!(
        jj_reads(&output, 2),
        (vec!["a\r\n".to_owned(), "a\r\nR\r\n".to_owned()], vec!["a\r\nb".to_owned()])
    );
}

#[test]
fn under_jj_a_conflict_of_three_sides_spreads_the_newline_too() {
    let inputs =
        Inputs::new(vec![text("X"), text("Y\n"), text("Z\n")], vec![text("B\n"), text("C\n")])
            .expect("three sides over two bases");
    let d = MergeDocument::new(inputs, jj_options(), Labels::none()).expect("no labels");
    let Output::Conflicted(output) = d.output() else { panic!("conflicted") };
    assert_eq!(
        output,
        "<<<<<<< conflict\n+++++++ side #1\nX\n------- base #1\nB\n\n\
         +++++++ side #2\nY\n\n------- base #2\nC\n\n+++++++ side #3\nZ\n\n\
         >>>>>>> conflict ends"
    );
    let expected = |texts: &[&str]| texts.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
    assert_eq!(jj_reads(&output, 3), (expected(&["X", "Y\n", "Z\n"]), expected(&["B\n", "C\n"])));
}

#[test]
fn under_git_a_side_lacking_its_newline_takes_one_and_the_end_marker_keeps_its_own() {
    let d = doc("a\nb\n", "a\nL", "a\nR\n");
    assert_eq!(
        d.output(),
        Output::Conflicted(
            "a\n<<<<<<< left\nL\n||||||| base\nb\n=======\nR\n>>>>>>> right\n".to_owned()
        )
    );
}

fn strings<const N: usize>(texts: [&str; N]) -> Vec<String> {
    texts.map(str::to_owned).to_vec()
}

#[test]
fn under_jj_a_conflict_refined_at_its_end_is_written_whole_with_jjs_newline_rule() {
    // Refinement splits the shared `S` off after the conflict. Outside the markers jj
    // would read it into the base too.
    let options = MergeOptions { refine: Refine::Ends, ..jj_options() };
    let d = doc_with("b", "x\nS", "y\nS", options);
    assert_eq!(d.regions().len(), 2, "refined");
    let output = conflicted(&d);
    assert_eq!(output, "<<<<<<< left\nx\nS\n||||||| base\nb\n=======\ny\nS\n>>>>>>> right");
    assert_eq!(jj_reads(&output, 2), (strings(["x\nS", "y\nS"]), strings(["b"])));
}

#[test]
fn under_jj_a_conflict_refined_at_both_ends_is_written_whole() {
    let options = MergeOptions { refine: Refine::Ends, ..jj_options() };
    let (base, left, right) = ("a\nb\nc\n", "a\nS\nx\nT\nc\n", "a\nS\ny\nT\nc\n");
    let d = doc_with(base, left, right, options);
    assert_eq!(d.regions().len(), 5, "refined");
    let output = conflicted(&d);
    assert_eq!(
        output,
        "a\n<<<<<<< left\nS\nx\nT\n||||||| base\nb\n=======\nS\ny\nT\n>>>>>>> right\nc\n"
    );
    assert_eq!(jj_reads(&output, 2), (strings([left, right]), strings([base])));
}

#[test]
fn under_git_a_refined_conflict_keeps_its_shared_lines_outside_the_markers() {
    let options = MergeOptions { refine: Refine::Ends, ..MergeOptions::default() };
    let d = doc_with("a\nb\nc\n", "a\nS\nx\nT\nc\n", "a\nS\ny\nT\nc\n", options);
    assert_eq!(
        conflicted(&d),
        "a\nS\n<<<<<<< left\nx\n||||||| base\nb\n=======\ny\n>>>>>>> right\nT\nc\n"
    );
}

#[test]
fn under_jj_a_deep_refined_conflict_is_written_whole_with_its_picked_pieces_in_every_term() {
    let options = MergeOptions { refine: Refine::Deep, ..jj_options() };
    let mut d = doc_with("a\np\nq\nz\n", "a\nX\nm\nY\nz\n", "a\nZ\nm\nW\nz\n", options);
    // Unchanged a; conflict X|Z; shared m; conflict Y|W over base p, q; unchanged z.
    assert_eq!(d.regions().len(), 5, "refined");
    assert_eq!(
        conflicted(&d),
        "a\n<<<<<<< left\nX\nm\nY\n||||||| base\np\nq\n=======\nZ\nm\nW\n>>>>>>> right\nz\n"
    );
    // A picked conflict piece is resolved text: jj reads it into every term.
    let pick = |region, side| Command::Pick {
        region: RegionIx::new(region),
        sources: vec![Source::Side(side)],
    };
    d.apply(pick(1, 0)).expect("region 1 exists");
    let picked =
        "a\n<<<<<<< left\nX\nm\nY\n||||||| base\nX\np\nq\n=======\nX\nm\nW\n>>>>>>> right\nz\n";
    assert_eq!(conflicted(&d), picked);
    // A pick of a shared piece leaves its text as every side has it: the base keeps its own.
    d.apply(pick(2, 1)).expect("region 2 exists");
    assert_eq!(conflicted(&d), picked);
}

#[test]
fn under_jj_the_endings_of_a_whole_conflict_leave_out_the_base_of_a_picked_piece() {
    let options = MergeOptions { refine: Refine::Deep, ..jj_options() };
    let mut d = doc_with("a\np\r\nq\r\nz\n", "a\nX\nm\nY\nz\n", "a\nZ\nm\nW\nz\n", options);
    assert_eq!(d.regions().len(), 5, "refined");
    // The last conflict piece holds the CRLF base lines; Y replaces them in every term.
    d.apply(Command::Pick { region: RegionIx::new(3), sources: vec![Source::Side(0)] })
        .expect("region 3 exists");
    assert_eq!(
        conflicted(&d),
        "a\n<<<<<<< left\nX\nm\nY\n||||||| base\nY\n=======\nZ\nm\nY\n>>>>>>> right\nz\n"
    );
    assert_eq!(d.output_endings(), LineEndings::Lf);
}

#[test]
fn a_lone_cr_stays() {
    let d = doc("a\rb\n", "a\rb\n", "a\rb\n");
    assert_eq!(saved(&d, OutputEnding::Lf), "a\rb\n");
    assert_eq!(saved(&d, OutputEnding::CrLf), "a\rb\r\n");
}

#[test]
fn an_empty_output_is_empty_under_every_ending() {
    let d = doc("", "", "");
    for ending in ENDINGS {
        assert_eq!(saved(&d, ending), "", "{ending:?}");
    }
}

#[test]
fn base_without_line_breaks_takes_lefts_ending_then_lf() {
    // Base is empty; both sides add the same lines, two CRLF and one LF, so left's
    // dominant ending is CRLF.
    let added = "x\r\nz\r\ny\n";
    let d = doc("", added, added);
    assert_eq!(saved(&d, OutputEnding::Keep), added);
    assert_eq!(saved(&d, OutputEnding::Base), "x\r\nz\r\ny\r\n");
    // Neither base nor left breaks a line; right adds CRLF lines.
    let d = doc("a", "a", "a\r\nb\r\n");
    assert_eq!(saved(&d, OutputEnding::Keep), "a\r\nb\r\n");
    assert_eq!(saved(&d, OutputEnding::Base), "a\nb\n");
}

#[test]
fn the_kept_outputs_endings_follow_picks_and_undo() {
    let mut d = crlf_base_lf_edit();
    assert_eq!(d.output_endings(), LineEndings::Mixed);
    d.apply(pick(1, &[Source::Base(0)])).expect("picks base");
    assert_eq!(d.output_endings(), LineEndings::CrLf);
    d.apply(Command::Undo).expect("undoes");
    assert_eq!(d.output_endings(), LineEndings::Mixed);
    assert_eq!(doc("", "", "").output_endings(), LineEndings::None);
    assert_eq!(conflict().output_endings(), LineEndings::Lf);
}

#[test]
fn an_edit_that_drops_the_cr_of_a_crlf_line_makes_it_lf() {
    let mut d = doc("a\r\nb\r\n", "a\r\nb\r\n", "a\r\nb\r\n");
    let drop = TextPatch { range: 1..2, text: String::new() };
    d.apply(Command::Edit(EditBatch(vec![drop]))).expect("edits");
    assert_eq!(d.text(), "a\nb\r\n");
    assert_eq!(d.output_endings(), LineEndings::Mixed);
    // Typing a CR back before the newline pairs them again.
    let cr = TextPatch { range: 1..1, text: "\r".to_owned() };
    d.apply(Command::Edit(EditBatch(vec![cr]))).expect("edits");
    assert_eq!(d.text(), "a\r\nb\r\n");
    assert_eq!(d.output_endings(), LineEndings::CrLf);
    // Deleting the newline of a CRLF line leaves its CR in the line.
    let newline = TextPatch { range: 2..3, text: String::new() };
    d.apply(Command::Edit(EditBatch(vec![newline]))).expect("edits");
    assert_eq!(d.text(), "a\rb\r\n");
    assert_eq!(d.output_endings(), LineEndings::CrLf);
}

#[test]
fn an_unresolved_conflict_counts_its_base_section_and_markers() {
    // The result shows L and R in LF; the saved base section is CRLF.
    let mut d = doc("a\nb\r\nc\n", "a\nL\nc\n", "a\nR\nc\n");
    assert_eq!(d.text(), "a\nL\nR\nc\n");
    assert_eq!(d.output_endings(), LineEndings::Mixed);
    d.apply(toggle(1, Source::Side(0))).expect("picks left");
    assert_eq!(d.output_endings(), LineEndings::Lf);
    // The merge marker style saves no base section.
    let merge_style = MergeOptions { marker_style: MarkerStyle::Merge, ..MergeOptions::default() };
    let d = doc_with("a\nb\r\nc\n", "a\nL\nc\n", "a\nR\nc\n", merge_style.clone());
    assert_eq!(d.output_endings(), LineEndings::Lf);
    // Left deletes the line, right's line has no newline: the result breaks no line, so
    // the markers alone hold an ending, base's first one.
    let crlf = doc_with("b\r\n", "", "R", merge_style.clone());
    assert_eq!((crlf.text(), crlf.output_endings()), ("R".to_owned(), LineEndings::CrLf));
    let lf = doc_with("b\n", "", "R", merge_style);
    assert_eq!(lf.output_endings(), LineEndings::Lf);
    // An LF base section in a CRLF file.
    let d = doc("a\r\nb\nc\r\n", "a\r\nL\r\nc\r\n", "a\r\nR\r\nc\r\n");
    assert_eq!(d.output_endings(), LineEndings::Mixed);
    // A conflict at the start: the markers are LF, as left's first line is.
    let d = doc("b\r\n", "L\n", "R\n");
    assert_eq!(d.text(), "L\nR\n");
    assert_eq!(d.output_endings(), LineEndings::Mixed);
}

#[test]
fn saved_endings_are_the_converted_outputs() {
    let d = crlf_base_lf_edit();
    let expected = [
        (OutputEnding::Keep, LineEndings::Mixed),
        (OutputEnding::Base, LineEndings::CrLf),
        (OutputEnding::Lf, LineEndings::Lf),
        (OutputEnding::CrLf, LineEndings::CrLf),
    ];
    for (ending, endings) in expected {
        assert_eq!(d.saved_endings(ending), endings, "{ending:?}");
    }
    let unbroken = doc("a", "a", "a");
    for ending in ENDINGS {
        assert_eq!(unbroken.saved_endings(ending), LineEndings::None, "{ending:?}");
    }
}
