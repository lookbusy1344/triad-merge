//! The lookalike characters a pane marks (spec §5): the letters and digits of
//! [`merge_core::lookalike::in_line`] everywhere, and its punctuation only in code.

use std::ops::Range;

use merge_core::lookalike::{self, Lookalike};
use merge_core::text::Text;
use merge_syntax::code::{self, InCode};
use merge_syntax::syntax::{CHUNK_LINES, Grammar, SharedCheck};

/// One marked character.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    line: usize,
    /// The byte where the line starts in the text.
    line_start: usize,
    /// The character's bytes in its line.
    bytes: Range<usize>,
}

impl Mark {
    fn text_bytes(&self) -> Range<usize> {
        self.line_start + self.bytes.start..self.line_start + self.bytes.end
    }
}

/// The marked characters of one text, in byte order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lookalikes {
    marks: Vec<Mark>,
    /// The line from which the punctuation is not checked.
    punctuation_unchecked: Option<usize>,
}

impl Lookalikes {
    /// The marks of `text`. `code` is the grammar of a language of code: punctuation is
    /// marked only with one, and only outside its comments and strings. Prose and plain text
    /// give none.
    #[must_use]
    pub fn find(text: &Text, code: Option<&Grammar>) -> Self {
        Self::find_by(text, code, |grammar, points| {
            code::in_code(grammar, text, points, CHUNK_LINES)
        })
    }

    /// [`Lookalikes::find`] for the text of `check`. The punctuation takes the chunks of that
    /// check, which other uses of the text share.
    #[must_use]
    pub fn find_shared(check: &SharedCheck, code: Option<&Grammar>) -> Self {
        Self::find_by(check.text(), code, |grammar, points| {
            code::in_code_shared(grammar, check, points)
        })
    }

    /// The marks of `text`. `in_code` tells, under the grammar of `code`, whether each
    /// point of punctuation lies in code.
    fn find_by(
        text: &Text,
        code: Option<&Grammar>,
        in_code: impl FnOnce(&Grammar, &[(usize, usize)]) -> InCode,
    ) -> Self {
        if text.content().is_ascii() {
            return Self::default();
        }
        let mut letters = Vec::new();
        let mut punctuation = Vec::new();
        let mut line_start = 0;
        for (line, content) in text.lines().enumerate() {
            for (bytes, kind) in lookalike::in_line(content) {
                let mark = Mark { line, line_start, bytes };
                match kind {
                    Lookalike::Letter => letters.push(mark),
                    Lookalike::Punctuation => punctuation.push(mark),
                }
            }
            line_start += content.len();
        }
        let mut punctuation_unchecked = None;
        if let Some(grammar) = code.filter(|_| !punctuation.is_empty()) {
            let points: Vec<_> = punctuation.iter().map(|m| (m.line, m.bytes.start)).collect();
            let classes = in_code(grammar, &points);
            punctuation_unchecked = classes.unchecked;
            // `zip` drops the unclassified points after the last class.
            punctuation = punctuation
                .into_iter()
                .zip(classes.code)
                .filter(|(_, code)| *code)
                .map(|(mark, _)| mark)
                .collect();
        } else {
            punctuation.clear();
        }
        let mut marks = letters;
        marks.append(&mut punctuation);
        marks.sort_unstable_by_key(|mark| (mark.line, mark.bytes.start));
        Self { marks, punctuation_unchecked }
    }

    /// The line from which the punctuation is not checked, and so not marked: the check of
    /// the unproven text before it reaches `merge_syntax::syntax::UNPROVEN_BYTES`.
    /// None when each punctuation mark is checked.
    #[must_use]
    pub const fn punctuation_unchecked(&self) -> Option<usize> {
        self.punctuation_unchecked
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// The marked characters of line `n`, in bytes of the line.
    pub fn line(&self, n: usize) -> impl Iterator<Item = Range<usize>> + '_ {
        let first = self.marks.partition_point(|mark| mark.line < n);
        self.marks[first..]
            .iter()
            .take_while(move |mark| mark.line == n)
            .map(|mark| mark.bytes.clone())
    }

    /// Every marked character, in bytes of the text.
    pub fn bytes(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.marks.iter().map(Mark::text_bytes)
    }

    /// The marked characters of lines `lines`, in bytes of the text.
    pub fn in_lines(&self, lines: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
        let first = self.marks.partition_point(|mark| mark.line < lines.start);
        let last = self.marks.partition_point(|mark| mark.line < lines.end);
        self.marks[first..last.max(first)].iter().map(Mark::text_bytes)
    }
}

#[cfg(test)]
#[expect(clippy::single_range_in_vec_init, reason = "a line can hold one mark")]
mod tests {

    use merge_core::testing::text;
    use merge_syntax::language::Language;

    use super::*;

    fn rust() -> Grammar {
        Grammar::new(
            Language::Rust.grammar(),
            "rust",
            "[(line_comment) (block_comment)] @comment (string_literal) @string",
            "",
        )
        .expect("the query compiles")
    }

    /// Line 1 holds Cyrillic а (bytes 7..9), an en dash in code (18..21) and one in a comment.
    /// Line 2 holds a Russian comment, which no mark reaches.
    const SOURCE: &str =
        "fn main() {\n    is_\u{0430}dmin = a \u{2013} b; // a \u{2013} b\n    // проверка\n}\n";
    const LINE_1: usize = 12;

    #[test]
    fn code_marks_letters_and_its_punctuation_outside_comments() {
        let marks = Lookalikes::find(&text(SOURCE), Some(&rust()));
        assert_eq!(marks.line(1).collect::<Vec<_>>(), [7..9, 18..21]);
        assert_eq!(marks.line(2).count(), 0);
        assert_eq!(
            marks.bytes().collect::<Vec<_>>(),
            [LINE_1 + 7..LINE_1 + 9, LINE_1 + 18..LINE_1 + 21]
        );
    }

    #[test]
    fn a_shared_check_marks_punctuation_outside_comments() {
        let check = SharedCheck::new(text(SOURCE), CHUNK_LINES);
        let marks = Lookalikes::find_shared(&check, Some(&rust()));
        assert_eq!(marks.line(1).collect::<Vec<_>>(), [7..9, 18..21]);
    }

    #[test]
    fn punctuation_past_the_budget_is_unmarked_and_letters_stay_marked() {
        // Five chunks of two lines. Each first line does not parse and holds Cyrillic а and
        // an en dash in code. Each chunk holds a third of the budget and 100 bytes more, so
        // the unproven text reaches it at the cut at 6.
        let line = "      0  let is_\u{0430}dmin = b \u{2013} c;\n// ";
        let comment = merge_syntax::syntax::UNPROVEN_BYTES / 3 + 100 - line.len() - 1;
        let source = format!("{line}{}\n", "x".repeat(comment)).repeat(5);
        let check = SharedCheck::new(text(&source), 2);
        let marks = Lookalikes::find_shared(&check, Some(&rust()));
        let counts: Vec<usize> = (0..10).step_by(2).map(|n| marks.line(n).count()).collect();
        assert_eq!(counts, [2, 2, 2, 1, 1]);
        assert_eq!(marks.punctuation_unchecked(), Some(6));
    }

    #[test]
    fn checked_punctuation_has_no_unchecked_line() {
        let marks = Lookalikes::find(&text(SOURCE), Some(&rust()));
        assert_eq!(marks.punctuation_unchecked(), None);
    }

    #[test]
    fn prose_and_plain_text_mark_letters_alone() {
        let marks = Lookalikes::find(&text(SOURCE), None);
        assert_eq!(marks.line(1).collect::<Vec<_>>(), [7..9]);
    }

    #[test]
    fn marks_come_in_byte_order_across_lines() {
        // An en dash in code on line 0, then Cyrillic о on line 1, then an en dash before
        // Cyrillic а on line 2.
        let source = "let a = b \u{2013} c;\nlet x_\u{043E} = 1;\nlet y = 1 \u{2013} x_\u{0430};\n";
        let marks = Lookalikes::find(&text(source), Some(&rust()));
        let lines: Vec<Vec<_>> = (0..3).map(|n| marks.line(n).collect()).collect();
        assert_eq!(lines, [vec![10..13], vec![6..8], vec![10..13, 16..18]]);
        let starts = [0, 17, 31];
        let bytes: Vec<_> = marks.bytes().collect();
        assert_eq!(
            bytes,
            [
                starts[0] + 10..starts[0] + 13,
                starts[1] + 6..starts[1] + 8,
                starts[2] + 10..starts[2] + 13,
                starts[2] + 16..starts[2] + 18,
            ]
        );
    }
}
