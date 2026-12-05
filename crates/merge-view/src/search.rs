//! Search in the top panes (spec §5): a literal query over every visible input, matched as the
//! editors' search matches, with ASCII case folding when the search ignores case.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use aho_corasick::AhoCorasick;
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

/// A match where the top panes show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub row: RowIx,
    /// The pane's position among the visible panes.
    pub pane: usize,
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

/// Every match of `query` in `texts`, each with the input it is, in pane order, on the row the
/// top panes show it on among `regions`: ordered by row, then pane, then byte. An empty query,
/// or one holding a newline, matches nothing: a row shows one line. `None` once `stop` is set:
/// the search checks it at each line and each match.
///
/// # Errors
///
/// [`SearchError`] when the query is too large for the matcher.
pub fn hits<'a>(
    texts: impl IntoIterator<Item = (Source, &'a Text)>,
    query: &str,
    case: Case,
    regions: &[Region],
    rows: &RowMap,
    stop: &Stop,
) -> Result<Option<Vec<Hit>>, SearchError> {
    if query.is_empty() || query.contains('\n') {
        return Ok(Some(Vec::new()));
    }
    let searcher =
        AhoCorasick::builder().ascii_case_insensitive(case == Case::Insensitive).build([query])?;
    let mut hits = Vec::new();
    for (pane, (source, text)) in texts.into_iter().enumerate() {
        for (line, content) in text.lines().enumerate() {
            if stop.stopped() {
                return Ok(None);
            }
            // The line's row, found at its first match.
            let mut row = None;
            for found in searcher.find_iter(content) {
                if stop.stopped() {
                    return Ok(None);
                }
                let Some(row) =
                    *row.get_or_insert_with(|| rows.row_of_input_line(regions, source, line))
                else {
                    break;
                };
                hits.push(Hit { row, pane, source, line, bytes: found.range() });
            }
        }
    }
    // Each pane's hits are in row and byte order; the sort interleaves the panes in place.
    hits.sort_unstable_by_key(|hit| (hit.row, hit.pane, hit.bytes.start));
    Ok(Some(hits))
}

/// The hits on `row`, in pane and byte order.
#[must_use]
pub fn in_row(hits: &[Hit], row: RowIx) -> &[Hit] {
    let start = hits.partition_point(|hit| hit.row < row);
    let end = start + hits[start..].partition_point(|hit| hit.row == row);
    &hits[start..end]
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

/// The first hit on or below `row`, else the first; `None` without hits.
#[must_use]
pub fn first_from(hits: &[Hit], row: RowIx) -> Option<usize> {
    if hits.is_empty() {
        return None;
    }
    let at = hits.partition_point(|hit| hit.row < row);
    Some(if at == hits.len() { 0 } else { at })
}

/// The hit in `source`'s line `line` that starts at byte `start`.
#[must_use]
pub fn position_of(hits: &[Hit], source: Source, line: usize, start: usize) -> Option<usize> {
    hits.iter().position(|hit| hit.source == source && hit.line == line && hit.bytes.start == start)
}

#[cfg(test)]
mod tests {
    use merge_core::testing::doc;

    use crate::rows::PaneSet;
    use merge_core::document::MergeDocument;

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
    ) -> Option<Vec<Hit>> {
        let rows = RowMap::new(doc, panes).expect("panes fit");
        let texts = panes.sources().into_iter().map(|source| (source, doc.inputs().text(source)));
        hits(texts, query, case, doc.regions(), &rows, stop).expect("a short query builds")
    }

    fn found(doc: &MergeDocument, panes: PaneSet, query: &str, case: Case) -> Vec<Hit> {
        searched(doc, panes, query, case, &Stop::default()).expect("not stopped")
    }

    /// `source`'s hits as line and bytes, in line and byte order.
    fn in_source(hits: &[Hit], source: Source) -> Vec<(usize, Range<usize>)> {
        hits.iter().filter(|h| h.source == source).map(|h| (h.line, h.bytes.clone())).collect()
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
        let m = found(&cases(), PaneSet::LeftBaseRight, "ab", Case::Sensitive);
        assert_eq!(in_source(&m, LEFT), [(1, 3..5)]);
        assert_eq!(in_source(&m, BASE), [(1, 0..2)]);
        assert_eq!(in_source(&m, RIGHT), [(1, 0..2), (3, 0..2)]);
        assert_eq!(m.len(), 4);
    }

    #[test]
    fn a_case_insensitive_search_folds_ascii_letters() {
        let m = found(&cases(), PaneSet::LeftBaseRight, "ab", Case::Insensitive);
        assert_eq!(in_source(&m, LEFT), [(1, 0..2), (1, 3..5)]);
        assert_eq!(m.len(), 5);
        let upper = found(&cases(), PaneSet::LeftBaseRight, "AB", Case::Sensitive);
        assert_eq!(in_source(&upper, LEFT), [(1, 0..2)]);
        assert_eq!(upper.len(), 1);
    }

    #[test]
    fn case_folding_leaves_letters_outside_ascii() {
        let doc = doc("x\n", "é\n", "x\n");
        let folded = found(&doc, PaneSet::LeftRight, "É", Case::Insensitive);
        assert_eq!(folded, []);
        let exact = found(&doc, PaneSet::LeftRight, "é", Case::Insensitive);
        assert_eq!(in_source(&exact, LEFT), [(0, 0..2)]);
    }

    #[test]
    fn a_hidden_base_is_not_searched() {
        let m = found(&cases(), PaneSet::LeftRight, "ab", Case::Sensitive);
        assert_eq!(in_source(&m, BASE), []);
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn matches_do_not_overlap() {
        let doc = doc("x\n", "aaa\n", "x\n");
        let m = found(&doc, PaneSet::LeftRight, "aa", Case::Sensitive);
        assert_eq!(in_source(&m, LEFT), [(0, 0..2)]);
    }

    #[test]
    fn matches_sit_at_line_starts_and_ends_whatever_the_ending() {
        let doc = doc("x\n", "ba\r\nab", "x\n");
        let m = found(&doc, PaneSet::LeftRight, "b", Case::Sensitive);
        assert_eq!(in_source(&m, LEFT), [(0, 0..1), (1, 1..2)]);
    }

    #[test]
    fn a_query_with_a_newline_or_none_finds_nothing() {
        let doc = doc("a\nb\n", "a\nb\n", "a\nb\n");
        assert_eq!(found(&doc, PaneSet::LeftRight, "a\nb", Case::Sensitive), []);
        assert_eq!(found(&doc, PaneSet::LeftRight, "", Case::Sensitive), []);
    }

    /// Rows, base hidden: 0 `a|a`, 1 `bXb|-`, 2 `Y|-`, 3 `b|b`. With the base, 3 is `b|b|b`.
    fn inserted() -> MergeDocument {
        doc("a\nb\n", "a\nbXb\nY\nb\n", "a\nb\n")
    }

    fn hit(row: usize, pane: usize, source: Source, line: usize, bytes: Range<usize>) -> Hit {
        Hit { row: RowIx::new(row), pane, source, line, bytes }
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
    fn hits_go_by_row_then_pane_then_byte() {
        let doc = inserted();
        let m = found(&doc, PaneSet::LeftBaseRight, "b", Case::Sensitive);
        assert_eq!(
            m,
            [
                hit(1, 0, LEFT, 1, 0..1),
                hit(1, 0, LEFT, 1, 2..3),
                hit(3, 0, LEFT, 3, 0..1),
                hit(3, 1, BASE, 1, 0..1),
                hit(3, 2, RIGHT, 1, 0..1),
            ]
        );
    }

    #[test]
    fn a_later_panes_hit_on_an_earlier_row_comes_first() {
        // Right changes line 0 and left line 1: rows 0 and 1 show one line of each pane.
        let doc = doc("a\nb\n", "a\nm\n", "m\nb\n");
        let hits = found(&doc, PaneSet::LeftRight, "m", Case::Sensitive);
        assert_eq!(hits, [hit(0, 1, RIGHT, 0, 0..1), hit(1, 0, LEFT, 1, 0..1)]);
    }

    #[test]
    fn a_left_pane_hit_comes_first_even_further_along_its_line() {
        let doc = doc("a\n", "xb\n", "b\n");
        let m = found(&doc, PaneSet::LeftRight, "b", Case::Sensitive);
        assert_eq!(m, [hit(0, 0, LEFT, 0, 1..2), hit(0, 1, RIGHT, 0, 0..1)]);
    }

    #[test]
    fn hits_without_the_base_number_the_panes_anew() {
        let doc = inserted();
        let hits = found(&doc, PaneSet::LeftRight, "b", Case::Sensitive);
        assert_eq!(hits.len(), 4);
        assert_eq!(hits[3], hit(3, 1, RIGHT, 1, 0..1));
    }

    #[test]
    fn a_rows_hits_are_those_on_it() {
        let doc = inserted();
        let hits = found(&doc, PaneSet::LeftBaseRight, "b", Case::Sensitive);
        assert_eq!(in_row(&hits, RowIx::new(1)), &hits[0..2]);
        assert_eq!(in_row(&hits, RowIx::new(2)), []);
        assert_eq!(in_row(&hits, RowIx::new(3)), &hits[2..5]);
        assert_eq!(in_row(&hits, RowIx::new(9)), []);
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
    fn the_first_hit_from_a_row_wraps_past_the_last() {
        let doc = inserted();
        let hits = found(&doc, PaneSet::LeftBaseRight, "b", Case::Sensitive);
        assert_eq!(first_from(&hits, RowIx::new(0)), Some(0));
        assert_eq!(first_from(&hits, RowIx::new(2)), Some(2));
        assert_eq!(first_from(&hits, RowIx::new(3)), Some(2));
        assert_eq!(first_from(&hits, RowIx::new(4)), Some(0));
        assert_eq!(first_from(&[], RowIx::new(0)), None);
    }

    #[test]
    fn a_hit_is_found_again_by_where_it_starts() {
        let doc = inserted();
        let hits = found(&doc, PaneSet::LeftBaseRight, "b", Case::Sensitive);
        assert_eq!(position_of(&hits, LEFT, 1, 2), Some(1));
        assert_eq!(position_of(&hits, BASE, 1, 0), Some(3));
        assert_eq!(position_of(&hits, LEFT, 1, 1), None);
    }
}
