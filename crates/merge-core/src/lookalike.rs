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

    #[test]
    fn a_word_split_by_punctuation_is_two_words() {
        // Cyrillic о, then "–", then "ffset": о is a word of lookalikes alone.
        assert_eq!(in_line("\u{043E}\u{2013}ffset"), [(0..2, L), (2..5, P)]);
    }
}
