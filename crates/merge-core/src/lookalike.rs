//! Characters other than ASCII that look like ASCII characters (spec §5), and the rules that
//! keep text in another script unmarked.

mod table;

use std::ops::Range;

use table::LOOKALIKES;

/// What a lookalike stands in for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookalike {
    /// A letter or digit, such as Cyrillic `а` for `a`.
    Letter,
    /// Any other character, such as the en dash for `-` or `’` for `'`.
    Punctuation,
}

/// The ASCII text that a lookalike looks like, and the Unicode name of the lookalike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resemblance {
    /// The prototype of `confusables.txt`, such as `a` for Cyrillic `а` or `lj` for `ǉ`.
    pub ascii: &'static str,
    /// Such as `CYRILLIC SMALL LETTER A`.
    pub name: &'static str,
}

/// What `c` looks like, when it is a lookalike.
#[must_use]
pub fn resemblance(c: char) -> Option<Resemblance> {
    if c.is_ascii() {
        return None;
    }
    let at = LOOKALIKES.binary_search_by_key(&c, |&(lookalike, _, _)| lookalike).ok()?;
    let (_, ascii, name) = LOOKALIKES[at];
    Some(Resemblance { ascii, name })
}

/// Whether `c` is a lookalike, and of which kind.
#[must_use]
pub fn classify(c: char) -> Option<Lookalike> {
    resemblance(c)
        .map(|_| if c.is_alphanumeric() { Lookalike::Letter } else { Lookalike::Punctuation })
}

/// The lookalikes of `line` to mark, in byte order (spec §5). A letter or digit is left out
/// when its word is text in another script, or when it is in a word of lookalikes alone on a
/// line that holds such a word. Every other lookalike is listed: the caller keeps the
/// punctuation only in code.
#[must_use]
pub fn in_line(line: &str) -> Vec<(Range<usize>, Lookalike)> {
    in_range(line, 0..line.len())
}

/// The bytes of a part of a line that the word rule reads alone.
pub const PART_BYTES: usize = 4096;

/// The lookalikes to mark in the parts of `line` that `bytes` touches, in byte order. A
/// line of [`PART_BYTES`] or less is one part. A longer line has a part from each multiple of
/// [`PART_BYTES`]: it starts at the first character outside a word in the [`PART_BYTES`]
/// from that multiple, or at the multiple when a word fills them. The cost thus follows the
/// size of `bytes`, not the length of the line. A range past the line gives its last part.
#[must_use]
pub fn in_range(line: &str, bytes: Range<usize>) -> Vec<(Range<usize>, Lookalike)> {
    in_window(line, 0, line.len(), bytes)
}

/// The bytes of a line of `line_len` bytes that [`in_window`] must hold to give the marks of
/// `bytes`: at most four parts and a character more.
#[must_use]
pub fn window(line_len: usize, bytes: Range<usize>) -> Range<usize> {
    let end = bytes.end.min(line_len);
    let start = bytes.start.min(end);
    let first = (start / PART_BYTES).saturating_sub(1) * PART_BYTES;
    let last = ((end / PART_BYTES + 2) * PART_BYTES + MAX_CHAR_BYTES).min(line_len);
    first..last
}

/// The bytes of the longest UTF-8 character.
const MAX_CHAR_BYTES: usize = 4;

/// [`in_range`] for a line of `line_len` bytes of which `text` holds the bytes from `offset`:
/// at least [`window`] of `bytes`, from a character boundary. The marks are in bytes of the
/// line.
#[must_use]
pub fn in_window(
    text: &str,
    offset: usize,
    line_len: usize,
    bytes: Range<usize>,
) -> Vec<(Range<usize>, Lookalike)> {
    let line = Window { text, offset, line_len };
    let end = bytes.end.min(line_len);
    let start = bytes.start.min(end);
    let mut part = start / PART_BYTES;
    if line.part_start(part) > start {
        part -= 1;
    }
    let mut marks = Vec::new();
    loop {
        let from = line.part_start(part);
        let to = line.part_start(part + 1);
        let shift = |bytes: Range<usize>| from + bytes.start..from + bytes.end;
        marks.extend(
            in_part(&text[from - offset..to - offset])
                .into_iter()
                .map(|(bytes, kind)| (shift(bytes), kind)),
        );
        if to >= end {
            return marks;
        }
        part += 1;
    }
}

/// The bytes of a line of `line_len` bytes from `offset`.
struct Window<'a> {
    text: &'a str,
    offset: usize,
    line_len: usize,
}

impl Window<'_> {
    /// The first byte of part `part`, as [`in_range`] cuts it: the end of the line for a part
    /// past it.
    fn part_start(&self, part: usize) -> usize {
        let multiple = part * PART_BYTES;
        if part == 0 {
            return 0;
        }
        if multiple >= self.line_len {
            return self.line_len;
        }
        let from = self.text.ceil_char_boundary(multiple - self.offset);
        let limit = multiple - self.offset + PART_BYTES;
        let at = self.text[from..]
            .char_indices()
            .take_while(|&(at, _)| from + at < limit)
            .find(|&(_, c)| !in_word(c))
            .map_or(from, |(at, _)| from + at);
        self.offset + at
    }
}

/// The lookalikes of one part of a line to mark, in bytes of the part.
fn in_part(line: &str) -> Vec<(Range<usize>, Lookalike)> {
    if line.is_ascii() {
        return Vec::new();
    }
    let foreign_line = words(line).any(|word| word.kind == WordKind::Foreign);
    let mut marks = Vec::new();
    let mut words = words(line).peekable();
    for (at, c) in line.char_indices() {
        let Some(kind) = classify(c) else {
            continue;
        };
        while words.next_if(|word| word.range.end <= at).is_some() {}
        let word = words.peek().filter(|word| word.range.start <= at);
        let marked = match kind {
            Lookalike::Punctuation => true,
            Lookalike::Letter => word.is_some_and(|word| match word.kind {
                WordKind::Mixed => true,
                WordKind::Foreign => false,
                WordKind::Lookalikes => !foreign_line,
            }),
        };
        if marked {
            marks.push((at..at + c.len_utf8(), kind));
        }
    }
    marks
}

/// A run of letters, digits and `_`.
struct Word {
    range: Range<usize>,
    kind: WordKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WordKind {
    /// Holds ASCII, or nothing other than ASCII that is not a lookalike.
    Mixed,
    /// Holds no ASCII, and a letter or digit other than ASCII that is not a lookalike.
    Foreign,
    /// Holds lookalikes alone.
    Lookalikes,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The words of `line` that hold a character other than ASCII, in byte order.
fn words(line: &str) -> impl Iterator<Item = Word> + '_ {
    let mut chars = line.char_indices().peekable();
    std::iter::from_fn(move || {
        loop {
            let (start, first) = chars.find(|&(_, c)| in_word(c))?;
            let mut end = start + first.len_utf8();
            let (mut ascii, mut other, mut lookalike) = (false, false, false);
            let mut take = |c: char| {
                if c.is_ascii() {
                    ascii = true;
                } else if classify(c).is_some() {
                    lookalike = true;
                } else {
                    other = true;
                }
            };
            take(first);
            while let Some((at, c)) = chars.next_if(|&(_, c)| in_word(c)) {
                take(c);
                end = at + c.len_utf8();
            }
            if !other && !lookalike {
                continue;
            }
            let kind = match (ascii, other, lookalike) {
                (false, true, _) => WordKind::Foreign,
                (false, false, true) => WordKind::Lookalikes,
                _ => WordKind::Mixed,
            };
            return Some(Word { range: start..end, kind });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unusual;

    const L: Lookalike = Lookalike::Letter;
    const P: Lookalike = Lookalike::Punctuation;

    #[test]
    fn letters_and_digits_that_look_like_ascii_are_letters() {
        // Cyrillic а, Greek ο, Cyrillic і, fullwidth ａ, mathematical bold 𝐚 and bold 𝟎.
        let letters = ['\u{0430}', '\u{03BF}', '\u{0456}', '\u{FF41}', '\u{1D41A}', '\u{1D7CE}'];
        assert_eq!(letters.map(classify), [Some(L); 6]);
    }

    #[test]
    fn dashes_quotes_and_signs_that_look_like_ascii_are_punctuation() {
        // En dash, minus sign, right single quote, left double quote, horizontal ellipsis,
        // multiplication sign, fullwidth semicolon.
        let marks = ['\u{2013}', '\u{2212}', '\u{2019}', '\u{201C}', '\u{2026}', '×', '\u{FF1B}'];
        assert_eq!(marks.map(classify), [Some(P); 7]);
    }

    #[test]
    fn a_lookalike_names_itself_and_the_ascii_it_looks_like() {
        let cyrillic_a = Resemblance { ascii: "a", name: "CYRILLIC SMALL LETTER A" };
        assert_eq!(resemblance('\u{0430}'), Some(cyrillic_a));
        // confusables.txt: 01C9 ; 006C 006A (ǉ → lj).
        let lj = Resemblance { ascii: "lj", name: "LATIN SMALL LETTER LJ" };
        assert_eq!(resemblance('\u{01C9}'), Some(lj));
        let quote = Resemblance { ascii: "'", name: "RIGHT SINGLE QUOTATION MARK" };
        assert_eq!(resemblance('\u{2019}'), Some(quote));
        // Added by hand: confusables.txt maps it to ー.
        let em_dash = Resemblance { ascii: "-", name: "EM DASH" };
        assert_eq!(resemblance('\u{2014}'), Some(em_dash));
        assert_eq!(['a', '\u{043F}', '\u{200B}'].map(resemblance), [None; 3]);
    }

    #[test]
    fn the_em_dash_and_horizontal_bar_are_added_to_confusables() {
        assert_eq!(['\u{2014}', '\u{2015}'].map(classify), [Some(P); 2]);
    }

    #[test]
    fn ascii_other_letters_and_unusual_characters_are_not_lookalikes() {
        // ASCII, é, Cyrillic п, CJK, an emoji, Cyrillic з (its prototype is ɜ), no-break
        // space, zero-width space, the right-to-left override.
        let others =
            ['a', '-', '\'', 'é', 'п', '中', '😀', '\u{0437}', '\u{00A0}', '\u{200B}', '\u{202E}'];
        assert_eq!(others.map(classify), [None; 11]);
    }

    #[test]
    fn the_table_is_sorted_and_apart_from_unusual_characters() {
        assert!(LOOKALIKES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        let unusual: Vec<char> = LOOKALIKES
            .iter()
            .map(|&(c, _, _)| c)
            .filter(|&c| unusual::classify(c).is_some())
            .collect();
        assert_eq!(unusual, []);
    }

    #[test]
    fn a_lookalike_in_a_word_with_ascii_is_marked() {
        // `is_аdmin`: Cyrillic а at bytes 6..8.
        assert_eq!(in_line("if is_\u{0430}dmin(user):"), [(6..8, L)]);
    }

    #[test]
    fn a_word_in_another_script_is_not_marked() {
        // "проверка": о, р, е, а are lookalikes, п, в, к are not.
        assert_eq!(in_line("проверка"), []);
        assert_eq!(in_line("café"), []);
    }

    #[test]
    fn a_word_of_lookalikes_alone_is_marked() {
        // Cyrillic ѕ and е, then ASCII t: a word with ASCII. Then Cyrillic о alone.
        assert_eq!(in_line("\u{0455}\u{0435}t = 1"), [(0..2, L), (2..4, L)]);
        assert_eq!(in_line("x = \u{043E}"), [(4..6, L)]);
    }

    #[test]
    fn a_word_of_lookalikes_alone_on_a_line_in_another_script_is_not_marked() {
        // Ukrainian "Файл і папка": і alone, beside words with ф, й, п, к.
        assert_eq!(in_line("Файл \u{0456} папка"), []);
    }

    #[test]
    fn a_word_with_ascii_is_marked_on_a_line_in_another_script() {
        assert_eq!(in_line("is_\u{0430}dmin # проверка"), [(3..5, L)]);
    }

    #[test]
    fn an_underscore_joins_a_word() {
        // `x_о` is one word with ASCII, so its Cyrillic о is marked on a Russian line.
        assert_eq!(in_line("x_\u{043E} # проверка"), [(2..4, L)]);
    }

    #[test]
    fn punctuation_is_listed_wherever_it_is() {
        // En dash at 6..9, then a curly quote in a Russian word's line at 12..15.
        assert_eq!(in_line("x = 1 \u{2013} 2 \u{2019}привет"), [(6..9, P), (12..15, P)]);
    }

    /// `x_а ` again and again: 5 bytes, Cyrillic а at 2..4, a space at 4.
    fn spaced(units: usize) -> String {
        "x_\u{0430} ".repeat(units)
    }

    #[test]
    fn a_long_line_takes_the_word_rule_in_parts() {
        // `проверка` (16 bytes) is text in another script. Spaces put Cyrillic о two parts
        // after it, at 16 + 8192, so the word of lookalikes alone is marked.
        let line = format!("проверка{}\u{043E}", " ".repeat(2 * PART_BYTES));
        assert_eq!(in_line(&line), [(8208..8210, L)]);
    }

    #[test]
    fn a_range_gives_the_marks_of_the_parts_it_touches() {
        // The part from 4096 starts at the first space at or after it, 4099, and the part
        // from 8192 at 8194. The а of each unit lies at 5m + 2: from 4102 to 8192.
        let line = spaced(3 * PART_BYTES / 5);
        let marks = in_range(&line, 5000..5001);
        assert_eq!(marks.len(), 819);
        assert_eq!(marks.first(), Some(&(4102..4104, L)));
        assert_eq!(marks.last(), Some(&(8192..8194, L)));
    }

    #[test]
    fn a_range_over_two_parts_gives_the_marks_of_both() {
        let line = spaced(3 * PART_BYTES / 5);
        let marks = in_range(&line, 4000..4200);
        // The first part holds 820 units, from 2..4 to 4097..4099.
        assert_eq!(marks.first(), Some(&(2..4, L)));
        assert_eq!(marks.last(), Some(&(8192..8194, L)));
        assert_eq!(marks.len(), 820 + 819);
    }

    #[test]
    fn a_word_longer_than_a_part_is_cut_at_a_character() {
        // `x_а` again and again with no space: 4 bytes, а at 2..4. The part from 8192 holds
        // the а of each unit from 8194 to 12286.
        let line = "x_\u{0430}".repeat(PART_BYTES);
        let marks = in_range(&line, 9000..9000);
        assert_eq!(marks.len(), 1024);
        assert_eq!(marks.first(), Some(&(8194..8196, L)));
        assert_eq!(marks.last(), Some(&(12286..12288, L)));
    }

    #[test]
    fn a_window_of_a_line_gives_the_marks_of_the_whole_line() {
        // Units of 7 bytes with a 2-byte character first, so a multiple of a part can fall
        // inside a character.
        let line = "\u{043E}x_\u{0430} ".repeat(2000);
        for bytes in [0..1, 5000..5001, 4096..4096, 9000..13_000, 13_990..14_000] {
            let held = window(line.len(), bytes.clone());
            assert!(held.len() <= 5 * PART_BYTES, "{held:?}");
            let start = line.floor_char_boundary(held.start);
            let end = line.ceil_char_boundary(held.end);
            assert_eq!(
                in_window(&line[start..end], start, line.len(), bytes.clone()),
                in_range(&line, bytes.clone()),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn a_range_past_the_line_gives_its_last_part() {
        let line = spaced(2);
        assert_eq!(in_range(&line, 50..60), [(2..4, L), (7..9, L)]);
        assert_eq!(in_range("", 0..0), []);
    }

    #[test]
    fn a_word_split_by_punctuation_is_two_words() {
        // Cyrillic о, then "–", then "ffset": о is a word of lookalikes alone.
        assert_eq!(in_line("\u{043E}\u{2013}ffset"), [(0..2, L), (2..5, P)]);
    }
}
