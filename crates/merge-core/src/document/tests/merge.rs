use super::*;

#[test]
fn a_word_merged_region_resolves_to_its_merged_text() {
    let d = doc_with("a\nlet x = 1;\n", "a\nlet y = 1;\n", "a\nlet x = 2;\n", by_word());
    assert_eq!(d.regions()[1].kind, Kind::WordMerged);
    assert_eq!(d.resolutions()[1], Resolution::Auto);
    assert_eq!(d.output(), Output::Resolved("a\nlet y = 2;\n".to_owned()));
}

#[test]
fn word_merged_regions_around_a_conflict_each_take_their_own_text() {
    let mut d =
        doc_with("p q\nk\nr\nk\nu v\n", "P q\nk\ns\nk\nU v\n", "p Q\nk\nt\nk\nu V\n", by_word());
    let resolve_conflict =
        Command::Pick { region: RegionIx::new(2), sources: vec![Source::Side(LEFT)] };
    d.apply(resolve_conflict).unwrap();
    assert_eq!(d.output(), Output::Resolved("P Q\nk\ns\nk\nU V\n".to_owned()));
}

#[test]
fn a_word_merge_uses_the_documents_same_change_rule() {
    let keep = MergeOptions { same_change: SameChange::Keep, ..by_word() };
    let d = doc_with("x = 1;\n", "y = 2;\n", "x = 2;\n", keep);
    assert_eq!(d.regions()[0].kind, Kind::Conflict);
    let accept = doc_with("x = 1;\n", "y = 2;\n", "x = 2;\n", by_word());
    assert_eq!(accept.output(), Output::Resolved("y = 2;\n".to_owned()));
}

#[test]
fn resolved_regions_take_their_automatic_text() {
    let d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
    assert_eq!(d.output(), Output::Resolved("A\nb\nC\n".to_owned()));
    assert_eq!(d.resolutions(), [Resolution::Auto, Resolution::Auto, Resolution::Auto]);
}

#[test]
fn an_unresolved_side_without_a_final_newline_gets_the_typed_one_before_the_next() {
    assert_eq!(doc("a\nb", "a\nL", "a\nR").text(), "a\nL\nR");
    assert_eq!(doc("a\r\nb", "a\r\nL", "a\r\nR").text(), "a\r\nL\r\nR");
}

#[test]
fn an_unresolved_conflict_with_a_deleted_side_shows_the_other_side() {
    let d = doc("a\nb\nc\n", "a\nc\n", "a\nR\nc\n");
    assert_eq!(d.regions()[1].kind, Kind::Conflict);
    assert_eq!(d.text(), "a\nR\nc\n");
    assert_eq!(
        d.output().into_text(),
        "a\n<<<<<<< left\n||||||| base\nb\n=======\nR\n>>>>>>> right\nc\n"
    );
}

#[test]
fn an_unresolved_conflict_of_more_sides_shows_every_side_in_order() {
    let inputs =
        Inputs::new(vec![text("a\n"), text("b\n"), text("c\n")], vec![text("x\n"), text("x\n")])
            .expect("three sides, two bases");
    let d = MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
    assert_eq!(d.text(), "a\nb\nc\n");
    assert_eq!(d.blocks(RegionIx::new(0)), [(L, 0..2), (R, 2..4), (Source::Side(2), 4..6)]);
}

#[test]
fn same_change_on_both_sides_takes_left() {
    let d = doc("a\n", "b\n", "b\n");
    assert_eq!(d.output(), Output::Resolved("b\n".to_owned()));
}

#[test]
fn empty_inputs_have_one_empty_region() {
    let d = doc("", "", "");
    assert_eq!(d.output(), Output::Resolved(String::new()));
    assert_eq!(d.regions().len(), 1);
    assert_eq!(d.regions()[0].kind, Kind::Unchanged);
    assert_eq!(
        (d.region_bytes(RegionIx::new(0)), d.region_at_byte(ByteOffset::new(0)).get()),
        (0..0, 0)
    );
}

#[test]
fn labels_must_fit_the_merge() {
    let inputs = || three("a\n", "b\n", "c\n");
    let labels = Labels::new(vec!["l".to_owned()], vec!["b".to_owned()]);
    assert_eq!(
        MergeDocument::new(inputs(), MergeOptions::default(), labels).err(),
        Some(LabelCountError { label_sides: 1, label_bases: 1, sides: 2 })
    );
    let d = MergeDocument::new(inputs(), MergeOptions::default(), Labels::none())
        .expect("no labels fit");
    assert_eq!(d.output().into_text(), "<<<<<<<\nb\n|||||||\na\n=======\nc\n>>>>>>>\n");
}

#[test]
fn a_whitespace_only_change_keeps_the_changed_sides_bytes_line_by_line() {
    let options = MergeOptions {
        diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
        ..MergeOptions::default()
    };
    // Line 0: left changed. Line 1: right changed. Line 2: both changed, left wins.
    let d = doc_with("a\nb\nc\n", "a \nb\nc \n", "a\nb\t\nc\t\n", options);
    assert_eq!(d.regions().len(), 1);
    assert_eq!(d.output(), Output::Resolved("a \nb\t\nc \n".to_owned()));
}

#[test]
fn jj_mode_keeps_the_changed_sides_bytes_as_git_mode_does() {
    let options = MergeOptions {
        semantics: Semantics::Jj,
        diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
        ..MergeOptions::default()
    };
    let d = doc_with("a\nb\nc\n", "a \nb\nc \n", "a\nb\t\nc\t\n", options.clone());
    assert_eq!(d.regions().len(), 1);
    assert_eq!(d.output(), Output::Resolved("a \nb\t\nc \n".to_owned()));
    // jj would keep base's `a`; triad takes left's changed bytes, then right's change.
    let d = doc_with("a\nb\n", "a \nb\n", "a\nB\n", options);
    assert_eq!(d.output(), Output::Resolved("a \nB\n".to_owned()));
}

#[test]
fn sides_equal_under_the_mode_take_lefts_bytes() {
    let options = MergeOptions {
        diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
        ..MergeOptions::default()
    };
    let d = doc_with("a\nb\n", "a\nB \n", "a\nB\n", options);
    assert_eq!(d.regions()[1].kind, Kind::AllSame);
    assert_eq!(d.output(), Output::Resolved("a\nB \n".to_owned()));
}

#[test]
fn a_side_converted_to_lf_merges_cleanly_when_line_endings_are_ignored() {
    let (base, left, right) = ("a\r\nb\r\nc\r\n", "a\nb\nc\n", "a\r\nB\r\nc\r\n");
    let compare = doc_with(base, left, right, MergeOptions::default());
    assert!(
        matches!(compare.output(), Output::Conflicted(_)),
        "left changed every line by its ending"
    );
    for semantics in [Semantics::Git, Semantics::Jj] {
        let options = MergeOptions {
            semantics,
            diff: DiffOptions { line_endings: LineEndingRule::Ignore, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        // Left's endings on the lines only left changed; right's change with its own.
        assert_eq!(
            doc_with(base, left, right, options).output(),
            Output::Resolved("a\nB\r\nc\n".to_owned()),
            "{semantics:?}"
        );
    }
}

#[test]
fn sides_that_differ_only_in_case_agree_when_case_is_ignored_and_left_s_bytes_win() {
    let conflicted = doc_with("a\nb\n", "a\nC\n", "a\nc\n", MergeOptions::default());
    assert!(matches!(conflicted.output(), Output::Conflicted(_)), "C and c differ");
    for semantics in [Semantics::Git, Semantics::Jj] {
        let options = MergeOptions {
            semantics,
            diff: DiffOptions { case: CaseRule::Ignore, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        let d = doc_with("a\nb\n", "a\nC\n", "a\nc\n", options);
        assert_eq!(d.regions()[1].kind, Kind::AllSame, "{semantics:?}");
        assert_eq!(d.output(), Output::Resolved("a\nC\n".to_owned()), "{semantics:?}");
    }
}

#[test]
fn a_side_that_only_changed_case_merges_cleanly_when_case_is_ignored() {
    let (base, left, right) = ("A\nB\nC\n", "a\nb\nc\n", "A\nX\nC\n");
    let compare = doc_with(base, left, right, MergeOptions::default());
    assert!(matches!(compare.output(), Output::Conflicted(_)), "left changed every line");
    for semantics in [Semantics::Git, Semantics::Jj] {
        let options = MergeOptions {
            semantics,
            diff: DiffOptions { case: CaseRule::Ignore, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        // Left's case on the lines only left changed; right's change on the line it changed.
        assert_eq!(
            doc_with(base, left, right, options).output(),
            Output::Resolved("a\nX\nc\n".to_owned()),
            "{semantics:?}"
        );
    }
}

#[test]
fn sides_that_differ_only_in_pattern_matches_agree_and_left_s_bytes_win() {
    let (base, left, right) = ("v1 // a\nb\n", "v1 // L\nb\n", "v1 // R\nB\n");
    let conflicted = doc_with(base, left, right, MergeOptions::default());
    assert!(matches!(conflicted.output(), Output::Conflicted(_)), "the comments differ");
    for semantics in [Semantics::Git, Semantics::Jj] {
        let options = MergeOptions {
            semantics,
            diff: DiffOptions {
                patterns: crate::pattern::Patterns::new(["//.*"]).expect("valid"),
                ..DiffOptions::default()
            },
            ..MergeOptions::default()
        };
        // Line 1 compares equal on every side: left's changed bytes. Line 2: right's change.
        assert_eq!(
            doc_with(base, left, right, options).output(),
            Output::Resolved("v1 // L\nB\n".to_owned()),
            "{semantics:?}"
        );
    }
}

const DEEP_LEFT: &str = "a\nX\nm\nY\nz\n";

fn deep_inputs() -> Inputs {
    three("a\np\nq\nz\n", DEEP_LEFT, "a\nZ\nm\nW\nz\n")
}

#[test]
fn syntax_boundaries_apply_only_with_the_option_on() {
    let marked = Marked(vec![(DEEP_LEFT, node(3..5))]);
    let on =
        MergeOptions { refine: Refine::Deep, syntax_boundaries: true, ..MergeOptions::default() };
    let off = MergeOptions { syntax_boundaries: false, ..on.clone() };
    let split = [
        region(Kind::Unchanged, 0..1, 0..1, 0..1),
        region(Kind::Conflict, 1..1, 1..2, 1..2),
        region(Kind::AllSame, 1..1, 2..3, 2..3),
        region(Kind::Conflict, 1..3, 3..4, 3..4),
        region(Kind::Unchanged, 3..4, 4..5, 4..5),
    ];
    let whole = [
        region(Kind::Unchanged, 0..1, 0..1, 0..1),
        region(Kind::Conflict, 1..3, 1..4, 1..4),
        region(Kind::Unchanged, 3..4, 4..5, 4..5),
    ];
    let open = |options, boundaries: Option<&dyn Boundaries>| {
        MergeDocument::new_bounded(deep_inputs(), options, Labels::none(), boundaries)
            .expect("no labels")
            .regions()
            .to_vec()
    };
    assert_eq!(open(on.clone(), None), split, "no grammar");
    assert_eq!(open(off, Some(&marked)), split, "the option off");
    assert_eq!(open(on, Some(&marked)), whole);
}
