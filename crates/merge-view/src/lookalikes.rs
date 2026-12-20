//! The lookalike characters a pane marks (spec §5): the letters and digits of
//! [`merge_core::lookalike::in_line`] in each text, and its punctuation in code. A line's
//! marks depend on that line alone, so a pane finds the marks of the lines it shows.

use std::ops::Range;

use merge_core::lookalike::{self, Lookalike};
use merge_syntax::language::Language;

/// The lookalike characters that a text marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marking {
    /// The letters and digits: prose and plain text, where dashes and curly quotes are usual.
    Letters,
    /// The letters, digits and punctuation: code, its comments and strings included.
    All,
}

impl Marking {
    /// The marking of a text in `language`: code marks all, and prose and plain text mark
    /// the letters and digits.
    #[must_use]
    pub fn of(language: Option<Language>) -> Self {
        if language.is_some_and(|language| !language.is_prose()) {
            Self::All
        } else {
            Self::Letters
        }
    }

    /// The marked characters in the parts of a line of `line_len` bytes that `bytes` touches,
    /// in bytes of the line, in byte order. `text` holds the bytes of the line from `offset`:
    /// at least [`lookalike::window`] of `bytes`, from a character boundary.
    pub fn in_window(
        self,
        text: &str,
        offset: usize,
        line_len: usize,
        bytes: Range<usize>,
    ) -> impl Iterator<Item = Range<usize>> {
        self.kept(lookalike::in_window(text, offset, line_len, bytes))
    }

    fn kept(self, marks: Vec<(Range<usize>, Lookalike)>) -> impl Iterator<Item = Range<usize>> {
        marks
            .into_iter()
            .filter(move |(_, kind)| self == Self::All || *kind == Lookalike::Letter)
            .map(|(bytes, _)| bytes)
    }

    /// The marked characters of `line`, in bytes of the line, in byte order.
    pub fn line(self, line: &str) -> impl Iterator<Item = Range<usize>> {
        self.kept(lookalike::in_line(line))
    }
}

#[cfg(test)]
#[expect(clippy::single_range_in_vec_init, reason = "a line can hold one mark")]
mod tests {
    use super::*;

    /// Cyrillic а at bytes 7..9, an en dash in code at 18..21, and one in a comment at 30..33.
    const LINE: &str = "    is_\u{0430}dmin = a \u{2013} b; // a \u{2013} b\n";

    fn marks(marking: Marking, line: &str) -> Vec<Range<usize>> {
        marking.line(line).collect()
    }

    #[test]
    fn code_marks_letters_and_punctuation_in_comments_too() {
        assert_eq!(marks(Marking::All, LINE), [7..9, 18..21, 30..33]);
    }

    #[test]
    fn prose_and_plain_text_mark_letters_alone() {
        assert_eq!(marks(Marking::Letters, LINE), [7..9]);
    }

    #[test]
    fn text_in_another_script_takes_no_mark() {
        assert_eq!(marks(Marking::All, "    // проверка\n"), Vec::<Range<usize>>::new());
    }

    #[test]
    fn a_language_of_code_marks_all_and_prose_or_none_marks_letters() {
        assert_eq!(Marking::of(Some(Language::Rust)), Marking::All);
        assert_eq!(Marking::of(Some(Language::Yaml)), Marking::All);
        assert_eq!(Marking::of(Some(Language::Markdown)), Marking::Letters);
        assert_eq!(Marking::of(Some(Language::Html)), Marking::Letters);
        assert_eq!(Marking::of(None), Marking::Letters);
    }
}
