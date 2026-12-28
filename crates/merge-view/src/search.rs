//! Search in the top panes (spec §5): a literal query over every visible input, matched as the
//! editors' search matches, with ASCII case folding when the search ignores case.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use aho_corasick::{AhoCorasick, Input};
use merge_core::document::MergeDocument;
use merge_core::merge3::{Region, Source};
use merge_core::text::Text;

use crate::rows::{RowIx, RowMap};

/// Whether a search tells upper from lower case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Sensitive,
    /// ASCII letters only, as the editors' search folds them.
    Insensitive,
}

/// A match where the top panes show it: its row, input, line, and bytes in that line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub row: RowIx,
    pub source: Source,
    pub line: usize,
    pub bytes: Range<usize>,
}

/// A query the matcher cannot take.
#[derive(Debug, thiserror::Error)]
#[error("cannot search for this query")]
pub struct SearchError(#[from] aho_corasick::BuildError);

/// Stops a search once a later one replaces it. Clones share the flag: the window keeps one
/// and the search thread checks another.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// One input's matches of a query: where each starts in the input, in byte order. A literal
/// query folds ASCII letters alone, so every match is as long as the query. Rows come from
/// [`Matches::locate`] for the matches in use, so a match costs one offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matches {
    pub source: Source,
    starts: Vec<usize>,
    len: usize,
}

impl Matches {
    #[must_use]
    pub fn count(&self) -> usize {
        self.starts.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// Match `index`'s bytes in the input.
    #[must_use]
    pub fn bytes(&self, index: usize) -> Option<Range<usize>> {
        self.starts.get(index).map(|&start| start..start + self.len)
    }

    /// The matches that start in `bytes` of the input, by index.
    #[must_use]
    pub fn starting_in(&self, bytes: &Range<usize>) -> Range<usize> {
        let first = self.starts.partition_point(|&start| start < bytes.start);
        first..first + self.starts[first..].partition_point(|&start| start < bytes.end)
    }

    /// The matches that hold a byte of `bytes` of the input, by index.
    #[must_use]
    pub fn touching(&self, bytes: &Range<usize>) -> Range<usize> {
        let before = self.len.saturating_sub(1);
        self.starting_in(&(bytes.start.saturating_sub(before)..bytes.end))
    }

    /// The first match starting at or after byte `at`, else the first; `None` without
    /// matches.
    #[must_use]
    pub fn first_from(&self, at: usize) -> Option<usize> {
        if self.starts.is_empty() {
            return None;
        }
        let first = self.starts.partition_point(|&start| start < at);
        Some(if first == self.starts.len() { 0 } else { first })
    }

    /// The match that starts at byte `at`.
    #[must_use]
    pub fn starting_at(&self, at: usize) -> Option<usize> {
        self.starts.binary_search(&at).ok()
    }

    /// Match `index` where the top panes show it. `text` is the input searched; `regions`
    /// and `rows`, the document's and the panes'.
    #[must_use]
    pub fn locate(
        &self,
        index: usize,
        text: &Text,
        regions: &[Region],
        rows: &RowMap,
    ) -> Option<Hit> {
        let bytes = self.bytes(index)?;
        let line = text.line_of_byte(bytes.start);
        let row = rows.row_of_input_line(regions, self.source, line)?;
        let start = line_bytes(text, line).start;
        Some(Hit { row, source: self.source, line, bytes: bytes.start - start..bytes.end - start })
    }
}

/// Line `line`'s bytes in `text`, its terminator included.
///
/// # Panics
///
/// If `line` is not below [`Text::line_count`].
#[must_use]
pub fn line_bytes(text: &Text, line: usize) -> Range<usize> {
    let start = text.span(0..line).len();
    start..start + text.line(line).len()
}

/// The first byte of `source` on or below row `row`: the start of the line the row shows, or
/// of the line after a filler row; the end of the input past its last line or past the rows.
#[must_use]
pub fn start_of_row(doc: &MergeDocument, rows: &RowMap, row: RowIx, source: Source) -> usize {
    let text = doc.inputs().text(source);
    let line = if row.get() < rows.row_count() {
        rows.line_at_row(doc, row, source).unwrap_or_else(|after| after)
    } else {
        text.line_count()
    };
    if line < text.line_count() { line_bytes(text, line).start } else { text.content().len() }
}

/// Every match of `query` in each of `texts`, one [`Matches`] per text, in the order given. An
/// empty query, or one holding a newline, matches nothing: a row shows one line. `None` once
/// `stop` is set: the search checks it before each span of `SCAN_SPAN` bytes, or of the
/// query's length less one if that is longer, and scans each span and up to the query's
/// length less one past it.
///
/// # Errors
///
/// [`SearchError`] when the query is too large for the matcher.
pub fn matches<'a>(
    texts: impl IntoIterator<Item = (Source, &'a Text)>,
    query: &str,
    case: Case,
    stop: &Stop,
) -> Result<Option<Vec<Matches>>, SearchError> {
    let sources = texts.into_iter();
    if query.is_empty() || query.contains('\n') {
        let none = |(source, _)| Matches { source, starts: Vec::new(), len: query.len() };
        return Ok(Some(sources.map(none).collect()));
    }
    let searcher =
        AhoCorasick::builder().ascii_case_insensitive(case == Case::Insensitive).build([query])?;
    Ok(sources
        .map(|(source, text)| {
            let starts = starts(&searcher, text, stop)?;
            Some(Matches { source, starts, len: query.len() })
        })
        .collect())
}

/// Bytes a search scans between checks of its [`Stop`]. The slowest scan measured, ignoring
/// case over a line of near misses of the query, takes 1.3 ms a MiB on an M4 Pro (`DESIGN.md`
/// §A14).
const SCAN_SPAN: usize = 1 << 20;

/// Where each of `searcher`'s matches in `text` starts; `None` once `stop` is set.
fn starts(searcher: &AhoCorasick, text: &Text, stop: &Stop) -> Option<Vec<usize>> {
    scan(searcher, text.content(), SCAN_SPAN, || stop.stopped())
}

/// Where each of `searcher`'s matches in `haystack` starts, scanned `span` bytes at a time;
/// `None` once `stopped` holds, which is asked before each span. Each scan reaches past its
/// span by the query's length less one, so it finds every match that starts inside the span,
/// and the next span starts after the last match taken, so matches never overlap. A span is
/// at least as long as that reach, so no byte is scanned more than twice.
fn scan(
    searcher: &AhoCorasick,
    haystack: &str,
    span: usize,
    mut stopped: impl FnMut() -> bool,
) -> Option<Vec<usize>> {
    let reach = searcher.max_pattern_len().saturating_sub(1);
    let span = span.max(reach);
    let mut starts = Vec::new();
    let mut at = 0;
    while at < haystack.len() {
        if stopped() {
            return None;
        }
        let cut = (at + span).min(haystack.len());
        let input = Input::new(haystack).span(at..(cut + reach).min(haystack.len()));
        let mut next = cut;
        for hit in searcher.find_iter(input).take_while(|hit| hit.start() < cut) {
            starts.push(hit.start());
            next = next.max(hit.end());
        }
        at = next;
    }
    // The list outlives the search; its growth leaves up to twice the room it needs.
    starts.shrink_to_fit();
    Some(starts)
}

/// The hit after `current` of `len`, wrapping to the first.
#[must_use]
pub fn next(len: usize, current: usize) -> usize {
    (current + 1) % len
}

/// The hit before `current` of `len`, wrapping to the last.
#[must_use]
pub fn previous(len: usize, current: usize) -> usize {
    (current + len - 1) % len
}

#[cfg(test)]
mod tests {
    use merge_core::testing::doc;

    use crate::rows::PaneSet;

    use super::*;

    const LEFT: Source = Source::Side(0);
    const BASE: Source = Source::Base(0);
    const RIGHT: Source = Source::Side(1);

    fn searched(
        doc: &MergeDocument,
        panes: PaneSet,
        query: &str,
        case: Case,
        stop: &Stop,
    ) -> Option<Vec<Matches>> {
        let texts = panes.sources().into_iter().map(|source| (source, doc.inputs().text(source)));
        matches(texts, query, case, stop).expect("a short query builds")
    }

    fn found(doc: &MergeDocument, panes: PaneSet, query: &str, case: Case) -> Vec<Matches> {
        searched(doc, panes, query, case, &Stop::default()).expect("not stopped")
    }

    /// Every match where the top panes show it, pane by pane, each pane's in byte order.
    fn located(doc: &MergeDocument, panes: PaneSet, query: &str, case: Case) -> Vec<Hit> {
        let rows = RowMap::new(doc, panes).expect("panes fit");
        found(doc, panes, query, case)
            .iter()
            .flat_map(|m| {
                let text = doc.inputs().text(m.source);
                (0..m.count()).map(|i| m.locate(i, text, doc.regions(), &rows).expect("shown"))
            })
            .collect()
    }

    /// `source`'s hits as line and bytes, in line and byte order.
    fn in_source(hits: &[Hit], source: Source) -> Vec<(usize, Range<usize>)> {
        hits.iter().filter(|h| h.source == source).map(|h| (h.line, h.bytes.clone())).collect()
    }

    /// Every start of `query` in `haystack`, scanned `span` bytes at a time.
    fn scanned(haystack: &str, query: &str, case: Case, span: usize) -> Vec<usize> {
        let searcher = AhoCorasick::builder()
            .ascii_case_insensitive(case == Case::Insensitive)
            .build([query])
            .expect("a short query");
        scan(&searcher, haystack, span, || false).expect("never stopped")
    }

    /// `expected` at every span from one byte to the whole haystack.
    fn assert_scans(haystack: &str, query: &str, case: Case, expected: &[usize]) {
        for span in 1..=haystack.len() {
            assert_eq!(scanned(haystack, query, case, span), expected, "span {span}");
        }
    }

    #[test]
    fn a_match_across_a_span_boundary_is_found_once() {
        assert_scans("abcdefgh", "def", Case::Sensitive, &[3]);
    }

    #[test]
    fn a_query_longer_than_a_span_is_found() {
        assert_scans("xxabcdefghxx", "abcdefgh", Case::Sensitive, &[2]);
    }

    #[test]
    fn spans_that_cut_a_character_keep_its_matches() {
        // `é` is two bytes: at 1..3 and 4..6.
        assert_scans("aébé", "é", Case::Sensitive, &[1, 4]);
    }

    #[test]
    fn spans_keep_ascii_case_folding() {
        assert_scans("AbAB ab", "ab", Case::Insensitive, &[0, 2, 5]);
    }

    #[test]
    fn spans_keep_matches_from_overlapping() {
        // `aa` in `aaaaa`: 0..2 and 2..4; the candidates at 1 and 3 overlap them.
        assert_scans("aaaaa", "aa", Case::Sensitive, &[0, 2]);
    }

    /// How many stop checks a scan of `haystack` for `y`, four bytes at a time, makes before it
    /// ends, with the stop set at check `stop_at`; and what it returns.
    fn stopped_at(haystack: &str, stop_at: usize) -> (usize, Option<Vec<usize>>) {
        const SPAN: usize = 4;
        let searcher = AhoCorasick::new(["y"]).expect("a short query");
        let mut checks = 0;
        let found = scan(&searcher, haystack, SPAN, || {
            checks += 1;
            checks >= stop_at
        });
        (checks, found)
    }

    #[test]
    fn a_query_longer_than_the_span_widens_each_span_to_its_reach() {
        // A 10-byte query reaches 9 bytes past a span. Spans of 4 would scan those 9 again
        // in every span: ten spans of 13 bytes over 40. Spans of 9 scan 18 bytes each at
        // most: five spans.
        let searcher = AhoCorasick::new(["yyyyyyyyyy"]).expect("a short query");
        let mut checks = 0;
        let found = scan(&searcher, &"x".repeat(40), 4, || {
            checks += 1;
            false
        });
        assert_eq!((checks, found), (5, Some(vec![])));
    }

    #[test]
    fn a_stop_ends_a_scan_of_one_line_without_a_match_within_a_span() {
        // One line of 40 bytes: ten spans. The stop set at the third check ends it there.
        assert_eq!(stopped_at(&"x".repeat(40), 3), (3, None));
    }

    #[test]
    fn a_stop_ends_a_scan_of_one_line_with_a_late_match_within_a_span() {
        let line = format!("{}y", "x".repeat(39));
        assert_eq!(stopped_at(&line, 3), (3, None));
        assert_eq!(stopped_at(&line, usize::MAX), (10, Some(vec![39])), "unstopped");
    }

    #[test]
    fn a_stopped_search_finds_nothing() {
        let stop = Stop::default();
        stop.stop();
        let m = searched(&inserted(), PaneSet::LeftBaseRight, "b", Case::Sensitive, &stop);
        assert_eq!(m, None);
    }

    /// Left `AB ab` holds `ab` at 3 and, ignoring case, at 0 too.
    fn cases() -> MergeDocument {
        doc("x\nab\nz\n", "x\nAB ab\nz\n", "x\nab\nz\nab\n")
    }

    #[test]
    fn a_case_sensitive_search_matches_exact_bytes() {
        let m = located(&cases(), PaneSet::LeftBaseRight, "ab", Case::Sensitive);
        assert_eq!(in_source(&m, LEFT), [(1, 3..5)]);
        assert_eq!(in_source(&m, BASE), [(1, 0..2)]);
        assert_eq!(in_source(&m, RIGHT), [(1, 0..2), (3, 0..2)]);
        assert_eq!(m.len(), 4);
    }

    #[test]
    fn a_case_insensitive_search_folds_ascii_letters() {
        let m = located(&cases(), PaneSet::LeftBaseRight, "ab", Case::Insensitive);
        assert_eq!(in_source(&m, LEFT), [(1, 0..2), (1, 3..5)]);
        assert_eq!(m.len(), 5);
        let upper = located(&cases(), PaneSet::LeftBaseRight, "AB", Case::Sensitive);
        assert_eq!(in_source(&upper, LEFT), [(1, 0..2)]);
        assert_eq!(upper.len(), 1);
    }

    #[test]
    fn case_folding_leaves_letters_outside_ascii() {
        let doc = doc("x\n", "é\n", "x\n");
        let folded = located(&doc, PaneSet::LeftRight, "É", Case::Insensitive);
        assert_eq!(folded, []);
        let exact = located(&doc, PaneSet::LeftRight, "é", Case::Insensitive);
        assert_eq!(in_source(&exact, LEFT), [(0, 0..2)]);
    }

    #[test]
    fn a_hidden_base_is_not_searched() {
        let m = found(&cases(), PaneSet::LeftRight, "ab", Case::Sensitive);
        assert_eq!(
            m.iter().map(|m| (m.source, m.count())).collect::<Vec<_>>(),
            [(LEFT, 1), (RIGHT, 2)]
        );
    }

    #[test]
    fn matches_do_not_overlap() {
        let doc = doc("x\n", "aaa\n", "x\n");
        let m = located(&doc, PaneSet::LeftRight, "aa", Case::Sensitive);
        assert_eq!(in_source(&m, LEFT), [(0, 0..2)]);
    }

    #[test]
    fn matches_sit_at_line_starts_and_ends_whatever_the_ending() {
        let doc = doc("x\n", "ba\r\nab", "x\n");
        let m = located(&doc, PaneSet::LeftRight, "b", Case::Sensitive);
        assert_eq!(in_source(&m, LEFT), [(0, 0..1), (1, 1..2)]);
    }

    #[test]
    fn a_query_with_a_newline_or_none_finds_nothing() {
        let doc = doc("a\nb\n", "a\nb\n", "a\nb\n");
        let counts = |query| -> Vec<usize> {
            found(&doc, PaneSet::LeftRight, query, Case::Sensitive)
                .iter()
                .map(Matches::count)
                .collect()
        };
        assert_eq!(counts("a\nb"), [0, 0]);
        assert_eq!(counts(""), [0, 0]);
    }

    /// Rows, base hidden: 0 `a|a`, 1 `bXb|-`, 2 `Y|-`, 3 `b|b`. With the base, 3 is `b|b|b`.
    /// Left's `b`s start at bytes 2, 4 and 8.
    fn inserted() -> MergeDocument {
        doc("a\nb\n", "a\nbXb\nY\nb\n", "a\nb\n")
    }

    fn hit(row: usize, source: Source, line: usize, bytes: Range<usize>) -> Hit {
        Hit { row: RowIx::new(row), source, line, bytes }
    }

    fn left_bs() -> Matches {
        found(&inserted(), PaneSet::LeftBaseRight, "b", Case::Sensitive).swap_remove(0)
    }

    #[test]
    fn an_input_line_has_the_row_that_shows_it() {
        let doc = inserted();
        let two = RowMap::new(&doc, PaneSet::LeftRight).expect("panes fit");
        assert_eq!(two.row_of_input_line(doc.regions(), LEFT, 3), Some(RowIx::new(3)));
        assert_eq!(two.row_of_input_line(doc.regions(), LEFT, 2), Some(RowIx::new(2)));
        assert_eq!(two.row_of_input_line(doc.regions(), RIGHT, 0), Some(RowIx::new(0)));
        assert_eq!(two.row_of_input_line(doc.regions(), RIGHT, 1), Some(RowIx::new(3)));
        assert_eq!(two.row_of_input_line(doc.regions(), RIGHT, 2), None, "past the end");
        assert_eq!(two.row_of_input_line(doc.regions(), BASE, 1), None, "base hidden");
        let three = RowMap::new(&doc, PaneSet::LeftBaseRight).expect("panes fit");
        assert_eq!(three.row_of_input_line(doc.regions(), BASE, 1), Some(RowIx::new(3)));
    }

    #[test]
    fn each_match_lies_on_the_row_that_shows_its_line() {
        let m = located(&inserted(), PaneSet::LeftBaseRight, "b", Case::Sensitive);
        assert_eq!(
            m,
            [
                hit(1, LEFT, 1, 0..1),
                hit(1, LEFT, 1, 2..3),
                hit(3, LEFT, 3, 0..1),
                hit(3, BASE, 1, 0..1),
                hit(3, RIGHT, 1, 0..1),
            ]
        );
    }

    #[test]
    fn a_later_panes_match_may_lie_on_an_earlier_row() {
        // Right changes line 0 and left line 1: rows 0 and 1 show one line of each pane.
        let doc = doc("a\nb\n", "a\nm\n", "m\nb\n");
        let m = located(&doc, PaneSet::LeftRight, "m", Case::Sensitive);
        assert_eq!(m, [hit(1, LEFT, 1, 0..1), hit(0, RIGHT, 0, 0..1)]);
    }

    #[test]
    fn a_match_that_starts_before_the_bytes_touches_them() {
        // `bcd` at 1..4 and 6..9.
        let m = Matches { source: LEFT, starts: vec![1, 6], len: 3 };
        assert_eq!(m.touching(&(3..6)), 0..1);
        assert_eq!(m.touching(&(4..6)), 1..1);
        assert_eq!(m.touching(&(3..7)), 0..2);
    }

    #[test]
    fn a_lines_matches_are_those_starting_in_it() {
        let (m, text) = (left_bs(), inserted().inputs().text(LEFT).clone());
        assert_eq!(m.starting_in(&line_bytes(&text, 1)), 0..2);
        assert_eq!(m.starting_in(&line_bytes(&text, 2)), 2..2);
        assert_eq!(m.starting_in(&line_bytes(&text, 3)), 2..3);
        assert_eq!(m.starting_in(&(10..10)), 3..3, "past the end");
    }

    #[test]
    fn a_row_starts_at_its_lines_first_byte() {
        let doc = inserted();
        let rows = RowMap::new(&doc, PaneSet::LeftRight).expect("panes fit");
        let start = |row, source| start_of_row(&doc, &rows, RowIx::new(row), source);
        assert_eq!(start(1, LEFT), 2);
        assert_eq!(start(3, LEFT), 8);
        assert_eq!(start(2, RIGHT), 2, "a filler row: the line after it");
        assert_eq!(start(4, LEFT), 10, "past the rows: the end");
        assert_eq!(start(4, RIGHT), 4, "past the rows: the end");
    }

    #[test]
    fn a_match_has_its_bytes_in_the_input() {
        let m = left_bs();
        assert_eq!(m.bytes(1), Some(4..5));
        assert_eq!(m.bytes(3), None);
    }

    #[test]
    fn stepping_wraps_at_both_ends() {
        assert_eq!(next(4, 0), 1);
        assert_eq!(next(4, 3), 0);
        assert_eq!(previous(4, 3), 2);
        assert_eq!(previous(4, 0), 3);
        assert_eq!(next(1, 0), 0);
        assert_eq!(previous(1, 0), 0);
    }

    #[test]
    fn the_first_match_from_a_byte_wraps_past_the_last() {
        let m = left_bs();
        assert_eq!(m.first_from(0), Some(0));
        assert_eq!(m.first_from(3), Some(1));
        assert_eq!(m.first_from(8), Some(2));
        assert_eq!(m.first_from(9), Some(0));
        let none = found(&inserted(), PaneSet::LeftRight, "q", Case::Sensitive).swap_remove(0);
        assert_eq!(none.first_from(0), None);
    }

    #[test]
    fn a_match_is_found_again_by_where_it_starts() {
        let m = left_bs();
        assert_eq!(m.starting_at(4), Some(1));
        assert_eq!(m.starting_at(3), None);
    }
}
