//! Which bytes of a text are code: outside its comments and strings (spec §5, lookalike
//! characters).

use merge_core::text::Text;

use crate::language::Language;
use crate::syntax::{self, Checked, Grammar, SharedCheck, Span};

/// The most bytes that [`in_code`] parses as one chunk. A tree-sitter tree costs about 90 bytes
/// for each byte of text, so the tree of one such parse holds about 45 MB.
pub const WHOLE_PARSE_MAX_BYTES: usize = 512 * 1024;

/// The capture names, and the prefixes of their child names, that mark a comment or a string.
const LITERAL_CAPTURES: [&str; 2] = ["comment", "string"];

impl Grammar {
    /// Whether `span` lies in a comment or a string: one of its captures is `comment` or
    /// `string`, or a name under them such as `comment.documentation` or `string.escape`.
    #[must_use]
    pub fn in_comment_or_string(&self, span: Span) -> bool {
        span.captures().filter_map(|capture| self.capture_name(capture)).any(|name| {
            LITERAL_CAPTURES.iter().any(|literal| {
                name.strip_prefix(literal)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            })
        })
    }
}

/// Whether each of `points`, a line of `text` and a byte of that line, lies in code: outside
/// the comments and strings of `grammar`. YAML parses as one chunk: a block scalar has no
/// closing token, so a chunk that ends inside one parses without an error. Other grammars
/// parse a chunk of `chunk_lines` lines at a time, as [`syntax::highlight`] parses them. The
/// cuts through the last point are checked ([`syntax::checked_starts`]). From the first cut
/// that the check keeps without proof, the text parses as one chunk to its end. Only the
/// chunks that hold a point parse for spans.
/// A parse as one chunk holds at most [`WHOLE_PARSE_MAX_BYTES`]. Past that, YAML and the text
/// after an unproven cut parse a checked chunk at a time.
/// `points` come in rising order. A point past the text is code. The check stops at the cut
/// where the unproven text reaches [`syntax::UNPROVEN_BYTES`], and the points from that cut
/// on stay unclassified.
#[must_use]
pub fn in_code(
    grammar: &Grammar,
    text: &Text,
    points: &[(usize, usize)],
    chunk_lines: usize,
) -> InCode {
    classify(grammar, text, points, Chunks::Lines(chunk_lines), WHOLE_PARSE_MAX_BYTES)
}

/// [`in_code`] for the text of `check`, in the chunks of that check. The check continues
/// here through the last point, unless another use of the text checked these cuts before.
#[must_use]
pub fn in_code_shared(grammar: &Grammar, check: &SharedCheck, points: &[(usize, usize)]) -> InCode {
    classify(grammar, check.text(), points, Chunks::Shared(check), WHOLE_PARSE_MAX_BYTES)
}

/// The classes of the points that [`in_code`] classifies.
#[derive(Debug, PartialEq, Eq)]
pub struct InCode {
    /// Whether each point lies in code, in the order of the points, up to the first point
    /// at or after `unchecked`.
    pub code: Vec<bool>,
    /// The cut where the unproven text reaches [`syntax::UNPROVEN_BYTES`], when a point
    /// lies at or after it. The points from that one on stay unclassified.
    pub unchecked: Option<usize>,
}

/// Where [`classify`] gets the chunks of a text.
#[derive(Clone, Copy)]
enum Chunks<'a> {
    /// Chunks of about this many lines, with each cut through the last point checked.
    Lines(usize),
    /// The chunks of a check of each cut of the text, shared with other uses of it.
    Shared(&'a SharedCheck),
}

/// [`in_code`], with at most `whole_bytes` in a parse as one chunk.
fn classify(
    grammar: &Grammar,
    text: &Text,
    points: &[(usize, usize)],
    chunks: Chunks<'_>,
    whole_bytes: usize,
) -> InCode {
    let Some(&(last, _)) = points.last() else {
        return InCode { code: Vec::new(), unchecked: None };
    };
    let count = text.line_count();
    let (starts, past_budget) = starts_for_points(grammar, text, last, chunks, whole_bytes);
    let unchecked = past_budget.filter(|&cut| last >= cut);
    let checked = unchecked
        .map_or(points.len(), |stopped| points.partition_point(|&(line, _)| line < stopped));
    let mut parsed: Option<(usize, syntax::LineSpans)> = None;
    let code = points[..checked]
        .iter()
        .map(|&(line, byte)| {
            let Some(chunk) = starts.partition_point(|&start| start <= line).checked_sub(1) else {
                return true;
            };
            let first = starts[chunk];
            if parsed.as_ref().is_none_or(|(start, _)| *start != first) {
                let end = starts.get(chunk + 1).copied().unwrap_or(count);
                parsed = Some((first, syntax::highlight_lines(grammar, text, first..end)));
            }
            let spans = parsed.as_ref().map_or(&[][..], |(_, spans)| spans.line(line - first));
            !spans
                .iter()
                .any(|&span| span.range().contains(&byte) && grammar.in_comment_or_string(span))
        })
        .collect();
    InCode { code, unchecked }
}

/// The first line of each chunk that [`classify`] parses, through the chunk of line `last`,
/// and the cut where the unproven text reaches [`syntax::UNPROVEN_BYTES`].
fn starts_for_points(
    grammar: &Grammar,
    text: &Text,
    last: usize,
    chunks: Chunks<'_>,
    whole_bytes: usize,
) -> (Vec<usize>, Option<usize>) {
    let count = text.line_count();
    let fits = |from: usize| text.span(from..count).len() <= whole_bytes;
    if grammar.language() == &Language::Yaml.grammar() && fits(0) {
        return (vec![0], None);
    }
    let Checked { mut starts, unproven, past_budget } = match chunks {
        Chunks::Lines(chunk_lines) => {
            let starts = syntax::chunk_starts(text, chunk_lines);
            syntax::checked_starts_until(grammar, text, starts, last)
        }
        Chunks::Shared(check) => check.get_until(grammar, last),
    };
    // From an unproven cut that fits, the text parses as one chunk to its end.
    if let Some(cut) = unproven.filter(|&cut| fits(cut)) {
        starts.truncate(starts.partition_point(|&start| start < cut));
    }
    (starts, past_budget)
}

#[cfg(test)]
mod tests {
    use merge_core::testing::text;

    use super::*;
    use crate::syntax::CHUNK_LINES;

    fn rust() -> Grammar {
        Grammar::new(
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            tree_sitter_rust::INJECTIONS_QUERY,
        )
        .expect("the Rust queries compile")
    }

    const SOURCE: &str = "\
let a = 1 - 2; // x - y
let s = \"a - b\";
/* one
 - two */ let b = c - d;
/// doc - text
";

    #[test]
    fn comments_and_strings_are_not_code() {
        let points = [
            (0, 10), // the minus between 1 and 2
            (0, 20), // the minus in the line comment
            (1, 11), // the minus in the string
            (3, 1),  // the minus on the second line of the block comment
            (3, 20), // the minus between c and d
            (4, 8),  // the minus in the doc comment
        ];
        let code = in_code(&rust(), &text(SOURCE), &points, CHUNK_LINES).code;
        assert_eq!(code, [true, false, false, false, true, false]);
    }

    #[test]
    fn a_point_in_a_later_chunk_parses_that_chunk() {
        // Chunks of one line: each point's line parses alone, so a string still reads as one.
        let source = "let a = 1;\nlet b = 2;\nlet s = \"x - y\"; let c = d - e;\n";
        let code = in_code(&rust(), &text(source), &[(0, 4), (2, 11), (2, 27)], 1).code;
        assert_eq!(code, [true, false, true]);
    }

    #[test]
    fn a_comment_across_a_cut_is_no_code() {
        // Four-line chunks cut before line 4, inside the block comment over lines 2..6.
        let source = "fn a() {}\n\n/* one\n\ntwo - three\n*/\nlet b = c - d;\n";
        let code = in_code(&rust(), &text(source), &[(4, 4), (6, 10)], 4).code;
        assert_eq!(code, [false, true]);
    }

    #[test]
    fn a_shared_check_classifies_its_text_by_its_checked_chunks() {
        // Four-line chunks cut before line 4, inside the block comment over lines 2..6.
        let source = "fn a() {}\n\n/* one\n\ntwo - three\n*/\nlet b = c - d;\n";
        let check = SharedCheck::new(text(source), 4);
        let code = in_code_shared(&rust(), &check, &[(4, 4), (6, 10)]).code;
        assert_eq!(code, [false, true]);
    }

    /// Five chunks of two lines that do not parse, then a line of code. Each chunk holds a
    /// third of `UNPROVEN_BYTES` and 100 bytes more, so the unproven text reaches it at the
    /// cut at 6. On each first line, the minus in code is at byte 19, and the one in the
    /// comment at byte 29.
    fn broken_chunks() -> Text {
        let line = "      0  let a = b - c; // d - e\n// ";
        let comment = syntax::UNPROVEN_BYTES / 3 + 100 - line.len() - 1;
        let chunk = format!("{line}{}\n", "x".repeat(comment));
        text(&format!("{}let f = g - h;\n", chunk.repeat(5)))
    }

    #[test]
    fn the_points_past_the_budget_stay_unclassified() {
        let code = in_code(&rust(), &broken_chunks(), &[(2, 19), (2, 29), (6, 19), (10, 10)], 2);
        assert_eq!(code, InCode { code: vec![true, false], unchecked: Some(6) });
    }

    #[test]
    fn the_points_before_the_budget_stay_classified() {
        let check = SharedCheck::new(broken_chunks(), 2);
        let code = in_code_shared(&rust(), &check, &[(2, 19), (4, 29)]);
        assert_eq!(code, InCode { code: vec![true, false], unchecked: None });
    }

    #[test]
    fn a_shared_check_after_the_colours_keeps_the_budget() {
        let check = SharedCheck::new(broken_chunks(), 2);
        assert_eq!(check.get(&rust()).past_budget, Some(6));
        let code = in_code_shared(&rust(), &check, &[(2, 19), (10, 10)]);
        assert_eq!(code, InCode { code: vec![true], unchecked: Some(6) });
    }

    /// A function with a string of 18 000 lines, each of `width` bytes, then a minus in code
    /// on line 18 003 at byte 14.
    fn long_string(width: usize) -> Text {
        let line = format!("{}\n", "x".repeat(width));
        text(&format!(
            "fn main() {{\n    let s = \"\n{}\";\n    let a = 1 - 2;\n}}\n",
            line.repeat(18_000)
        ))
    }

    #[test]
    fn a_long_string_of_wide_lines_leaves_the_code_after_it_unchecked() {
        // The cuts fall each 2 000 lines inside the string, and none is proven. Each chunk
        // of 99-byte lines holds about 200 000 bytes, so the sum reaches the budget at the
        // sixth cut. The `let` on line 1 stays classified.
        let points = [(1, 4), (18_003, 14)];
        let code = in_code(&rust(), &long_string(99), &points, CHUNK_LINES);
        assert_eq!(code, InCode { code: vec![true], unchecked: Some(12_000) });
    }

    #[test]
    fn code_after_a_string_longer_than_four_chunks_is_classified() {
        // A valid string of 18 000 lines crosses nine cuts, so each cut stays without
        // proof. Its bytes stay far below the budget. The minus after it is code.
        let source = format!(
            "fn main() {{\n    let s = \"\n{}\";\n    let a = 1 - 2;\n}}\n",
            "x\n".repeat(18_000)
        );
        let points = [(18_003, 14)];
        let code = in_code(&rust(), &text(&source), &points, CHUNK_LINES);
        assert_eq!(code, InCode { code: vec![true], unchecked: None });
        let check = SharedCheck::new(text(&source), CHUNK_LINES);
        assert_eq!(in_code_shared(&rust(), &check, &points), code);
    }

    fn bash() -> Grammar {
        Grammar::new(
            tree_sitter_bash::LANGUAGE.into(),
            "bash",
            "(comment) @comment [(string) (raw_string)] @string",
            "",
        )
        .expect("the query compiles")
    }

    #[test]
    fn a_string_across_a_cut_is_no_code_when_the_chunk_after_parses_clean() {
        // A string over lines 0..5, then a comment. Line 3 starts at column 0 after a blank
        // line, so three-line chunks cut before it. Lines 3..6 alone parse clean: the `"` on
        // line 4 opens a string that the `"` in the comment closes.
        let source = "echo \"a\nb\n\nx \u{2013} y\n\"\n# \"\necho b \u{2013} c\n";
        let code = in_code(&bash(), &text(source), &[(3, 2), (6, 7)], 3).code;
        assert_eq!(code, [false, true]);
    }

    #[test]
    fn a_string_that_closes_after_a_cut_leaves_the_next_chunk_code() {
        // A string from line 1 closes on line 4, after the cut at line 3. The en dash on
        // line 7 is code, past the cut at line 6.
        let source = "echo a\necho \"b\n\nc\n\"\n\necho \"d\" e\nf \u{2013} g\n";
        let code = in_code(&bash(), &text(source), &[(7, 2)], 3).code;
        assert_eq!(code, [true]);
    }

    #[test]
    fn a_string_that_closes_after_the_cut_after_the_last_point_is_no_code() {
        // The string from line 1 closes on line 4, after the cut at line 3.
        let source = "echo a\necho \"x \u{2013} y\n\nz\n\"\n";
        assert_eq!(syntax::chunk_starts(&text(source), 3), [0, 3]);
        assert_eq!(in_code(&bash(), &text(source), &[(1, 8)], 3).code, [false]);
    }

    #[test]
    fn a_string_longer_than_the_check_is_no_code() {
        // A string over lines 0..16 crosses the cuts at 3, 6, 9, 12 and 15: more than
        // `CHECK_CHUNKS` chunks of three lines, so the check cannot join them.
        let source = format!("echo \"a\n{}x \u{2013} y\n\"\necho b \u{2013} c\n", "x\n".repeat(14));
        let code = in_code(&bash(), &text(&source), &[(15, 2), (17, 7)], 3).code;
        assert_eq!(code, [false, true]);
    }

    fn yaml() -> Grammar {
        Grammar::new(tree_sitter_yaml::LANGUAGE.into(), "yaml", "(block_scalar) @string", "")
            .expect("the query compiles")
    }

    #[test]
    fn a_yaml_block_scalar_across_a_cut_is_no_code() {
        // The block scalar over lines 1..12 has no closing token, so each chunk of three
        // lines parses clean. The forced cuts at 3, 6 and 9 fall inside it.
        let source = format!("note: |\n{}  &name\u{2013} value\n", "  text\n".repeat(10));
        let code = in_code(&yaml(), &text(&source), &[(11, 7)], 3).code;
        assert_eq!(code, [false]);
    }

    #[test]
    fn a_yaml_block_scalar_whose_header_ends_a_chunk_is_no_code() {
        // Lines 0..2 are comments, so the forced cut at 3 falls right after the header.
        let source = "# a\n# b\nnote: |\n  &name\u{2013} value\n";
        assert_eq!(syntax::chunk_starts(&text(source), 3), [0, 3]);
        assert_eq!(in_code(&yaml(), &text(source), &[(3, 7)], 3).code, [false]);
    }

    #[test]
    fn yaml_block_scalars_can_start_after_two_chunks_of_blank_lines() {
        let grammar = Grammar::new(
            tree_sitter_yaml::LANGUAGE.into(),
            "yaml",
            tree_sitter_yaml::HIGHLIGHTS_QUERY,
            "",
        )
        .expect("the query compiles");
        let blank_lines = CHUNK_LINES * 2;
        for header in ["|", ">"] {
            let source = format!(
                "note: {header}\n{}  &name\u{2013} value\noutside: &name\u{2013} value\n",
                "\n".repeat(blank_lines)
            );
            let points = [(blank_lines + 1, 7), (blank_lines + 2, 14)];
            assert_eq!(in_code(&grammar, &text(&source), &points, CHUNK_LINES).code, [false, true]);
        }
    }

    #[test]
    fn yaml_parses_as_one_file_up_to_the_byte_limit() {
        // The chunk [3, 4) alone holds no block scalar, so a chunked parse calls the point code.
        let source = "# a\n# b\nnote: |\n  &name\u{2013} value\n";
        let at = |limit| classify(&yaml(), &text(source), &[(3, 7)], Chunks::Lines(3), limit).code;
        assert_eq!(at(source.len()), [false]);
        assert_eq!(at(source.len() - 1), [true]);
    }

    #[test]
    fn past_the_byte_limit_a_string_longer_than_the_check_parses_a_chunk_at_a_time() {
        // As in `a_string_longer_than_the_check_is_no_code`, but the text from the unproven
        // cut on is over the limit. No chunk that holds line 15 reaches back to the `"` on
        // line 0, so line 15 parses as code.
        let source = format!("echo \"a\n{}x \u{2013} y\n\"\necho b \u{2013} c\n", "x\n".repeat(14));
        assert_eq!(classify(&bash(), &text(&source), &[(15, 2)], Chunks::Lines(3), 1).code, [true]);
        let whole = text(&source).span(0..text(&source).line_count()).len();
        assert_eq!(
            classify(&bash(), &text(&source), &[(15, 2)], Chunks::Lines(3), whole).code,
            [false]
        );
    }

    #[test]
    fn yaml_pairs_and_items_across_cuts_stay_code() {
        // Each cut falls between two pairs or two items: the points stay code.
        let source = "a: 1\nb: 2\nc: x \u{2013} y\n- d\n- e\n- f \u{2013} g\n";
        let code = in_code(&yaml(), &text(source), &[(2, 6), (5, 4)], 2).code;
        assert_eq!(code, [true, true]);
    }

    #[test]
    fn a_point_past_the_text_is_code() {
        assert_eq!(in_code(&rust(), &text(""), &[(0, 0)], CHUNK_LINES).code, [true]);
        assert_eq!(in_code(&rust(), &text("// x\n"), &[(5, 0)], CHUNK_LINES).code, [true]);
    }

    #[test]
    fn a_capture_that_only_starts_with_comment_is_code() {
        // `commentary` is no comment; `string.special` is a string.
        let grammar = Grammar::new(
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            "(identifier) @commentary (string_literal) @string.special",
            "",
        )
        .expect("the query compiles");
        let code =
            in_code(&grammar, &text("let x = \"-\";\n"), &[(0, 4), (0, 9)], CHUNK_LINES).code;
        assert_eq!(code, [true, false]);
    }
}
