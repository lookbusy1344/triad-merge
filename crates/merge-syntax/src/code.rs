//! Which bytes of a text are code: outside its comments and strings (spec §5, lookalike
//! characters).

use merge_core::text::Text;

use crate::syntax::{self, Grammar, Span};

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
/// the comments and strings of `grammar`. The text parses a chunk of `chunk_lines` lines at a
/// time, as [`syntax::highlight`] parses it. The cuts of the chunks through the last point
/// are checked ([`syntax::clean_starts`]), and only the chunks that hold a point parse for
/// spans.
/// `points` come in rising order. A point past the text is code.
#[must_use]
pub fn in_code(
    grammar: &Grammar,
    text: &Text,
    points: &[(usize, usize)],
    chunk_lines: usize,
) -> Vec<bool> {
    if points.is_empty() {
        return Vec::new();
    }
    let count = text.line_count();
    let last = points.last().map_or(0, |&(line, _)| line);
    let starts = syntax::clean_starts(grammar, text, syntax::chunk_starts(text, chunk_lines), last);
    let mut parsed: Option<(usize, syntax::LineSpans)> = None;
    points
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
        .collect()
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
        let code = in_code(&rust(), &text(SOURCE), &points, CHUNK_LINES);
        assert_eq!(code, [true, false, false, false, true, false]);
    }

    #[test]
    fn a_point_in_a_later_chunk_parses_that_chunk() {
        // Chunks of one line: each point's line parses alone, so a string still reads as one.
        let source = "let a = 1;\nlet b = 2;\nlet s = \"x - y\"; let c = d - e;\n";
        let code = in_code(&rust(), &text(source), &[(0, 4), (2, 11), (2, 27)], 1);
        assert_eq!(code, [true, false, true]);
    }

    #[test]
    fn a_comment_across_a_cut_is_no_code() {
        // Four-line chunks cut before line 4, inside the block comment over lines 2..6.
        let source = "fn a() {}\n\n/* one\n\ntwo - three\n*/\nlet b = c - d;\n";
        let code = in_code(&rust(), &text(source), &[(4, 4), (6, 10)], 4);
        assert_eq!(code, [false, true]);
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
        let code = in_code(&bash(), &text(source), &[(3, 2), (6, 7)], 3);
        assert_eq!(code, [false, true]);
    }

    #[test]
    fn a_string_that_closes_after_a_cut_leaves_the_next_chunk_code() {
        // A string from line 1 closes on line 4, after the cut at line 3. The en dash on
        // line 7 is code, past the cut at line 6.
        let source = "echo a\necho \"b\n\nc\n\"\n\necho \"d\" e\nf \u{2013} g\n";
        let code = in_code(&bash(), &text(source), &[(7, 2)], 3);
        assert_eq!(code, [true]);
    }

    #[test]
    fn a_string_that_closes_after_the_cut_after_the_last_point_is_no_code() {
        // The string from line 1 closes on line 4, after the cut at line 3.
        let source = "echo a\necho \"x \u{2013} y\n\nz\n\"\n";
        assert_eq!(syntax::chunk_starts(&text(source), 3), [0, 3]);
        assert_eq!(in_code(&bash(), &text(source), &[(1, 8)], 3), [false]);
    }

    #[test]
    fn a_point_past_the_text_is_code() {
        assert_eq!(in_code(&rust(), &text(""), &[(0, 0)], CHUNK_LINES), [true]);
        assert_eq!(in_code(&rust(), &text("// x\n"), &[(5, 0)], CHUNK_LINES), [true]);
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
        let code = in_code(&grammar, &text("let x = \"-\";\n"), &[(0, 4), (0, 9)], CHUNK_LINES);
        assert_eq!(code, [true, false]);
    }
}
