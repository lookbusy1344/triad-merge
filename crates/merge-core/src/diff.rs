//! Line and word diffs over decoded text (spec §4.2).
//!
//! Whitespace modes change only the key a line is interned under, so they change which lines
//! compare equal and never the bytes. Whitespace means space, tab and `\r`, as in git's
//! `isspace`; `\n` ends the line and is never part of a key except under [`Whitespace::None`]
//! with [`LineEndingRule::Compare`]. [`CaseRule::Ignore`] folds the key's case last.

use std::borrow::Cow;
use std::ops::{Range, RangeInclusive};

use imara_diff::{Diff, InternedInput};
use serde::{Deserialize, Serialize};

use crate::histogram::{self, Placement};
use crate::pattern::{self, Patterns};
use crate::text::Text;

/// Lines with more characters than this get no word-level diff; the view highlights
/// the whole line instead (spec §5).
pub const MAX_INTRALINE_DIFF_CHARS: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Algorithm {
    #[default]
    Histogram,
    Myers,
    MyersMinimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Whitespace {
    /// Lines compare byte for byte, terminators included.
    #[default]
    None,
    /// Ignore trailing whitespace and the line terminator.
    Trailing,
    /// As `Trailing`, and treat every run of whitespace as one space.
    Amount,
    /// Ignore all whitespace.
    All,
}

/// Whether line terminators take part in comparison (spec §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LineEndingRule {
    /// `\r\n`, `\n` and a missing final newline differ, unless the whitespace mode drops them.
    #[default]
    Compare,
    /// `\r\n`, `\n` and a missing final newline compare equal.
    Ignore,
}

/// Whether a change made only of blank lines counts as a difference in the two-way diff
/// (spec §4.2). Merges compare blank lines whatever the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BlankLineRule {
    #[default]
    Compare,
    /// A change whose lines on both sides are all blank is no difference.
    Ignore,
}

/// Whether letter case takes part in comparison (spec §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CaseRule {
    #[default]
    Compare,
    /// Lines compare after full Unicode case folding: `ß` and `SS` compare equal.
    Ignore,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DiffOptions {
    pub algorithm: Algorithm,
    pub whitespace: Whitespace,
    /// Journals written before the field compared line endings.
    #[serde(default)]
    pub line_endings: LineEndingRule,
    /// Journals written before the field compared case.
    #[serde(default)]
    pub case: CaseRule,
    /// Journals written before the field cut no patterns.
    #[serde(default)]
    pub patterns: Patterns,
    /// Read by the two-way diff only; journals written before the field compared blank lines.
    #[serde(default)]
    pub blank_lines: BlankLineRule,
    /// The floor of the intra-line highlights (spec §5); it changes no comparison.
    #[serde(default)]
    pub intraline: Similarity,
}

/// The least share of a changed line pair's characters the word diff must keep for
/// the pair to take intra-line marks (spec §5): kept characters other than whitespace,
/// over those of the longer line. Held in thousandths, so options stay `Eq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Similarity(u16);

impl Similarity {
    /// Thousandths in a whole.
    const SCALE: u16 = 1000;
    /// Every pair takes marks.
    pub const NONE: Self = Self(0);
    /// Half the longer line's characters.
    pub const DEFAULT: Self = Self(Self::SCALE / 2);

    /// The floor of `ratio`, from 0 to 1, rounded to thousandths; `None` outside that range.
    #[must_use]
    pub fn from_ratio(ratio: f32) -> Option<Self> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the ratio lies in 0..=1, so its thousandths fit u16"
        )]
        (0.0..=1.0).contains(&ratio).then(|| Self((ratio * f32::from(Self::SCALE)).round() as u16))
    }

    #[must_use]
    pub fn ratio(self) -> f32 {
        f32::from(self.0) / f32::from(Self::SCALE)
    }

    /// Whether `kept` characters of `longer` reach the floor.
    fn reached(self, kept: usize, longer: usize) -> bool {
        kept * usize::from(Self::SCALE) >= usize::from(self.0) * longer
    }
}

impl Default for Similarity {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The intra-line marks of a changed line pair (spec §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intraline {
    /// The characters that differ; none when the lines are equal.
    Hunks(Vec<Hunk>),
    /// A line over [`MAX_INTRALINE_DIFF_CHARS`] characters: marked whole.
    TooLong,
    /// The lines share less than the floor: neither takes marks.
    Unlike,
}

impl DiffOptions {
    /// The rule lines compare by under these options.
    #[must_use]
    pub fn comparison(&self) -> Comparison<'_> {
        Comparison {
            whitespace: self.whitespace,
            line_endings: self.line_endings,
            case: self.case,
            patterns: &self.patterns,
        }
    }
}

/// How two lines compare: by their [`line_key`] under a whitespace mode, a line-ending rule,
/// a case rule and the patterns whose matches lines drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Comparison<'p> {
    pub whitespace: Whitespace,
    pub line_endings: LineEndingRule,
    pub case: CaseRule,
    pub patterns: &'p Patterns,
}

impl Default for Comparison<'_> {
    fn default() -> Self {
        Self {
            whitespace: Whitespace::None,
            line_endings: LineEndingRule::Compare,
            case: CaseRule::Compare,
            patterns: &pattern::NONE,
        }
    }
}

impl Comparison<'_> {
    /// Lines compare byte for byte.
    #[must_use]
    pub fn is_exact(self) -> bool {
        matches!(
            (self.whitespace, self.line_endings, self.case),
            (Whitespace::None, LineEndingRule::Compare, CaseRule::Compare)
        ) && self.patterns.is_empty()
    }
}

impl From<Whitespace> for Comparison<'_> {
    fn from(whitespace: Whitespace) -> Self {
        Self { whitespace, ..Self::default() }
    }
}

/// One change: `before` is replaced by `after`. Line ranges from [`diff_lines`], byte ranges
/// from [`diff_words`]. Either range may be empty, for a pure insertion or deletion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub before: Range<usize>,
    pub after: Range<usize>,
}

/// The changes that turn `before` into `after`, in order, as line ranges. Ambiguous hunks
/// are placed by the indent heuristic, as in git `diff`. Histogram is git's own, so the
/// hunks are `git diff --histogram`'s.
#[must_use]
pub fn diff_lines(before: &Text, after: &Text, opts: &DiffOptions) -> Vec<Hunk> {
    diff_lines_by(before, after, opts, Sliders::IndentHeuristic)
}

/// As [`diff_lines`], placing hunks as git `merge-file` does: no indent heuristic, and
/// git's own histogram algorithm.
pub(crate) fn diff_lines_for_merge(before: &Text, after: &Text, opts: &DiffOptions) -> Vec<Hunk> {
    diff_lines_by(before, after, opts, Sliders::Down)
}

/// The changes that turn lines `before_lines` of `before` into lines `after_lines` of
/// `after`, as line ranges counted from each range's start, by git's histogram.
pub(crate) fn diff_line_ranges(
    before: &Text,
    before_lines: Range<usize>,
    after: &Text,
    after_lines: Range<usize>,
    mode: Comparison<'_>,
) -> Vec<Hunk> {
    let mut input = InternedInput::default();
    input.update_before(before_lines.map(|n| Key(line_key(before.line(n), mode))));
    input.update_after(after_lines.map(|n| Key(line_key(after.line(n), mode))));
    histogram::diff(&input.before, &input.after, input.interner.num_tokens(), Placement::Lowest)
}

/// Where a hunk goes when it could slide over a run of equal lines.
#[derive(Clone, Copy)]
enum Sliders {
    IndentHeuristic,
    Down,
}

fn diff_lines_by(before: &Text, after: &Text, opts: &DiffOptions, sliders: Sliders) -> Vec<Hunk> {
    let input = interned(before, after, opts.comparison());
    let tokens = input.interner.num_tokens();
    match (opts.algorithm, sliders) {
        (Algorithm::Histogram, Sliders::Down) => {
            histogram::diff(&input.before, &input.after, tokens, Placement::Lowest)
        }
        (Algorithm::Histogram, Sliders::IndentHeuristic) => {
            // git measures indents on the lines as they are, whatever the comparison.
            let indents = |text: &Text| text.lines().map(histogram::indent).collect::<Vec<_>>();
            let placement = Placement::Indent { before: &indents(before), after: &indents(after) };
            histogram::diff(&input.before, &input.after, tokens, placement)
        }
        (Algorithm::Myers, _) => imara(&input, imara_diff::Algorithm::Myers, sliders),
        (Algorithm::MyersMinimal, _) => imara(&input, imara_diff::Algorithm::MyersMinimal, sliders),
    }
}

/// imara-diff's port of git's Myers diff, with its slider compaction.
fn imara(
    input: &InternedInput<Key<'_>>,
    algorithm: imara_diff::Algorithm,
    sliders: Sliders,
) -> Vec<Hunk> {
    let mut diff = Diff::compute(algorithm, input);
    match sliders {
        Sliders::IndentHeuristic => diff.postprocess_lines(input),
        Sliders::Down => diff.postprocess_no_heuristic(input),
    }
    diff.hunks().map(|h| Hunk { before: widen(h.before), after: widen(h.after) }).collect()
}

fn interned<'a>(before: &'a Text, after: &'a Text, mode: Comparison<'_>) -> InternedInput<Key<'a>> {
    let mut input = InternedInput::default();
    input.update_before(keys(before, mode));
    input.update_after(keys(after, mode));
    input
}

fn keys<'t>(text: &'t Text, mode: Comparison<'_>) -> impl Iterator<Item = Key<'t>> {
    text.lines().map(move |line| Key(line_key(line, mode)))
}

/// The least share of the shorter text that two replaced texts must have in common at their
/// start and end to keep it, as one part in this number.
const SHARED_ENDS_PART: usize = 2;

/// The letters of scripts that put no spaces between words: Thai and Lao, Myanmar, Khmer,
/// Hiragana and Katakana, and the Han blocks.
const UNSPACED_LETTERS: [RangeInclusive<char>; 7] = [
    '\u{0E00}'..='\u{0EFF}',
    '\u{1000}'..='\u{109F}',
    '\u{1780}'..='\u{17FF}',
    '\u{3040}'..='\u{30FF}',
    '\u{3400}'..='\u{9FFF}',
    '\u{F900}'..='\u{FAFF}',
    '\u{20000}'..='\u{3FFFF}',
];

/// The changes that turn `before` into `after`, word by word, as byte ranges on UTF-8
/// boundaries. Where words replace others, the start and end that the two texts share stay,
/// if they are at least half of the shorter text.
#[must_use]
pub fn diff_words(before: &str, after: &str) -> Vec<Hunk> {
    let mut input = InternedInput::default();
    input.update_before(words(before));
    input.update_after(words(after));
    // Histogram does badly on tokens that repeat often, such as spaces, so this is always Myers.
    let mut diff = Diff::compute(imara_diff::Algorithm::Myers, &input);
    diff.postprocess_no_heuristic(&input);
    let (before_at, after_at) = (word_offsets(before), word_offsets(after));
    diff.hunks()
        .map(|h| Hunk {
            before: before_at[widen_one(h.before.start)]..before_at[widen_one(h.before.end)],
            after: after_at[widen_one(h.after.start)]..after_at[widen_one(h.after.end)],
        })
        .map(|hunk| without_shared_ends(before, after, hunk))
        .collect()
}

/// The words of `text`, in order: each run of letters, digits and `_`, and each other character
/// alone. A letter of a script without spaces is a word alone.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let len = if joins_word(first) {
            rest.find(|c| !joins_word(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (word, tail) = rest.split_at(len);
        rest = tail;
        Some(word)
    })
}

/// Whether `c` is in one word with the same kind of character beside it.
fn joins_word(c: char) -> bool {
    c == '_'
        || c.is_ascii_alphanumeric()
        || (!c.is_ascii()
            && c.is_alphanumeric()
            && !UNSPACED_LETTERS.iter().any(|letters| letters.contains(&c)))
}

/// `hunk` without the start and the end that its two texts share, or whole when these are less
/// than one part in [`SHARED_ENDS_PART`] of the shorter text.
fn without_shared_ends(before: &str, after: &str, hunk: Hunk) -> Hunk {
    let (old, new) = (&before[hunk.before.clone()], &after[hunk.after.clone()]);
    let start = shared(old.chars(), new.chars());
    let end = shared(old[start.bytes..].chars().rev(), new[start.bytes..].chars().rev());
    let shorter = old.chars().count().min(new.chars().count());
    if (start.chars + end.chars) * SHARED_ENDS_PART < shorter {
        return hunk;
    }
    let trimmed = |range: Range<usize>| range.start + start.bytes..range.end - end.bytes;
    Hunk { before: trimmed(hunk.before), after: trimmed(hunk.after) }
}

/// The size of the text that two others have in common.
#[derive(Clone, Copy, Default)]
struct Shared {
    chars: usize,
    bytes: usize,
}

/// The characters that `a` and `b` share before their first difference.
fn shared(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> Shared {
    a.zip(b).take_while(|(a, b)| a == b).fold(Shared::default(), |sum, (c, _)| Shared {
        chars: sum.chars + 1,
        bytes: sum.bytes + c.len_utf8(),
    })
}

/// [`diff_words`] for a changed line pair, or `None` when either line is longer than
/// [`MAX_INTRALINE_DIFF_CHARS`] characters.
#[must_use]
pub fn intraline_hunks(before: &str, after: &str) -> Option<Vec<Hunk>> {
    let within = |line: &str| line.chars().count() <= MAX_INTRALINE_DIFF_CHARS;
    (within(before) && within(after)).then(|| diff_words(before, after))
}

/// The intra-line marks of the changed line pair `before` and `after` under `floor`.
#[must_use]
pub fn intraline(before: &str, after: &str, floor: Similarity) -> Intraline {
    let Some(hunks) = intraline_hunks(before, after) else {
        return Intraline::TooLong;
    };
    let solid = |text: &str| text.chars().filter(|&c| !is_blank(c)).count();
    let (total, after_total) = (solid(before), solid(after));
    let dropped: usize = hunks.iter().map(|h| solid(&before[h.before.clone()])).sum();
    if floor.reached(total - dropped, total.max(after_total)) {
        Intraline::Hunks(hunks)
    } else {
        Intraline::Unlike
    }
}

/// The key a line compares under by `mode`.
#[must_use]
pub fn line_key<'t>(line: &'t str, mode: Comparison<'_>) -> Cow<'t, str> {
    if mode.is_exact() {
        return Cow::Borrowed(line);
    }
    let key = match cut_patterns(line, mode.patterns) {
        Cow::Borrowed(line) => spaced_key(line, mode),
        Cow::Owned(line) => Cow::Owned(spaced_key(&line, mode).into_owned()),
    };
    match mode.case {
        CaseRule::Compare => key,
        CaseRule::Ignore => fold_case(key),
    }
}

/// Whether `line` is blank once `patterns`' matches are cut: whitespace and its terminator
/// alone.
#[must_use]
pub fn is_blank_line(line: &str, patterns: &Patterns) -> bool {
    cut_patterns(line, patterns).chars().all(|c| c == '\n' || is_blank(c))
}

/// `key` after full Unicode case folding; borrowed when ASCII without capitals.
fn fold_case(key: Cow<'_, str>) -> Cow<'_, str> {
    if key.bytes().all(|b| b.is_ascii() && !b.is_ascii_uppercase()) {
        key
    } else {
        Cow::Owned(unicase::UniCase::new(&*key).to_folded_case())
    }
}

/// `line` with `patterns`' matches cut from its text; the terminator stays, unseen by them.
fn cut_patterns<'t>(line: &'t str, patterns: &Patterns) -> Cow<'t, str> {
    if patterns.is_empty() {
        return Cow::Borrowed(line);
    }
    let body = line.strip_suffix('\n').map_or(line, |l| l.strip_suffix('\r').unwrap_or(l));
    match patterns.cut(body) {
        Cow::Borrowed(_) => Cow::Borrowed(line),
        Cow::Owned(mut cut) => {
            cut.push_str(&line[body.len()..]);
            Cow::Owned(cut)
        }
    }
}

/// The key a line compares under by `mode`'s whitespace mode and line-ending rule.
fn spaced_key<'t>(line: &'t str, mode: Comparison<'_>) -> Cow<'t, str> {
    let body = || line.strip_suffix('\n').unwrap_or(line).trim_end_matches(is_blank);
    match (mode.whitespace, mode.line_endings) {
        (Whitespace::None, LineEndingRule::Compare) => Cow::Borrowed(line),
        (Whitespace::None, LineEndingRule::Ignore) => Cow::Borrowed(
            line.strip_suffix('\n').map_or(line, |l| l.strip_suffix('\r').unwrap_or(l)),
        ),
        (Whitespace::Trailing, _) => Cow::Borrowed(body()),
        (Whitespace::Amount, _) => Cow::Owned(collapse_blanks(body())),
        (Whitespace::All, _) => Cow::Owned(body().chars().filter(|&c| !is_blank(c)).collect()),
    }
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r')
}

/// Replace each run of whitespace with one space.
fn collapse_blanks(text: &str) -> String {
    text.chars()
        .fold((String::with_capacity(text.len()), false), |(mut out, in_run), c| {
            let blank = is_blank(c);
            match (blank, in_run) {
                (true, true) => {}
                (true, false) => out.push(' '),
                (false, _) => out.push(c),
            }
            (out, blank)
        })
        .0
}

/// A line's comparison key. `postprocess_lines` reads keys as bytes for its indent heuristic.
#[derive(Default, PartialEq, Eq, Hash)]
struct Key<'a>(Cow<'a, str>);

impl AsRef<[u8]> for Key<'_> {
    fn as_ref(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// The byte offset of each of the [`words`] of `text`, then the length of `text`.
fn word_offsets(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(words(text).scan(0, |at, word| {
            *at += word.len();
            Some(*at)
        }))
        .collect()
}

// Every supported target has a `usize` of at least 32 bits, so `widen_one` loses nothing.
const _: () = assert!(usize::BITS >= u32::BITS);

/// A `u32` index from `imara-diff` as a `usize`.
pub(crate) fn widen_one(index: u32) -> usize {
    index as usize
}

fn widen(range: Range<u32>) -> Range<usize> {
    widen_one(range.start)..widen_one(range.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::text;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};
    use std::iter;

    const ALGORITHMS: [Algorithm; 3] =
        [Algorithm::Histogram, Algorithm::Myers, Algorithm::MyersMinimal];
    const MODES: [Whitespace; 4] =
        [Whitespace::None, Whitespace::Trailing, Whitespace::Amount, Whitespace::All];

    fn hunk(before: Range<usize>, after: Range<usize>) -> Hunk {
        Hunk { before, after }
    }

    fn lines_with(
        before: &str,
        after: &str,
        algorithm: Algorithm,
        whitespace: Whitespace,
    ) -> Vec<Hunk> {
        diff_lines(
            &text(before),
            &text(after),
            &DiffOptions { algorithm, whitespace, ..DiffOptions::default() },
        )
    }

    fn lines_all_algorithms(before: &str, after: &str) -> Vec<Vec<Hunk>> {
        ALGORITHMS
            .iter()
            .map(|&algorithm| lines_with(before, after, algorithm, Whitespace::None))
            .collect()
    }

    fn same_for_every_algorithm(before: &str, after: &str, expected: &[Hunk]) {
        for (algorithm, hunks) in ALGORITHMS.iter().zip(lines_all_algorithms(before, after)) {
            assert_eq!(hunks, expected, "{algorithm:?}");
        }
    }

    // Line diffs that every algorithm agrees on

    #[test]
    fn identical_inputs_have_no_hunks() {
        same_for_every_algorithm("a\nb\n", "a\nb\n", &[]);
        same_for_every_algorithm("", "", &[]);
    }

    #[test]
    fn one_changed_line_in_the_middle() {
        same_for_every_algorithm("a\nb\nc\n", "a\nX\nc\n", &[hunk(1..2, 1..2)]);
    }

    #[test]
    fn insertion_at_the_start() {
        same_for_every_algorithm("b\n", "a\nb\n", &[hunk(0..0, 0..1)]);
    }

    #[test]
    fn deletion_at_the_end() {
        same_for_every_algorithm("a\nb\n", "a\n", &[hunk(1..2, 1..1)]);
    }

    #[test]
    fn everything_inserted_into_an_empty_file() {
        same_for_every_algorithm("", "a\nb\n", &[hunk(0..0, 0..2)]);
    }

    #[test]
    fn everything_deleted() {
        same_for_every_algorithm("a\nb\n", "", &[hunk(0..2, 0..0)]);
    }

    #[test]
    fn two_separate_changes_are_two_hunks() {
        same_for_every_algorithm(
            "a\nb\nc\nd\ne\n",
            "A\nb\nc\nd\nE\n",
            &[hunk(0..1, 0..1), hunk(4..5, 4..5)],
        );
    }

    #[test]
    fn missing_final_newline_is_a_change_without_a_whitespace_mode() {
        same_for_every_algorithm("a\nb", "a\nb\n", &[hunk(1..2, 1..2)]);
    }

    #[test]
    fn crlf_and_lf_lines_differ_without_a_whitespace_mode() {
        same_for_every_algorithm("a\r\nb\n", "a\nb\n", &[hunk(0..1, 0..1)]);
    }

    // Algorithm choice. Expected hunks from `git diff --no-index -U0` with
    // `--histogram` and `--minimal`: before a,b,c,a,b; after b,a,b,c.

    const BEFORE_ALGO: &str = "a\nb\nc\na\nb\n";
    const AFTER_ALGO: &str = "b\na\nb\nc\n";

    #[test]
    fn histogram_matches_git_histogram() {
        assert_eq!(
            lines_with(BEFORE_ALGO, AFTER_ALGO, Algorithm::Histogram, Whitespace::None),
            [hunk(0..0, 0..1), hunk(3..5, 4..4)]
        );
    }

    #[test]
    fn myers_minimal_matches_git_minimal() {
        assert_eq!(
            lines_with(BEFORE_ALGO, AFTER_ALGO, Algorithm::MyersMinimal, Whitespace::None),
            [hunk(0..1, 0..0), hunk(2..3, 1..1), hunk(5..5, 3..4)]
        );
    }

    #[test]
    fn myers_matches_minimal_on_small_input() {
        assert_eq!(
            lines_with(BEFORE_ALGO, AFTER_ALGO, Algorithm::Myers, Whitespace::None),
            [hunk(0..1, 0..0), hunk(2..3, 1..1), hunk(5..5, 3..4)]
        );
    }

    #[test]
    fn indent_heuristic_places_an_ambiguous_insertion_as_git_does() {
        // `git diff --no-index --histogram -U0` gives `@@ -0,0 +1,3 @@` with the indent
        // heuristic and `@@ -1,0 +2,3 @@` without it.
        assert_eq!(
            lines_with(
                "{\n  a\n\n}\n  b\n",
                "{\n}\n    c\n{\n  a\n\n}\n  b\n",
                Algorithm::Histogram,
                Whitespace::None
            ),
            [hunk(0..0, 0..3)]
        );
    }

    // Expected hunks from `git diff --no-index --histogram --indent-heuristic -U0`, git 2.56.
    // imara-diff's histogram with its heuristic places each of these elsewhere.

    #[test]
    fn two_way_histogram_places_insertions_as_git_diff_does() {
        assert_eq!(
            lines_with(
                "fn a() {\n    if p {\n \n",
                "fn a() {\n    }\nfn a() {\n    if p {\n}\n\t\tw();\n    }\n    if p {\n \n",
                Algorithm::Histogram,
                Whitespace::None
            ),
            [hunk(0..0, 0..2), hunk(2..2, 4..8)]
        );
    }

    #[test]
    fn two_way_histogram_places_deletions_as_git_diff_does() {
        assert_eq!(
            lines_with(
                "    }\n\n    x();\n}\n\t\tw();\n\n\n}\n        z();\n    y();\n    y();\n\n}\n",
                "\n\n}\n",
                Algorithm::Histogram,
                Whitespace::None
            ),
            [hunk(0..5, 0..0), hunk(7..12, 2..2)]
        );
    }

    #[test]
    fn the_indent_heuristic_reads_indents_from_the_lines_not_the_comparison() {
        // Under `-w` the three closing braces compare equal; their indents still place the
        // deletion. Without the heuristic git gives `@@ -3 +2,0 @@`.
        assert_eq!(
            lines_with(
                "}\n}\n\t}\n    x();\n",
                "}\n\t}\n    x();\n",
                Algorithm::Histogram,
                Whitespace::All
            ),
            [hunk(0..1, 0..0)]
        );
    }

    fn histogram(before: &str, after: &str) -> Vec<Hunk> {
        lines_with(before, after, Algorithm::Histogram, Whitespace::None)
    }

    #[test]
    fn a_line_after_the_split_that_ends_the_file_counts_as_a_block_end() {
        // The two places tie when the closing `}` before the end of the file scores as the
        // end of a block; the lower one wins the tie. Scored as the start of a block, the
        // upper place wins by one point.
        assert_eq!(histogram("x\n  b\n}\n", "x\n  b\n    a\n  b\n}\n"), [hunk(2..2, 2..4)]);
    }

    #[test]
    fn a_tab_indents_to_the_next_multiple_of_eight() {
        assert_eq!(
            histogram(
                "\t\tx();\n\n \tx();\n        a\n",
                "\t\tx();\n\n \tx();\n \tx();\n        a\n"
            ),
            [hunk(2..2, 2..3)]
        );
    }

    #[test]
    fn vertical_tab_and_form_feed_are_not_indentation() {
        // git's `isspace` holds for space, tab, `\n` and `\r` only.
        assert_eq!(
            histogram(
                "\n \ta\n  }\n\x0cb\nx();\n\x0b  b\n        }\n",
                "\n \ta\n  }\n\x0cb\nx();\nx();\n\x0b  b\n        }\n"
            ),
            [hunk(5..5, 5..6)]
        );
    }

    #[test]
    fn blank_lines_count_up_to_twenty_around_a_split() {
        assert_eq!(histogram(&"\n".repeat(19), &"\n".repeat(22)), [hunk(17..17, 17..20)]);
    }

    #[test]
    fn the_indent_heuristic_moves_a_group_at_most_one_hundred_lines() {
        // The 150 inserted lines would rather sit under the blank line, which a group 100
        // lines down reaches and one 101 lines down does not.
        let pair = |run: usize| {
            let before = format!("x\n\n{}y\n", "a\n".repeat(run));
            let after = format!("x\n\n{}y\n", "a\n".repeat(run + 150));
            histogram(&before, &after)
        };
        assert_eq!(pair(100), [hunk(2..2, 2..152)]);
        assert_eq!(pair(101), [hunk(103..103, 103..253)]);
    }

    #[test]
    fn merge_diff_places_an_ambiguous_insertion_as_git_merge_file_does() {
        // git merge-file runs no indent heuristic: `git diff --no-index --histogram -U0
        // --no-indent-heuristic` gives `@@ -1,0 +2,3 @@`.
        let hunks = diff_lines_for_merge(
            &text("{\n  a\n\n}\n  b\n"),
            &text("{\n}\n    c\n{\n  a\n\n}\n  b\n"),
            &DiffOptions::default(),
        );
        assert_eq!(hunks, [hunk(1..1, 1..4)]);
    }

    #[test]
    fn merge_diff_with_myers_places_the_insertion_as_git_does_without_the_heuristic() {
        // `git diff --no-index --diff-algorithm=myers -U0 --no-indent-heuristic`.
        let hunks = diff_lines_for_merge(
            &text("{\n  a\n\n}\n  b\n"),
            &text("{\n}\n    c\n{\n  a\n\n}\n  b\n"),
            &DiffOptions {
                algorithm: Algorithm::Myers,
                whitespace: Whitespace::None,
                ..DiffOptions::default()
            },
        );
        assert_eq!(hunks, [hunk(1..1, 1..4)]);
    }

    #[test]
    fn merge_diff_compares_lines_under_the_whitespace_mode() {
        let hunks = diff_lines_for_merge(
            &text("a\nb \nc\n"),
            &text("a\nb\r\nC\n"),
            &DiffOptions {
                algorithm: Algorithm::Histogram,
                whitespace: Whitespace::Trailing,
                ..DiffOptions::default()
            },
        );
        assert_eq!(hunks, [hunk(2..3, 2..3)]);
    }

    // Line keys

    #[test]
    fn keys_without_a_mode_are_the_whole_line() {
        assert_eq!(line_key(" a \r\n", Whitespace::None.into()), " a \r\n");
    }

    #[test]
    fn trailing_keys_drop_trailing_whitespace_and_the_terminator() {
        assert_eq!(line_key("  a b \t\r\n", Whitespace::Trailing.into()), "  a b");
        assert_eq!(line_key("a", Whitespace::Trailing.into()), "a");
        assert_eq!(line_key(" \t\n", Whitespace::Trailing.into()), "");
    }

    #[test]
    fn trailing_keys_keep_a_cr_inside_the_line() {
        assert_eq!(line_key("a\rb\n", Whitespace::Trailing.into()), "a\rb");
    }

    #[test]
    fn amount_keys_collapse_each_run_to_one_space() {
        assert_eq!(line_key("  a \t b\r\n", Whitespace::Amount.into()), " a b");
        assert_eq!(line_key("a\r\rb\n", Whitespace::Amount.into()), "a b");
    }

    #[test]
    fn all_keys_remove_every_whitespace_character() {
        assert_eq!(line_key(" a \t b\r\n", Whitespace::All.into()), "ab");
    }

    const IGNORE_ENDINGS: Comparison = Comparison {
        whitespace: Whitespace::None,
        line_endings: LineEndingRule::Ignore,
        case: CaseRule::Compare,
        patterns: &pattern::NONE,
    };

    #[test]
    fn keys_ignoring_line_endings_drop_the_terminator_only() {
        assert_eq!(line_key(" a \r\n", IGNORE_ENDINGS), " a ");
        assert_eq!(line_key(" a \n", IGNORE_ENDINGS), " a ");
        assert_eq!(line_key(" a ", IGNORE_ENDINGS), " a ");
        assert_eq!(line_key("\n", IGNORE_ENDINGS), "");
    }

    #[test]
    fn keys_ignoring_line_endings_keep_a_cr_inside_the_line() {
        assert_eq!(line_key("a\rb\n", IGNORE_ENDINGS), "a\rb");
        assert_eq!(line_key("a\r\r\n", IGNORE_ENDINGS), "a\r");
        assert_eq!(line_key("a\r", IGNORE_ENDINGS), "a\r");
    }

    #[test]
    fn ignoring_line_endings_changes_no_whitespace_mode() {
        for whitespace in [Whitespace::Trailing, Whitespace::Amount, Whitespace::All] {
            let ignoring = Comparison {
                whitespace,
                line_endings: LineEndingRule::Ignore,
                case: CaseRule::Compare,
                ..Comparison::default()
            };
            assert_eq!(
                line_key(" a  b \r\n", ignoring),
                line_key(" a  b \r\n", whitespace.into()),
                "{whitespace:?}"
            );
        }
    }

    #[test]
    fn crlf_against_lf_differs_on_every_line_unless_line_endings_are_ignored() {
        let (crlf, lf) = (text("a\r\nb\r\nc\r\n"), text("a\nB\nc"));
        let with = |line_endings| DiffOptions { line_endings, ..DiffOptions::default() };
        assert_eq!(diff_lines(&crlf, &lf, &with(LineEndingRule::Compare)), [hunk(0..3, 0..3)]);
        assert_eq!(diff_lines(&crlf, &lf, &with(LineEndingRule::Ignore)), [hunk(1..2, 1..2)]);
    }

    const IGNORE_CASE: Comparison = Comparison {
        whitespace: Whitespace::None,
        line_endings: LineEndingRule::Compare,
        case: CaseRule::Ignore,
        patterns: &pattern::NONE,
    };

    #[test]
    fn keys_ignoring_case_fold_every_letter_and_keep_the_terminator() {
        assert_eq!(line_key("Hello WORLD\r\n", IGNORE_CASE), "hello world\r\n");
    }

    #[test]
    fn keys_ignoring_case_use_full_unicode_case_folding() {
        // CaseFolding.txt: ß folds to "ss" (F), final ς and Σ to σ (C), K (KELVIN SIGN) to k.
        assert_eq!(line_key("STRASSE\n", IGNORE_CASE), "strasse\n");
        assert_eq!(line_key("Straße\n", IGNORE_CASE), "strasse\n");
        assert_eq!(line_key("ΟΔΟΣ\n", IGNORE_CASE), "οδοσ\n");
        assert_eq!(line_key("οδος\n", IGNORE_CASE), "οδοσ\n");
        assert_eq!(line_key("\u{212A}\n", IGNORE_CASE), "k\n");
    }

    #[test]
    fn keys_ignoring_case_borrow_a_line_with_nothing_to_fold() {
        assert!(matches!(line_key("abc 12\n", IGNORE_CASE), Cow::Borrowed("abc 12\n")));
        assert!(matches!(line_key("οδοσ\n", IGNORE_CASE), Cow::Owned(_)), "non-ASCII folds");
    }

    #[test]
    fn ignoring_case_applies_after_each_whitespace_mode_and_line_ending_rule() {
        let with = |whitespace, line_endings| Comparison {
            whitespace,
            line_endings,
            case: CaseRule::Ignore,
            ..Comparison::default()
        };
        assert_eq!(line_key(" A \r\n", with(Whitespace::None, LineEndingRule::Ignore)), " a ");
        assert_eq!(line_key(" A \r\n", with(Whitespace::Trailing, LineEndingRule::Compare)), " a");
        assert_eq!(line_key(" A  B \n", with(Whitespace::Amount, LineEndingRule::Compare)), " a b");
        assert_eq!(line_key(" A  B \n", with(Whitespace::All, LineEndingRule::Compare)), "ab");
    }

    #[test]
    fn a_comparison_that_ignores_case_is_not_exact() {
        assert!(!IGNORE_CASE.is_exact());
        assert!(Comparison::default().is_exact());
    }

    #[test]
    fn a_comparison_that_changes_whitespace_or_line_endings_is_not_exact() {
        for whitespace in [Whitespace::Trailing, Whitespace::Amount, Whitespace::All] {
            assert!(!Comparison::from(whitespace).is_exact(), "{whitespace:?}");
        }
        assert!(!IGNORE_ENDINGS.is_exact());
    }

    #[test]
    fn lines_that_differ_only_in_case_differ_unless_case_is_ignored() {
        let (before, after) = (text("a\nB\nc\n"), text("A\nb\nd\n"));
        let with = |case| DiffOptions { case, ..DiffOptions::default() };
        assert_eq!(diff_lines(&before, &after, &with(CaseRule::Compare)), [hunk(0..3, 0..3)]);
        assert_eq!(diff_lines(&before, &after, &with(CaseRule::Ignore)), [hunk(2..3, 2..3)]);
        assert_eq!(
            diff_lines_for_merge(&before, &after, &with(CaseRule::Ignore)),
            [hunk(2..3, 2..3)]
        );
    }

    fn cutting(sources: &[&str]) -> Patterns {
        Patterns::new(sources).expect("valid patterns")
    }

    #[test]
    fn keys_cut_pattern_matches_before_the_whitespace_mode() {
        let digits = cutting(&[r"\d"]);
        let amount = Comparison {
            whitespace: Whitespace::Amount,
            patterns: &digits,
            ..Comparison::default()
        };
        assert_eq!(line_key("a 1 b\n", amount), "a b");
        let exact = Comparison { patterns: &digits, ..Comparison::default() };
        assert_eq!(line_key("a 1 b\n", exact), "a  b\n");
    }

    #[test]
    fn patterns_never_see_the_line_terminator() {
        let ends = cutting(&["x$"]);
        let mode = Comparison { patterns: &ends, ..Comparison::default() };
        assert_eq!(line_key("ax\r\n", mode), "a\r\n");
        assert_eq!(line_key("ax\n", mode), "a\n");
        assert_eq!(line_key("ax", mode), "a");
        assert_eq!(line_key("a\rx\n", mode), "a\r\n", "a lone \\r is text");
    }

    #[test]
    fn a_line_a_pattern_empties_compares_equal_to_a_blank_line() {
        let comments = cutting(&["//.*"]);
        let mode = Comparison { patterns: &comments, ..Comparison::default() };
        assert_eq!(line_key("// note\n", mode), "\n");
        assert_eq!(line_key("// note\n", mode), line_key("\n", mode));
        assert!(matches!(line_key("code\n", mode), Cow::Borrowed("code\n")));
    }

    #[test]
    fn patterns_match_the_line_as_written_before_case_folding() {
        let todo = cutting(&["TODO"]);
        let mode = Comparison { case: CaseRule::Ignore, patterns: &todo, ..Comparison::default() };
        assert_eq!(line_key("todo TODO\n", mode), "todo \n");
    }

    #[test]
    fn a_comparison_with_patterns_is_not_exact() {
        let any = cutting(&["x"]);
        assert!(!Comparison { patterns: &any, ..Comparison::default() }.is_exact());
    }

    #[test]
    fn lines_that_differ_only_in_pattern_matches_compare_equal() {
        let (before, after) = (text("x = 1; // a\nb\n"), text("x = 1; // b\nc\n"));
        let opts = DiffOptions { patterns: cutting(&["//.*"]), ..DiffOptions::default() };
        assert_eq!(diff_lines(&before, &after, &opts), [hunk(1..2, 1..2)]);
        assert_eq!(diff_lines_for_merge(&before, &after, &opts), [hunk(1..2, 1..2)]);
        assert_eq!(
            diff_lines(&before, &after, &DiffOptions::default()),
            [hunk(0..2, 0..2)],
            "without the pattern"
        );
    }

    #[test]
    fn keys_leave_other_unicode_spaces_alone() {
        // U+00A0 NO-BREAK SPACE is not whitespace under git's rule.
        assert_eq!(line_key("a\u{A0}\n", Whitespace::All.into()), "a\u{A0}");
    }

    // Whitespace modes in line diffs: no hunk when lines differ only in the mode's whitespace,
    // one hunk for a real change.

    fn every_algorithm(before: &str, after: &str, mode: Whitespace) -> Vec<Vec<Hunk>> {
        ALGORITHMS.iter().map(|&algorithm| lines_with(before, after, algorithm, mode)).collect()
    }

    fn assert_hunks(before: &str, after: &str, mode: Whitespace, expected: &[Hunk]) {
        for hunks in every_algorithm(before, after, mode) {
            assert_eq!(hunks, expected, "{mode:?}: {before:?} -> {after:?}");
        }
    }

    #[test]
    fn trailing_mode() {
        assert_hunks("a  \nb\n", "a\nb\n", Whitespace::Trailing, &[]);
        assert_hunks("a\r\nb\r\n", "a\nb\n", Whitespace::Trailing, &[]);
        assert_hunks("a\nb", "a\nb\n", Whitespace::Trailing, &[]);
        assert_hunks("  \n", "\n", Whitespace::Trailing, &[]);
        assert_hunks(" a\n", "a\n", Whitespace::Trailing, &[hunk(0..1, 0..1)]);
        assert_hunks("x\na \n", "x\nb\n", Whitespace::Trailing, &[hunk(1..2, 1..2)]);
    }

    #[test]
    fn amount_mode() {
        assert_hunks("a  b\n", "a b\n", Whitespace::Amount, &[]);
        assert_hunks("a\tb\n", "a b \n", Whitespace::Amount, &[]);
        assert_hunks("  a\n", " a\n", Whitespace::Amount, &[]);
        assert_hunks(" a\n", "a\n", Whitespace::Amount, &[hunk(0..1, 0..1)]);
        assert_hunks("ab\n", "a b\n", Whitespace::Amount, &[hunk(0..1, 0..1)]);
    }

    #[test]
    fn all_mode() {
        assert_hunks("a b\n", "ab\n", Whitespace::All, &[]);
        assert_hunks(" a\t\r\n", "a\n", Whitespace::All, &[]);
        assert_hunks("a\n", "b\n", Whitespace::All, &[hunk(0..1, 0..1)]);
    }

    #[test]
    fn no_mode_sees_whitespace_changes() {
        assert_hunks("a \n", "a\n", Whitespace::None, &[hunk(0..1, 0..1)]);
    }

    // Character diffs

    #[test]
    fn identical_strings_have_no_char_hunks() {
        assert_eq!(diff_words("abc", "abc"), []);
        assert_eq!(diff_words("", ""), []);
    }

    #[test]
    fn pure_char_insertion() {
        assert_eq!(diff_words("ac", "abc"), [hunk(1..1, 1..2)]);
        assert_eq!(diff_words("", "ab"), [hunk(0..0, 0..2)]);
    }

    #[test]
    fn pure_char_deletion() {
        assert_eq!(diff_words("abc", "ac"), [hunk(1..2, 1..1)]);
    }

    #[test]
    fn replacement_in_the_middle() {
        assert_eq!(diff_words("a cat sat", "a dog sat"), [hunk(2..5, 2..5)]);
    }

    #[test]
    fn multibyte_characters_give_byte_ranges_on_char_boundaries() {
        // é and ü are two bytes each; the emoji is four.
        assert_eq!(diff_words("aéb", "aüb"), [hunk(1..3, 1..3)]);
        assert_eq!(diff_words("x\u{1F600}", "x"), [hunk(1..5, 1..1)]);
        assert_eq!(diff_words("é", "éé"), [hunk(2..2, 2..4)]);
    }

    #[test]
    fn intraline_runs_up_to_the_limit() {
        let at_limit = "a".repeat(MAX_INTRALINE_DIFF_CHARS);
        let changed = format!("{}b", "a".repeat(MAX_INTRALINE_DIFF_CHARS - 1));
        assert_eq!(
            intraline_hunks(&at_limit, &changed),
            Some(vec![hunk(
                MAX_INTRALINE_DIFF_CHARS - 1..MAX_INTRALINE_DIFF_CHARS,
                MAX_INTRALINE_DIFF_CHARS - 1..MAX_INTRALINE_DIFF_CHARS
            )])
        );
    }

    #[test]
    fn intraline_stops_above_the_limit_on_either_side() {
        let short = "a";
        let long = "a".repeat(MAX_INTRALINE_DIFF_CHARS + 1);
        assert_eq!(intraline_hunks(&long, short), None);
        assert_eq!(intraline_hunks(short, &long), None);
    }

    #[test]
    fn intraline_limit_counts_characters_not_bytes() {
        // 10 000 two-byte characters: 20 000 bytes but within the limit.
        let wide = "é".repeat(MAX_INTRALINE_DIFF_CHARS);
        assert_eq!(intraline_hunks(&wide, &wide), Some(vec![]));
    }

    #[test]
    fn letters_inside_unrelated_words_do_not_match() {
        // `start` and `size` share only their first letter, 1 of the 4 in `size`.
        assert_eq!(diff_words("x = start;", "x = size;"), [hunk(4..9, 4..8)]);
        // `label` and `table` share `ab`, but not their start or their end.
        assert_eq!(diff_words("a label b", "a table b"), [hunk(2..7, 2..7)]);
    }

    #[test]
    fn a_word_keeps_its_start_and_end_from_half_of_the_shorter_word() {
        // `ab` stays: 2 of the 4 in `abcd`, then 2 of the 5 in `abcde`.
        assert_eq!(diff_words("abcd", "abxyz"), [hunk(2..4, 2..5)]);
        assert_eq!(diff_words("abcde", "abvxyz"), [hunk(0..5, 0..6)]);
        // `re` and `s` stay: 3 of 5.
        assert_eq!(diff_words("reads", "rewrites"), [hunk(2..4, 2..7)]);
        assert_eq!(diff_words("segments()", "segment()"), [hunk(7..8, 7..7)]);
        assert_eq!(diff_words("segment()", "word_segment()"), [hunk(0..0, 0..5)]);
    }

    #[test]
    fn the_shared_start_and_end_of_a_word_do_not_overlap() {
        assert_eq!(diff_words("aaa", "aaaa"), [hunk(3..3, 3..4)]);
        assert_eq!(diff_words("aba", "ababa"), [hunk(3..3, 3..5)]);
    }

    #[test]
    fn each_character_is_a_word_in_a_script_without_spaces() {
        // Each character is three bytes. The third and the fifth change.
        assert_eq!(
            diff_words("東京都に行く", "東京市に来く"),
            [hunk(6..9, 6..9), hunk(12..15, 12..15)]
        );
    }

    const HALF: Similarity = Similarity::DEFAULT;

    #[test]
    fn a_pair_at_the_floor_is_marked() {
        // "ab" stays: 2 of 4 characters.
        assert_eq!(intraline("abcd", "abxy", HALF), Intraline::Hunks(vec![hunk(2..4, 2..4)]));
    }

    #[test]
    fn a_pair_below_the_floor_is_unlike() {
        // "a" stays: 1 of 4.
        assert_eq!(intraline("abcd", "axyz", HALF), Intraline::Unlike);
    }

    #[test]
    fn the_longer_line_sets_the_share() {
        // "ab" stays: 2 of 4, then 2 of 5, from either side.
        assert_eq!(intraline("ab", "abcd", HALF), Intraline::Hunks(vec![hunk(2..2, 2..4)]));
        assert_eq!(intraline("ab", "abcde", HALF), Intraline::Unlike);
        assert_eq!(intraline("abcde", "ab", HALF), Intraline::Unlike);
    }

    #[test]
    fn whitespace_counts_neither_kept_nor_in_the_length() {
        // Six spaces stay, but no other character does: 0 of 2.
        assert_eq!(intraline("a      b", "x      y", HALF), Intraline::Unlike);
        // Indentation changes alone: 2 of 2.
        assert_eq!(intraline("\tab", "  ab", HALF), Intraline::Hunks(vec![hunk(0..1, 0..2)]));
    }

    #[test]
    fn lines_of_whitespace_alone_are_marked() {
        assert_eq!(intraline("  ", "\t", HALF), Intraline::Hunks(vec![hunk(0..2, 0..1)]));
    }

    #[test]
    fn floor_zero_marks_every_pair() {
        assert_eq!(
            intraline("ab", "xy", Similarity::NONE),
            Intraline::Hunks(vec![hunk(0..2, 0..2)])
        );
    }

    #[test]
    fn floor_one_marks_only_pairs_that_differ_in_whitespace() {
        let all = Similarity::from_ratio(1.0).unwrap();
        assert_eq!(intraline("abcd", "abcx", all), Intraline::Unlike);
        assert_eq!(intraline("a b", "a\tb", all), Intraline::Hunks(vec![hunk(1..2, 1..2)]));
    }

    #[test]
    fn a_line_over_the_limit_is_too_long_whatever_the_floor() {
        let long = "a".repeat(MAX_INTRALINE_DIFF_CHARS + 1);
        assert_eq!(intraline(&long, "b", HALF), Intraline::TooLong);
        assert_eq!(intraline("b", &long, Similarity::NONE), Intraline::TooLong);
    }

    #[test]
    fn similarity_takes_ratios_from_0_to_1() {
        assert_eq!(Similarity::from_ratio(0.0), Some(Similarity::NONE));
        assert_eq!(Similarity::from_ratio(0.5), Some(Similarity::DEFAULT));
        assert_eq!(Similarity::from_ratio(0.25).map(Similarity::ratio), Some(0.25));
        assert_eq!(Similarity::from_ratio(1.0).map(Similarity::ratio), Some(1.0));
        assert_eq!(Similarity::from_ratio(-0.01), None);
        assert_eq!(Similarity::from_ratio(1.01), None);
        assert_eq!(Similarity::from_ratio(f32::NAN), None);
    }

    #[test]
    fn options_from_a_journal_without_the_floor_take_the_default() {
        let options: DiffOptions =
            serde_json::from_str(r#"{"algorithm":"Histogram","whitespace":"None"}"#).unwrap();
        assert_eq!(options.intraline, Similarity::DEFAULT);
    }

    // Properties. Small alphabets make lines repeat, which is where diffs go wrong.

    const PROPTEST_SEED: u64 = 0x7121_AD00;
    const PROPTEST_CASES: u32 = 512;

    fn config() -> Config {
        Config {
            cases: PROPTEST_CASES,
            rng_seed: RngSeed::Fixed(PROPTEST_SEED),
            ..Config::default()
        }
    }

    fn line_strategy() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("a\n".to_owned()),
            Just("b\n".to_owned()),
            Just("}\n".to_owned()),
            Just("a \n".to_owned()),
            Just(" a\n".to_owned()),
            Just("a\r\n".to_owned()),
            Just("a\tb\n".to_owned()),
            Just("a  b\n".to_owned()),
            Just("\n".to_owned()),
        ]
    }

    fn file_strategy() -> impl Strategy<Value = String> {
        (
            prop::collection::vec(line_strategy(), 0..24),
            prop_oneof![Just(""), Just("a"), Just("b ")],
        )
            .prop_map(|(lines, last)| lines.concat() + last)
    }

    fn algorithm_strategy() -> impl Strategy<Value = Algorithm> {
        prop::sample::select(ALGORITHMS.to_vec())
    }

    fn mode_strategy() -> impl Strategy<Value = Whitespace> {
        prop::sample::select(MODES.to_vec())
    }

    /// Hunks are ordered, disjoint, in bounds and non-empty, and every line outside them
    /// pairs with an equal-keyed line on the other side.
    fn check_line_hunks(before: &Text, after: &Text, hunks: &[Hunk], mode: Whitespace) {
        for h in hunks {
            assert!(!h.before.is_empty() || !h.after.is_empty(), "empty hunk {h:?}");
        }
        // Each unchanged stretch runs from one hunk's end to the next hunk's start.
        let ends = iter::once((0, 0)).chain(hunks.iter().map(|h| (h.before.end, h.after.end)));
        let starts = hunks
            .iter()
            .map(|h| (h.before.start, h.after.start))
            .chain(iter::once((before.line_count(), after.line_count())));
        for ((b0, a0), (b1, a1)) in ends.zip(starts) {
            assert!(b1 >= b0 && a1 >= a0, "hunks out of order or out of bounds");
            assert_eq!(b1 - b0, a1 - a0, "unchanged stretch has equal length");
            for (x, y) in (b0..b1).zip(a0..a1) {
                assert_eq!(
                    line_key(before.line(x), mode.into()),
                    line_key(after.line(y), mode.into())
                );
            }
        }
    }

    /// Replacing each hunk's `before` lines with its `after` lines gives `after` exactly.
    fn apply_line_hunks(before: &Text, after: &Text, hunks: &[Hunk]) -> String {
        let mut out = String::new();
        let mut at = 0;
        for h in hunks {
            out.extend((at..h.before.start).map(|n| before.line(n)));
            out.extend(h.after.clone().map(|n| after.line(n)));
            at = h.before.end;
        }
        out.extend((at..before.line_count()).map(|n| before.line(n)));
        out
    }

    proptest! {
        #![proptest_config(config())]

        #[test]
        fn line_hunks_rebuild_after_without_a_mode(
            before in file_strategy(),
            after in file_strategy(),
            algorithm in algorithm_strategy(),
        ) {
            let (b, a) = (text(&before), text(&after));
            let hunks = diff_lines(&b, &a, &DiffOptions { algorithm, ..DiffOptions::default() });
            check_line_hunks(&b, &a, &hunks, Whitespace::None);
            prop_assert_eq!(apply_line_hunks(&b, &a, &hunks), after);
        }

        #[test]
        fn line_hunks_pair_equal_keys_in_every_mode(
            before in file_strategy(),
            after in file_strategy(),
            algorithm in algorithm_strategy(),
            mode in mode_strategy(),
        ) {
            let (b, a) = (text(&before), text(&after));
            let hunks = diff_lines(&b, &a, &DiffOptions { algorithm, whitespace: mode, ..DiffOptions::default() });
            check_line_hunks(&b, &a, &hunks, mode);
        }

        #[test]
        fn identical_files_have_no_hunks_in_any_mode(
            file in file_strategy(),
            algorithm in algorithm_strategy(),
            mode in mode_strategy(),
        ) {
            let t = text(&file);
            prop_assert_eq!(diff_lines(&t, &t, &DiffOptions { algorithm, whitespace: mode, ..DiffOptions::default() }), vec![]);
        }

        #[test]
        fn word_hunks_rebuild_after(
            before in "[ab é😀]{0,16}",
            after in "[ab é😀]{0,16}",
        ) {
            let hunks = diff_words(&before, &after);
            let mut out = String::new();
            let mut at = 0;
            for h in &hunks {
                prop_assert!(h.before.start >= at, "word hunks out of order");
                prop_assert!(!h.before.is_empty() || !h.after.is_empty(), "empty hunk");
                out.push_str(&before[at..h.before.start]);
                out.push_str(&after[h.after.clone()]);
                at = h.before.end;
            }
            out.push_str(&before[at..]);
            prop_assert_eq!(out, after);
        }
    }
}
