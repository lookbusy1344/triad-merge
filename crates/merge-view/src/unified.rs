//! The diff window's unified view (spec §5, two-way mode): one read-only text holding the
//! unchanged lines, and for each change its left lines, deleted, then its right lines,
//! inserted, with both sides' line numbers.
//!
//! Unchanged lines show the right side's text, as a unified diff's context does. A side's
//! last line without a terminator gets one when more lines follow it, so no two lines join.

use std::ops::Range;

use merge_core::diff2::{Kind2, Region2, RopeSlice, Side};
use merge_core::index::RegionIx;

use crate::lookalikes::Lookalikes;
use crate::rows::number_digits;

/// What a unified line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Unchanged,
    /// A left line a change replaces or removes.
    Deleted,
    /// A right line a change puts in.
    Inserted,
}

/// A run of unified lines of one kind from one region, up to the next run's start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Run {
    line: usize,
    byte: usize,
    kind: LineKind,
    /// The left and right line, from 0, that the run's first line stands for. Only the
    /// sides the kind shows are read.
    left: usize,
    right: usize,
    /// The byte where the run's first line starts in the side it shows.
    source: usize,
    region: RegionIx,
}

/// The unified view of one version of both texts. It keeps the runs, O(regions); the text
/// goes to the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unified {
    runs: Vec<Run>,
    lines: usize,
    bytes: usize,
    digits: usize,
}

impl Unified {
    /// The unified view of `left` and `right` over `regions`, which cover both texts in
    /// order, and its text.
    #[must_use]
    pub fn build(left: RopeSlice<'_>, right: RopeSlice<'_>, regions: &[Region2]) -> (Self, String) {
        let mut text = String::with_capacity(left.len_bytes() + right.len_bytes());
        let mut runs = Vec::with_capacity(2 * regions.len());
        let mut lines = 0;
        for (index, region) in regions.iter().enumerate() {
            let region_ix = RegionIx::new(index);
            let parts: &[(LineKind, Side)] = match region.kind {
                Kind2::Unchanged => &[(LineKind::Unchanged, Side::Right)],
                Kind2::Changed | Kind2::Ignored => {
                    &[(LineKind::Deleted, Side::Left), (LineKind::Inserted, Side::Right)]
                }
            };
            for &(kind, side) in parts {
                let span = region.lines(side);
                if span.is_empty() {
                    continue;
                }
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                let source = match side {
                    Side::Left => left,
                    Side::Right => right,
                };
                let bytes = source.line_to_byte(span.start)..source.line_to_byte(span.end);
                runs.push(Run {
                    line: lines,
                    byte: text.len(),
                    kind,
                    left: region.left.start,
                    right: region.right.start,
                    source: bytes.start,
                    region: region_ix,
                });
                source.byte_slice(bytes).chunks().for_each(|chunk| text.push_str(chunk));
                lines += span.len();
            }
        }
        let longest = left.len_lines().max(right.len_lines());
        let digits = number_digits(longest);
        (Self { runs, lines, bytes: text.len(), digits }, text)
    }

    /// The number of unified lines.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.lines
    }

    /// The run holding unified line `line`, if any.
    fn run(&self, line: usize) -> Option<&Run> {
        if line >= self.lines {
            return None;
        }
        let at = self.runs.partition_point(|run| run.line <= line);
        at.checked_sub(1).map(|i| &self.runs[i])
    }

    #[must_use]
    pub fn kind(&self, line: usize) -> Option<LineKind> {
        self.run(line).map(|run| run.kind)
    }

    /// The left and right line numbers, from 1, of unified line `line`: a deleted line has
    /// no right number, an inserted one no left number.
    #[must_use]
    pub fn numbers(&self, line: usize) -> [Option<usize>; 2] {
        let Some(run) = self.run(line) else {
            return [None, None];
        };
        let offset = line - run.line;
        let left = Some(run.left + offset + 1);
        let right = Some(run.right + offset + 1);
        match run.kind {
            LineKind::Unchanged => [left, right],
            LineKind::Deleted => [left, None],
            LineKind::Inserted => [None, right],
        }
    }

    /// The width of [`Unified::label`], in characters: two columns and a space between.
    #[must_use]
    pub fn label_width(&self) -> usize {
        2 * self.digits + 1
    }

    /// Unified line `line`'s numbers as the gutter draws them, each right-aligned in its
    /// column, an absent one blank.
    #[must_use]
    pub fn label(&self, line: usize) -> String {
        let column = |number: Option<usize>| number.map_or_else(String::new, |n| n.to_string());
        let [left, right] = self.numbers(line).map(column);
        let digits = self.digits;
        format!("{left:>digits$} {right:>digits$}")
    }

    /// The byte ranges of the unified text's lines of `kind`, a range per run, in order.
    pub fn bytes_of(&self, kind: LineKind) -> impl Iterator<Item = Range<usize>> + '_ {
        let ends = self.runs.iter().skip(1).map(|run| run.byte).chain([self.bytes]);
        self.runs
            .iter()
            .zip(ends)
            .filter(move |(run, _)| run.kind == kind)
            .map(|(run, end)| run.byte..end)
    }

    /// The marks of `left` and `right`, each found on its own text, in bytes of the unified
    /// text: the left marks on the deleted lines and the right marks on the others.
    #[must_use]
    pub fn marks(&self, left: &Lookalikes, right: &Lookalikes) -> Vec<Range<usize>> {
        let ends = self.runs.iter().skip(1).map(|run| run.line).chain([self.lines]);
        self.runs
            .iter()
            .zip(ends)
            .flat_map(|(run, end)| {
                let (side, first) = match run.kind {
                    LineKind::Deleted => (left, run.left),
                    LineKind::Unchanged | LineKind::Inserted => (right, run.right),
                };
                let shift = |byte: usize| byte - run.source + run.byte;
                side.in_lines(first..first + (end - run.line))
                    .map(move |bytes| shift(bytes.start)..shift(bytes.end))
            })
            .collect()
    }

    /// The region unified line `line` belongs to.
    #[must_use]
    pub fn region_at(&self, line: usize) -> Option<RegionIx> {
        self.run(line).map(|run| run.region)
    }

    /// The bytes of `region`'s unified lines, from its first run to the next region's; none
    /// for a region without lines.
    #[must_use]
    pub fn region_bytes(&self, region: RegionIx) -> Option<Range<usize>> {
        let first = self.runs.iter().position(|run| run.region == region)?;
        let after = self.runs[first..].iter().position(|run| run.region != region);
        let end = after.map_or(self.bytes, |n| self.runs[first + n].byte);
        Some(self.runs[first].byte..end)
    }

    /// The first unified line of `region`; none for a region without lines.
    #[must_use]
    pub fn first_line(&self, region: RegionIx) -> Option<usize> {
        self.runs.iter().find(|run| run.region == region).map(|run| run.line)
    }
}

#[cfg(test)]
mod tests {
    use merge_core::diff::DiffOptions;
    use merge_core::diff2::{Rope, regions};
    use merge_core::testing::text;

    use super::*;
    use LineKind::{Deleted, Inserted, Unchanged};

    fn unified(left: &str, right: &str) -> (Unified, String) {
        let found = regions(&text(left), &text(right), &DiffOptions::default());
        let (left, right) = (Rope::from_str(left), Rope::from_str(right));
        Unified::build(left.slice(..), right.slice(..), &found)
    }

    fn kinds(view: &Unified) -> Vec<Option<LineKind>> {
        (0..view.line_count()).map(|line| view.kind(line)).collect()
    }

    fn numbers(view: &Unified) -> Vec<[Option<usize>; 2]> {
        (0..view.line_count()).map(|line| view.numbers(line)).collect()
    }

    #[test]
    fn a_change_shows_its_left_lines_then_its_right_lines() {
        let (view, text) = unified("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(text, "a\nb\nB\nc\n");
        assert_eq!(kinds(&view), [Some(Unchanged), Some(Deleted), Some(Inserted), Some(Unchanged)]);
        assert_eq!(
            numbers(&view),
            [[Some(1), Some(1)], [Some(2), None], [None, Some(2)], [Some(3), Some(3)]]
        );
        assert_eq!(view.kind(4), None);
        assert_eq!(view.numbers(4), [None, None]);
    }

    #[test]
    fn labels_right_align_each_column_in_at_least_three_digits() {
        let (view, _) = unified("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(view.label_width(), 7);
        let labels: Vec<String> = (0..4).map(|line| view.label(line)).collect();
        assert_eq!(labels, ["  1   1", "  2    ", "      2", "  3   3"]);
        // 1,000 lines take four digits a column.
        let long: String = (0..1000).map(|n| n.to_string() + "\n").collect();
        let (view, _) = unified(&long, &long);
        assert_eq!(view.label_width(), 9);
        assert_eq!(view.label(999), "1000 1000");
    }

    #[test]
    fn numbers_count_each_side_through_insertions_and_deletions() {
        let (view, text) = unified("a\nx\ny\nb\n", "a\nb\nz\n");
        assert_eq!(text, "a\nx\ny\nb\nz\n");
        assert_eq!(
            numbers(&view),
            [
                [Some(1), Some(1)],
                [Some(2), None],
                [Some(3), None],
                [Some(4), Some(2)],
                [None, Some(3)],
            ]
        );
    }

    #[test]
    fn unchanged_lines_show_the_right_sides_text() {
        let all =
            DiffOptions { whitespace: merge_core::diff::Whitespace::All, ..DiffOptions::default() };
        let (l, r) = ("a \nb\n", "a\nB\n");
        let found = regions(&text(l), &text(r), &all);
        let (lr, rr) = (Rope::from_str(l), Rope::from_str(r));
        let (_, unified_text) = Unified::build(lr.slice(..), rr.slice(..), &found);
        assert_eq!(unified_text, "a\nb\nB\n");
    }

    #[test]
    fn a_last_line_without_a_terminator_gets_one_when_lines_follow() {
        let (view, text) = unified("a\nb", "a\nc");
        assert_eq!(text, "a\nb\nc");
        assert_eq!(view.bytes_of(Deleted).collect::<Vec<_>>(), vec![2..4]);
        assert_eq!(view.bytes_of(Inserted).collect::<Vec<_>>(), vec![4..5]);
        let (_, text) = unified("a\nb\n", "a\nb");
        assert_eq!(text, "a\nb\nb");
    }

    #[test]
    fn bytes_of_a_kind_give_a_range_per_run() {
        let (view, text) = unified("1\n2\n3\n4\n5\n", "1\nB\n3\n4\nE\n");
        assert_eq!(text, "1\n2\nB\n3\n4\n5\nE\n");
        assert_eq!(view.bytes_of(Deleted).collect::<Vec<_>>(), [2..4, 10..12]);
        assert_eq!(view.bytes_of(Inserted).collect::<Vec<_>>(), [4..6, 12..14]);
        assert_eq!(view.bytes_of(Unchanged).collect::<Vec<_>>(), [0..2, 6..10]);
    }

    #[test]
    fn regions_map_to_their_first_unified_line_and_back() {
        // Regions: 0 unchanged (1), 1 changed (2 → B), 2 unchanged (3 4), 3 changed (5 → E).
        let (view, _) = unified("1\n2\n3\n4\n5\n", "1\nB\n3\n4\nE\n");
        let at: Vec<Option<usize>> =
            (0..view.line_count()).map(|line| view.region_at(line).map(RegionIx::get)).collect();
        assert_eq!(at, [Some(0), Some(1), Some(1), Some(2), Some(2), Some(3), Some(3)]);
        assert_eq!(view.first_line(RegionIx::new(3)), Some(5));
        assert_eq!(view.first_line(RegionIx::new(4)), None);
        assert_eq!(view.region_at(7), None);
    }

    #[test]
    fn a_regions_bytes_run_from_its_first_line_to_its_last() {
        // Text: 1 0..2, 2 2..4, B 4..6, 3 6..8, 4 8..10, 5 10..12, E 12..14.
        let (view, _) = unified("1\n2\n3\n4\n5\n", "1\nB\n3\n4\nE\n");
        let bytes = |region| view.region_bytes(RegionIx::new(region));
        assert_eq!(bytes(0), Some(0..2));
        assert_eq!(bytes(1), Some(2..6), "the deleted line and the inserted one");
        assert_eq!(bytes(2), Some(6..10));
        assert_eq!(bytes(3), Some(10..14), "the last region runs to the end");
        assert_eq!(bytes(4), None, "past the regions");
    }

    #[test]
    fn empty_texts_give_an_empty_view() {
        let (view, text) = unified("", "");
        assert_eq!((view.line_count(), text.as_str()), (0, ""));
        assert_eq!(view.region_at(0), None);
        assert_eq!(view.first_line(RegionIx::new(0)), None);
    }

    fn rust() -> merge_syntax::syntax::Grammar {
        merge_syntax::syntax::Grammar::new(
            merge_syntax::language::Language::Rust.grammar(),
            "rust",
            "[(line_comment) (block_comment)] @comment (string_literal) @string",
            "",
        )
        .expect("the query compiles")
    }

    /// The marks of the unified view of `left` and `right`, each side searched as Rust.
    fn unified_marks(left: &str, right: &str) -> (String, Vec<Range<usize>>) {
        let (view, unified_text) = unified(left, right);
        let grammar = rust();
        let [left, right] = [left, right].map(|side| Lookalikes::find(&text(side), Some(&grammar)));
        (unified_text, view.marks(&left, &right))
    }

    #[test]
    #[expect(clippy::single_range_in_vec_init, reason = "the view holds one mark")]
    fn an_unchanged_line_takes_the_marks_of_the_right_side() {
        // The right side drops the block comment around a line with an en dash: the dash
        // is code on the right, so the unified line marks it, at bytes 13..16 of "let a = b – c;".
        let (text, marks) =
            unified_marks("/*\nlet a = b \u{2013} c;\n*/\n", "let a = b \u{2013} c;\n");
        assert_eq!(text, "/*\nlet a = b \u{2013} c;\n*/\n");
        assert_eq!(marks, [3 + 10..3 + 13]);
    }

    #[test]
    #[expect(clippy::single_range_in_vec_init, reason = "the view holds one mark")]
    fn a_deleted_line_takes_the_marks_of_the_left_side() {
        // The left side puts the dash in code, the right side in a comment.
        // Text: "x\n" 0..2, the left line 2..19, the right line 19..39.
        let (text, marks) =
            unified_marks("x\nlet a = b \u{2013} c;\n", "x\n// let a = b \u{2013} c;\n");
        assert_eq!(text, "x\nlet a = b \u{2013} c;\n// let a = b \u{2013} c;\n");
        assert_eq!(marks, [2 + 10..2 + 13]);
    }

    #[test]
    fn letters_map_from_both_sides_in_byte_order() {
        // Left line 1 `is_аdmin`, right line 1 `is_admin_о`, an unchanged line 2 `о_x`.
        // Text: "a\n" 0..2, left 2..12, right 12..24, "\u{043E}_x\n" 24..29.
        let (_, marks) =
            unified_marks("a\nis_\u{0430}dmin\n\u{043E}_x\n", "a\nis_admin_\u{043E}\n\u{043E}_x\n");
        assert_eq!(marks, [2 + 3..2 + 5, 12 + 9..12 + 11, 24..26]);
    }

    #[test]
    fn an_insertion_into_an_empty_file_is_all_inserted() {
        let (view, text) = unified("", "a\nb\n");
        assert_eq!(text, "a\nb\n");
        assert_eq!(numbers(&view), [[None, Some(1)], [None, Some(2)]]);
    }
}
