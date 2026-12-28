//! The part of a long line that a top pane draws (spec §5, Long lines). A pane shows a few
//! hundred columns of a line that can hold millions, so it expands and shapes only the bytes
//! around them. [`measure`] finds where the columns of each long line lie, off the UI thread,
//! and [`LongLine::part`] then gives the bytes of a range of columns without a read of the line.

use std::ops::Range;

use unicode_bidi::{BidiClass, bidi_class};

use crate::highlight::CellSpans;
use crate::tabs::{self, Drawing};

/// A line of at least this many bytes, its ending included, is long. The editors take the
/// same limit.
pub const LONG_LINE_BYTES: usize = 2048;
/// The bytes between the known columns of a long line.
const CHECKPOINT_BYTES: usize = 1024;
/// The most characters other than printable ASCII whose widths a long line asks for.
const MAX_OTHERS: usize = 128;
/// The bytes of the longest UTF-8 character.
const MAX_CHAR_BYTES: usize = 4;

/// The start of a character and the column where it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Checkpoint {
    byte: usize,
    column: usize,
}

/// Where the columns of one long line lie. Each of its characters fills whole columns when
/// the font draws each of [`Self::others`] one column wide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LongLine {
    line: usize,
    /// In order, the first at the start of the line.
    checkpoints: Vec<Checkpoint>,
    others: Vec<char>,
}

/// Some bytes of a line, between characters, and the column where they start to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub bytes: Range<usize>,
    pub column: usize,
}

/// The columns of a text's lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Measured {
    /// The columns of the widest line; 0 without lines.
    pub widest: usize,
    /// The long lines whose characters can all fill whole columns, in order.
    pub long: Vec<LongLine>,
}

/// Measure `lines`, each with its ending, as they draw for `drawing`. This reads each line.
#[must_use]
pub fn measure<'a>(lines: impl Iterator<Item = &'a str>, drawing: Drawing) -> Measured {
    lines.enumerate().fold(Measured::default(), |mut measured, (n, line)| {
        measured.widest = measured.widest.max(tabs::columns(line, drawing));
        if line.len() >= LONG_LINE_BYTES {
            measured.long.extend(LongLine::of(n, line, drawing));
        }
        measured
    })
}

impl LongLine {
    /// The columns of `text`, line `line`; `None` when a character of it can be other than
    /// one column wide in a monospace font.
    fn of(line: usize, text: &str, drawing: Drawing) -> Option<Self> {
        let mut checkpoints = vec![Checkpoint { byte: 0, column: 0 }];
        let mut others = Vec::new();
        let mut column = 0;
        for (byte, c) in tabs::body(text).char_indices() {
            if byte >= checkpoints.len() * CHECKPOINT_BYTES {
                checkpoints.push(Checkpoint { byte, column });
            }
            let drawn = tabs::drawn(c, column, drawing);
            column += drawn.columns;
            if let Some(other) = drawn.character.filter(|c| !c.is_ascii())
                && !others.contains(&other)
            {
                if others.len() == MAX_OTHERS || !can_fill_a_column(other) {
                    return None;
                }
                others.push(other);
            }
        }
        Some(Self { line, checkpoints, others })
    }

    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    /// The characters other than printable ASCII that the line draws, each one time.
    #[must_use]
    pub fn others(&self) -> &[char] {
        &self.others
    }

    /// The bytes that hold `columns` of the line, which is `len` bytes long. The part starts
    /// and ends at a checkpoint, so a short scroll keeps the same part.
    #[must_use]
    pub fn part(&self, columns: &Range<usize>, len: usize) -> Part {
        let first =
            self.checkpoints.partition_point(|c| c.column <= columns.start).saturating_sub(1);
        let Checkpoint { byte, column } = self.checkpoints[first];
        let end = self.checkpoints.partition_point(|c| c.column < columns.end);
        Part { bytes: byte..self.checkpoints.get(end).map_or(len, |c| c.byte), column }
    }
}

impl Part {
    /// All of `text`.
    #[must_use]
    pub fn whole(text: &str) -> Self {
        Self { bytes: 0..text.len(), column: 0 }
    }

    /// The first bytes of `text`, enough to fill `columns` columns: the part of an unscrolled
    /// line whose columns are not known.
    #[must_use]
    pub fn first(text: &str, columns: usize) -> Self {
        let end = columns
            .saturating_mul(MAX_CHAR_BYTES)
            .checked_next_multiple_of(CHECKPOINT_BYTES)
            .unwrap_or(usize::MAX);
        let end =
            if end >= tabs::body(text).len() { text.len() } else { text.floor_char_boundary(end) };
        Self { bytes: 0..end, column: 0 }
    }

    /// Whether this part, the first bytes of `text`, draws in the same place with and without
    /// the rest of `text`, by the Unicode bidirectional algorithm. The first strong character
    /// of a line sets its direction. A pane draws each bidirectional control as its code
    /// point, so a control moves no text.
    #[must_use]
    pub fn stands_alone(&self, text: &str) -> bool {
        let start = &text[self.bytes.clone()];
        let runs_left_to_right = || {
            !start.chars().any(runs_right_to_left)
                && (start.chars().any(|c| bidi_class(c) == BidiClass::L) || text.is_ascii())
        };
        self.bytes.end == text.len() || runs_left_to_right()
    }

    /// The piece of `range`, in bytes of the line, that lies in this part, in bytes of the part.
    #[must_use]
    pub fn clip(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let start = range.start.max(self.bytes.start);
        let end = range.end.min(self.bytes.end);
        (start < end).then(|| start - self.bytes.start..end - self.bytes.start)
    }

    /// The pieces of `spans` that lie in this part.
    #[must_use]
    pub fn spans(&self, spans: &CellSpans) -> CellSpans {
        match spans {
            CellSpans::None => CellSpans::None,
            CellSpans::WholeLine => CellSpans::WholeLine,
            CellSpans::Ranges(ranges) => {
                CellSpans::Ranges(ranges.iter().filter_map(|range| self.clip(range)).collect())
            }
        }
    }
}

/// Whether monospace fonts can draw `c` one column wide: Latin, Greek, Cyrillic, punctuation,
/// currency, arrows and box drawing. Combining marks, wide scripts, emoji and scripts that
/// join or run right to left cannot.
fn can_fill_a_column(c: char) -> bool {
    matches!(c,
        '\u{00A0}'..='\u{00AC}'
        | '\u{00AE}'..='\u{024F}'
        | '\u{0370}'..='\u{0482}'
        | '\u{048A}'..='\u{052F}'
        | '\u{1E00}'..='\u{1EFF}'
        | '\u{2010}'..='\u{2027}'
        | '\u{2030}'..='\u{205E}'
        | '\u{20A0}'..='\u{20C0}'
        | '\u{2190}'..='\u{21FF}'
        | '\u{2500}'..='\u{259F}')
}

/// Whether `c` is right-to-left or moves the text around it: a letter of a right-to-left
/// script, or an Arabic digit.
fn runs_right_to_left(c: char) -> bool {
    !c.is_ascii() && matches!(bidi_class(c), BidiClass::R | BidiClass::AL | BidiClass::AN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Drawing = Drawing { tab_width: 4, whitespace: false };
    const SHOWN: Drawing = Drawing { tab_width: 4, whitespace: true };

    fn long(text: &str, drawing: Drawing) -> LongLine {
        let measured = measure([text].into_iter(), drawing);
        <[LongLine; 1]>::try_from(measured.long).expect("one long line")[0].clone()
    }

    #[test]
    fn only_lines_of_the_limit_are_long_and_each_counts_for_the_widest() {
        let limit = format!("{}\n", "x".repeat(2047));
        let below = format!("{}\n", "x".repeat(2046));
        let measured = measure([below.as_str(), &limit, "a\tb\n"].into_iter(), PLAIN);
        assert_eq!(measured.widest, 2047);
        assert_eq!(measured.long.iter().map(LongLine::line).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn a_part_of_ascii_runs_between_the_kib_marks_around_its_columns() {
        let text = format!("{}\n", "x".repeat(10_000));
        let line = long(&text, PLAIN);
        let part = |columns| line.part(&columns, text.len());
        assert_eq!(part(0..100), Part { bytes: 0..1024, column: 0 });
        assert_eq!(part(1024..2048), Part { bytes: 1024..2048, column: 1024 });
        assert_eq!(part(1023..2049), Part { bytes: 0..3072, column: 0 });
        // The last part takes the ending.
        assert_eq!(part(9_900..10_100), Part { bytes: 9216..10_001, column: 9216 });
        assert_eq!(part(50_000..50_100), Part { bytes: 9216..10_001, column: 9216 });
    }

    #[test]
    fn tabs_and_wide_utf8_move_the_columns_from_the_bytes() {
        // Each `é\t` takes 3 bytes and 4 columns. 1024 lies inside the é at 1023..1025, so the
        // mark goes to the tab at 1025, column 341 * 4 + 1.
        let text = "é\t".repeat(1000);
        let line = long(&text, PLAIN);
        assert_eq!(line.part(&(1365..1366), text.len()), Part { bytes: 1025..2048, column: 1365 });
        assert_eq!(line.others(), ['é']);
    }

    #[test]
    fn an_invisible_character_fills_the_columns_of_its_code_point() {
        // U+202E takes 3 bytes and draws as the 6 columns of `U+202E`.
        let text = format!("\u{202E}{}", "x".repeat(3000));
        let line = long(&text, PLAIN);
        assert_eq!(line.part(&(1027..1028), text.len()), Part { bytes: 1024..2048, column: 1027 });
        assert_eq!(line.others(), &[] as &[char]);
    }

    #[test]
    fn shown_whitespace_asks_for_the_widths_of_its_symbols() {
        let text = "a \t".repeat(1000);
        assert_eq!(long(&text, PLAIN).others(), &[] as &[char]);
        assert_eq!(long(&text, SHOWN).others(), ['·', '→']);
    }

    #[test]
    fn a_line_with_a_character_off_the_columns_has_no_known_columns() {
        for odd in ["漢", "😀", "e\u{0301}", "\u{0628}"] {
            let text = format!("{}{odd}", "x".repeat(3000));
            assert_eq!(measure([text.as_str()].into_iter(), PLAIN).long, [], "{odd}");
        }
    }

    #[test]
    fn the_first_part_ends_between_characters_and_takes_a_near_ending() {
        // 256 columns take up to 1024 bytes, which end inside the é at 1023..1025.
        let text = format!("x{}\r\n", "é".repeat(2000));
        assert_eq!(Part::first(&text, 256), Part { bytes: 0..1023, column: 0 });
        // 4096 bytes reach the ending at 4001.
        assert_eq!(Part::first(&text, 1024), Part { bytes: 0..4003, column: 0 });
    }

    #[test]
    fn a_start_stands_alone_when_the_rest_cannot_move_it() {
        const HEBREW: &str = "שלום";
        const LATIN: &str = "abc";
        for (start, rest, alone) in [
            // The first strong character gives the line its direction.
            ("{\"a\": 1", HEBREW, true),
            ("漢字 1", HEBREW, true),
            ("1, 2 ", HEBREW, false),
            ("😀 ", HEBREW, false),
            // U+0345 is alphabetic, but its class is a nonspacing mark.
            ("1\u{0345} ", HEBREW, false),
            // Letters and Arabic digits that run right to left can continue in the rest.
            ("a = \"שלום\"", LATIN, false),
            ("مرحبا", LATIN, false),
            ("\u{10D00}", LATIN, false),
            ("a ٠١ ", LATIN, false),
            // No ASCII character runs right to left.
            ("1, 2 ", "3, 4", true),
            ("1, 2 ", LATIN, true),
        ] {
            let text = format!("{start}{rest}");
            let part = Part { bytes: 0..start.len(), column: 0 };
            assert_eq!(part.stands_alone(&text), alone, "{text}");
            assert!(Part::whole(&text).stands_alone(&text), "{text}");
        }
    }

    #[test]
    fn a_clipped_range_is_in_bytes_of_the_part() {
        let part = Part { bytes: 100..200, column: 100 };
        assert_eq!(part.clip(&(90..110)), Some(0..10));
        assert_eq!(part.clip(&(150..250)), Some(50..100));
        assert_eq!(part.clip(&(0..300)), Some(0..100));
        assert_eq!(part.clip(&(50..100)), None);
        assert_eq!(part.clip(&(200..210)), None);
        let spans = CellSpans::Ranges(vec![0..50, 90..110, 199..300]);
        assert_eq!(part.spans(&spans), CellSpans::Ranges(vec![0..10, 99..100]));
    }
}
