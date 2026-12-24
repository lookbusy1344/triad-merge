//! Aligned rows for the top panes (spec §5): each region takes as many rows as its longest
//! visible pane, and shorter panes get filler rows at the region's end.

use merge_core::document::{Applied, MergeDocument};
use merge_core::index::RegionIx;
use merge_core::lengths::RegionLengths;
use merge_core::merge3::{Inputs, Region, Source};
use smallvec::SmallVec;
use std::fmt;

/// The inputs shown in the top panes, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneSet {
    LeftRight,
    LeftBaseRight,
    /// The first `of` sides of an n-way merge, after the bases that show. A collapsed input has
    /// a strip in place of its pane.
    Sides {
        of: usize,
        /// The bases that show, each with its own text ([`distinct_bases`]).
        bases: InputSet,
        collapsed_sides: InputSet,
        collapsed_bases: InputSet,
    },
}

/// Some of the sides, or some of the bases, of a merge. It holds the first 64: no more can
/// collapse, and no more bases can show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputSet(u64);

impl InputSet {
    const NONE: Self = Self(0);

    const fn bit(index: usize) -> u64 {
        if index < u64::BITS as usize { 1 << index } else { 0 }
    }

    #[must_use]
    pub const fn contains(self, index: usize) -> bool {
        self.0 & Self::bit(index) != 0
    }

    const fn toggled(self, index: usize) -> Self {
        Self(self.0 ^ Self::bit(index))
    }

    const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The indices that it holds, in ascending order.
    fn iter(self) -> impl Iterator<Item = usize> {
        (0..u64::BITS as usize).filter(move |&index| self.contains(index))
    }
}

impl FromIterator<usize> for InputSet {
    fn from_iter<T: IntoIterator<Item = usize>>(indices: T) -> Self {
        Self(indices.into_iter().fold(0, |all, index| all | Self::bit(index)))
    }
}

/// The first base with each text among the bases of `inputs`. The parents of a jj merge often
/// share one base, which the conflict then holds more than once.
#[must_use]
pub fn distinct_bases(inputs: &Inputs) -> InputSet {
    let text = |index: usize| inputs.bases()[index].content();
    let mut distinct: SmallVec<[usize; PANES]> = SmallVec::new();
    for index in 0..inputs.bases().len() {
        if !distinct.iter().any(|&first| text(first) == text(index)) {
            distinct.push(index);
        }
    }
    distinct.into_iter().collect()
}

/// A column of the top panes, from the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// The pane with this index in [`PaneSet::sources`].
    Pane(usize),
    /// The strip of this collapsed input.
    Strip(Source),
}

impl PaneSet {
    /// The input each pane shows, in order.
    #[must_use]
    pub fn sources(self) -> SmallVec<[Source; PANES]> {
        self.shown().into_iter().filter(|&source| !self.is_collapsed(source)).collect()
    }

    /// The first `n` sides, each in a pane, without a base.
    #[must_use]
    pub const fn sides(n: usize) -> Self {
        Self::Sides {
            of: n,
            bases: InputSet::NONE,
            collapsed_sides: InputSet::NONE,
            collapsed_bases: InputSet::NONE,
        }
    }

    /// The panes with the bases of `inputs` shown or hidden. They are between left and right in
    /// a three-way merge, and before the sides in a wider one, where each opens in a pane.
    #[must_use]
    pub fn with_base(self, shown: bool, inputs: &Inputs) -> Self {
        match self {
            PaneSet::LeftRight | PaneSet::LeftBaseRight if shown => PaneSet::LeftBaseRight,
            PaneSet::LeftRight | PaneSet::LeftBaseRight => PaneSet::LeftRight,
            PaneSet::Sides { of, collapsed_sides, .. } => PaneSet::Sides {
                of,
                bases: if shown { distinct_bases(inputs) } else { InputSet::NONE },
                collapsed_sides,
                collapsed_bases: InputSet::NONE,
            },
        }
    }

    /// The panes with each collapsed input open.
    #[must_use]
    pub const fn opened(self) -> Self {
        match self {
            PaneSet::LeftRight | PaneSet::LeftBaseRight => self,
            PaneSet::Sides { of, bases, .. } => PaneSet::Sides {
                of,
                bases,
                collapsed_sides: InputSet::NONE,
                collapsed_bases: InputSet::NONE,
            },
        }
    }

    /// Whether a base shows, in a pane or as a strip.
    #[must_use]
    pub const fn shows_base(self) -> bool {
        match self {
            PaneSet::LeftRight => false,
            PaneSet::LeftBaseRight => true,
            PaneSet::Sides { bases, .. } => !bases.is_empty(),
        }
    }

    /// The number of base `index` among the bases that show, from 1. None when it is the only
    /// one.
    #[must_use]
    pub fn base_number(self, index: usize) -> Option<usize> {
        let PaneSet::Sides { bases, .. } = self else { return None };
        let place = bases.iter().position(|base| base == index)?;
        (bases.iter().count() > 1).then_some(place + 1)
    }

    /// The inputs with a column, a pane or a strip, in order. Their lines set the rows. A
    /// collapsed input counts, so its strip has a row for each of its conflicts, and no row
    /// moves when it collapses.
    #[must_use]
    pub fn shown(self) -> SmallVec<[Source; PANES]> {
        match self {
            PaneSet::LeftRight => [Source::Side(0), Source::Side(1)].into_iter().collect(),
            PaneSet::LeftBaseRight => {
                [Source::Side(0), Source::Base(0), Source::Side(1)].into_iter().collect()
            }
            PaneSet::Sides { of, bases, .. } => {
                bases.iter().map(Source::Base).chain((0..of).map(Source::Side)).collect()
            }
        }
    }

    const fn is_collapsed(self, source: Source) -> bool {
        match (self, source) {
            (PaneSet::Sides { collapsed_sides, .. }, Source::Side(side)) => {
                collapsed_sides.contains(side)
            }
            (PaneSet::Sides { collapsed_bases, .. }, Source::Base(base)) => {
                collapsed_bases.contains(base)
            }
            _ => false,
        }
    }

    /// The panes with at most `limit` of them open: the last bases collapse first, then the last
    /// sides. One side stays open, and a three-way merge keeps its panes.
    #[must_use]
    pub fn at_most(self, limit: usize) -> Self {
        let bases = |panes: Self| panes.last_open(|source| matches!(source, Source::Base(_)));
        let sides = |panes: Self| panes.last_open(|source| matches!(source, Source::Side(_)));
        self.collapsed_while_over(limit, bases).collapsed_while_over(limit, sides)
    }

    /// The panes with their last bases collapsed until at most `limit` panes are open, or only
    /// the first base is. The sides stay as they are.
    #[must_use]
    pub fn with_bases_at_most(self, limit: usize) -> Self {
        // The base at index 0 is the first one with its text, so it always has a column.
        let bases = |panes: Self| panes.last_open(|source| matches!(source, Source::Base(1..)));
        self.collapsed_while_over(limit, bases)
    }

    fn collapsed_while_over(self, limit: usize, next: impl Fn(Self) -> Option<Source>) -> Self {
        std::iter::successors(Some(self), |&panes| {
            (panes.sources().len() > limit).then(|| panes.toggled(next(panes)?)).flatten()
        })
        .last()
        .unwrap_or(self)
    }

    /// The last open input that `kind` takes.
    fn last_open(self, kind: impl Fn(&Source) -> bool) -> Option<Source> {
        self.sources().into_iter().rfind(kind)
    }

    /// The panes and the strips, in the order of [`Self::shown`].
    #[must_use]
    pub fn columns(self) -> SmallVec<[Column; PANES]> {
        let mut pane = 0..;
        self.shown()
            .into_iter()
            .filter_map(|source| {
                if self.is_collapsed(source) {
                    Some(Column::Strip(source))
                } else {
                    pane.next().map(Column::Pane)
                }
            })
            .collect()
    }

    /// Whether pane `pane` has a column on its left, and so a divider.
    #[must_use]
    pub fn divided(self, pane: usize) -> bool {
        self.columns().first() != Some(&Column::Pane(pane))
    }

    /// Whether the pane of `source` can collapse: a base, or a side with a different side open.
    #[must_use]
    pub fn collapses(self, source: Source) -> bool {
        let PaneSet::Sides { .. } = self else { return false };
        let open = self.sources();
        open.contains(&source)
            && match source {
                Source::Base(_) => true,
                Source::Side(side) => {
                    let sides = open.iter().filter(|source| matches!(source, Source::Side(_)));
                    InputSet::bit(side) != 0 && sides.count() > 1
                }
            }
    }

    /// The panes with `source` collapsed, or open again. None when it is the only open side,
    /// or cannot collapse.
    #[must_use]
    pub fn toggled(self, source: Source) -> Option<Self> {
        let PaneSet::Sides { of, bases, collapsed_sides, collapsed_bases } = self else {
            return None;
        };
        (self.is_collapsed(source) || self.collapses(source)).then(|| match source {
            Source::Side(side) => {
                let collapsed_sides = collapsed_sides.toggled(side);
                PaneSet::Sides { of, bases, collapsed_sides, collapsed_bases }
            }
            Source::Base(base) => {
                let collapsed_bases = collapsed_bases.toggled(base);
                PaneSet::Sides { of, bases, collapsed_sides, collapsed_bases }
            }
        })
    }
}

/// Panes held inline in a [`Row`]; more spill to the heap.
const PANES: usize = 3;

/// The fewest digits a column of line numbers holds, as the editors' own line numbers.
pub const MIN_NUMBER_DIGITS: usize = 3;

/// The digits a column of line numbers up to `last` takes: at least [`MIN_NUMBER_DIGITS`].
#[must_use]
pub fn number_digits(last: usize) -> usize {
    (last.max(1).ilog10() as usize + 1).max(MIN_NUMBER_DIGITS)
}

/// One row of the top panes: per pane, the input line it shows, or `None` for a filler row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub region: RegionIx,
    pub cells: SmallVec<[Option<usize>; PANES]>,
}

/// The document lacks an input a pane shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no {input:?} to show: the merge has {sides} sides and {bases} bases")]
pub struct PaneError {
    pub input: Source,
    pub sides: usize,
    pub bases: usize,
}

/// The index of a row of the top panes. A row is not a result line: a region can hold more of
/// one than of the other.
///
/// ```
/// # use merge_core::index::RegionIx;
/// # use merge_view::rows::{RowIx, RowMap};
/// fn region(rows: &RowMap, row: RowIx) -> RegionIx {
///     rows.region_of_row(row)
/// }
/// ```
///
/// ```compile_fail,E0308
/// # use merge_core::index::{Line, RegionIx};
/// # use merge_view::rows::RowMap;
/// fn region(rows: &RowMap, line: Line) -> RegionIx {
///     rows.region_of_row(line)
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RowIx(usize);

impl RowIx {
    #[must_use]
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }

    /// The row `rows` below this one.
    #[must_use]
    pub const fn plus(self, rows: usize) -> Self {
        Self(self.0 + rows)
    }

    /// How many rows this one is below `first`.
    ///
    /// # Panics
    ///
    /// If this row is above `first`.
    #[must_use]
    pub const fn since(self, first: Self) -> usize {
        self.0 - first.0
    }
}

impl fmt::Display for RowIx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Row counts per region. Finding a row's region and a region's first row cost O(log n).
#[derive(Debug, Clone)]
pub struct RowMap {
    sources: SmallVec<[Source; PANES]>,
    rows: RegionLengths,
}

impl RowMap {
    /// # Errors
    ///
    /// [`PaneError`] when `panes` shows an input `doc` does not have.
    pub fn new(doc: &MergeDocument, panes: PaneSet) -> Result<Self, PaneError> {
        let (sources, aligned) = (panes.sources(), panes.shown());
        let (sides, bases) =
            doc.regions().first().map_or((0, 0), |r| (r.sides.len(), r.bases.len()));
        if let Some(&input) = aligned.iter().find(|&&s| match s {
            Source::Side(i) => i >= sides,
            Source::Base(i) => i >= bases,
        }) {
            return Err(PaneError { input, sides, bases });
        }
        let rows = RegionLengths::new(Self::counts(&aligned, doc.regions()));
        Ok(Self { sources, rows })
    }

    /// The pane showing `source`, if one does.
    #[must_use]
    pub fn pane_of(&self, source: Source) -> Option<usize> {
        self.sources.iter().position(|&s| s == source)
    }

    #[must_use]
    pub fn row_count(&self) -> usize {
        self.rows.total()
    }

    /// [`Self::row`] for a row held across commands: none past the last row.
    #[must_use]
    pub fn get_row(&self, doc: &MergeDocument, index: RowIx) -> Option<Row> {
        (index.get() < self.row_count()).then(|| self.row(doc, index))
    }

    /// # Panics
    ///
    /// If `index` is not below [`RowMap::row_count`].
    #[must_use]
    pub fn row(&self, doc: &MergeDocument, index: RowIx) -> Row {
        let region = self.region_of_row(index);
        let k = index.since(self.first_row(region));
        let r = doc.region(region);
        Row {
            region,
            cells: self
                .sources
                .iter()
                .map(|&s| {
                    let lines = range(r, s);
                    (k < lines.len()).then_some(lines.start + k)
                })
                .collect(),
        }
    }

    /// The region showing row `index`.
    ///
    /// # Panics
    ///
    /// If `index` is not below [`RowMap::row_count`].
    #[must_use]
    #[expect(
        clippy::panic,
        reason = "a row past the end is a caller's bug, as with slice indexing"
    )]
    pub fn region_of_row(&self, index: RowIx) -> RegionIx {
        let region = self
            .rows
            .containing(index.get())
            .unwrap_or_else(|| panic!("row {index} of {}", self.row_count()));
        RegionIx::new(region)
    }

    /// The first row of `region`. A region with no rows starts where the next one does.
    ///
    /// # Panics
    ///
    /// If `region` is past the region count.
    #[must_use]
    pub fn first_row(&self, region: RegionIx) -> RowIx {
        RowIx::new(self.rows.start(region.get()))
    }

    /// The row showing `source`'s line `line` among `regions`, the document's; `None` when no pane shows `source` or the line
    /// is past its end.
    #[must_use]
    pub fn row_of_input_line(
        &self,
        regions: &[Region],
        source: Source,
        line: usize,
    ) -> Option<RowIx> {
        if !self.sources.contains(&source) {
            return None;
        }
        // Each input's lines run through the regions in order, so the first region ending
        // after `line` holds it.
        let region = regions.partition_point(|r| range(r, source).end <= line);
        let lines = range(regions.get(region)?, source);
        lines
            .contains(&line)
            .then(|| self.first_row(RegionIx::new(region)).plus(line - lines.start))
    }

    /// The line of `source` row `index` shows: `Ok` with the line, or `Err` with the line after
    /// the row on a filler row, which is the line count past the input's last line.
    ///
    /// # Errors
    ///
    /// The line after a filler row, as above.
    ///
    /// # Panics
    ///
    /// If `index` is not below [`RowMap::row_count`].
    pub fn line_at_row(
        &self,
        doc: &MergeDocument,
        index: RowIx,
        source: Source,
    ) -> Result<usize, usize> {
        let region = self.region_of_row(index);
        let k = index.since(self.first_row(region));
        let lines = range(doc.region(region), source);
        if k < lines.len() { Ok(lines.start + k) } else { Err(lines.end) }
    }

    /// Rows of `region`.
    #[must_use]
    pub fn rows_in(&self, region: RegionIx) -> usize {
        self.rows.len(region.get())
    }

    /// Follow a command. Rows change only when regions merged or split.
    pub fn update(&mut self, doc: &MergeDocument, applied: &Applied) {
        if applied.regions_changed {
            self.rows = RegionLengths::new(Self::counts(&self.sources, doc.regions()));
        }
    }

    fn counts(sources: &[Source], regions: &[Region]) -> Vec<usize> {
        regions
            .iter()
            .map(|r| sources.iter().map(|&s| range(r, s).len()).max().unwrap_or(0))
            .collect()
    }
}

/// The base lines `source` deleted in `region`: some when `source` is a side with no lines in
/// it and the first base has lines. Its filler rows mark a deletion,
/// not lines another input added.
#[must_use]
pub fn deleted_lines(region: &Region, source: Source) -> Option<usize> {
    let base = region.bases.first().map_or(0, ExactSizeIterator::len);
    (matches!(source, Source::Side(_)) && range(region, source).is_empty() && base > 0)
        .then_some(base)
}

/// The lines of `source` in `region`. Its rows show them from the first, then filler rows.
#[must_use]
pub fn range(region: &Region, source: Source) -> std::ops::Range<usize> {
    match source {
        Source::Side(i) => region.sides[i].clone(),
        Source::Base(i) => region.bases[i].clone(),
    }
}

#[cfg(test)]
mod tests {
    use merge_core::document::{Command, EditBatch, Labels, MergeOptions, TextPatch};
    use merge_core::merge3::{Inputs, Kind};
    use merge_core::testing::{doc, text};

    use super::*;

    fn rows(doc: &MergeDocument, panes: PaneSet) -> Vec<(usize, Vec<Option<usize>>)> {
        let map = RowMap::new(doc, panes).expect("panes fit");
        (0..map.row_count())
            .map(|i| {
                let row = map.row(doc, RowIx::new(i));
                (row.region.get(), row.cells.to_vec())
            })
            .collect()
    }

    #[test]
    fn line_numbers_take_three_digits_at_least_then_one_per_power_of_ten() {
        let digits: Vec<usize> =
            [0, 1, 999, 1000, 9999, 10_000, 999_999, 1_000_000].map(number_digits).to_vec();
        assert_eq!(digits, [3, 3, 3, 4, 4, 5, 6, 7]);
    }

    #[test]
    fn a_row_past_the_last_is_absent() {
        // One unchanged region of two lines: rows 0 and 1.
        let doc = doc("a\nb\n", "a\nb\n", "a\nb\n");
        let map = RowMap::new(&doc, PaneSet::sides(2)).expect("two sides");
        let cells = |row| map.get_row(&doc, RowIx::new(row)).map(|row| row.cells.to_vec());
        assert_eq!(cells(1), Some(vec![Some(1), Some(1)]));
        assert_eq!(cells(2), None);
    }

    #[test]
    fn a_filler_row_names_the_line_after_it() {
        // Rows: 0 a|a, 1 X|-, 2 Y|-, 3 b|b.
        let doc = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        let map = RowMap::new(&doc, PaneSet::LeftRight).expect("panes fit");
        let line = |row, source| map.line_at_row(&doc, RowIx::new(row), source);
        let (left, right) = (Source::Side(0), Source::Side(1));
        assert_eq!([0, 1, 2, 3].map(|row| line(row, left)), [Ok(0), Ok(1), Ok(2), Ok(3)]);
        assert_eq!([0, 1, 2, 3].map(|row| line(row, right)), [Ok(0), Err(1), Err(1), Ok(1)]);
    }

    #[test]
    fn a_filler_row_after_the_last_line_names_the_line_count() {
        // Rows: 0 a|a, 1 X|-.
        let doc = doc("a\n", "a\nX\n", "a\n");
        let map = RowMap::new(&doc, PaneSet::LeftBaseRight).expect("panes fit");
        assert_eq!(map.line_at_row(&doc, RowIx::new(1), Source::Base(0)), Err(1));
        assert_eq!(map.line_at_row(&doc, RowIx::new(1), Source::Side(1)), Err(1));
        assert_eq!(map.line_at_row(&doc, RowIx::new(1), Source::Side(0)), Ok(1));
    }

    #[test]
    fn row_distances_count_rows_between() {
        assert_eq!(RowIx::new(5).plus(2), RowIx::new(7));
        assert_eq!(RowIx::new(7).since(RowIx::new(5)), 2);
        assert_eq!(RowIx::new(5).since(RowIx::new(5)), 0);
    }

    #[test]
    fn an_insertion_gets_filler_rows_on_the_other_side() {
        let doc = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        assert_eq!(
            rows(&doc, PaneSet::LeftRight),
            [
                (0, vec![Some(0), Some(0)]),
                (1, vec![Some(1), None]),
                (1, vec![Some(2), None]),
                (2, vec![Some(3), Some(1)]),
            ]
        );
    }

    #[test]
    fn the_base_pane_adds_its_own_cells() {
        let doc = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        assert_eq!(
            rows(&doc, PaneSet::LeftBaseRight),
            [
                (0, vec![Some(0), Some(0), Some(0)]),
                (1, vec![Some(1), None, None]),
                (1, vec![Some(2), None, None]),
                (2, vec![Some(3), Some(1), Some(1)]),
            ]
        );
    }

    #[test]
    fn a_conflict_takes_its_longest_side() {
        let doc = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR1\nR2\nc\n");
        assert_eq!(
            rows(&doc, PaneSet::LeftBaseRight),
            [
                (0, vec![Some(0), Some(0), Some(0)]),
                (1, vec![Some(1), Some(1), Some(1)]),
                (1, vec![None, None, Some(2)]),
                (2, vec![Some(2), Some(2), Some(3)]),
            ]
        );
    }

    #[test]
    fn a_deletion_on_both_sides_has_rows_only_with_the_base_pane() {
        let doc = doc("a\nb\nc\n", "a\nc\n", "a\nc\n");
        let map = RowMap::new(&doc, PaneSet::LeftRight).expect("panes fit");
        assert_eq!(
            rows(&doc, PaneSet::LeftRight),
            [(0, vec![Some(0), Some(0)]), (2, vec![Some(1), Some(1)])]
        );
        assert_eq!(
            (
                map.first_row(RegionIx::new(1)).get(),
                map.first_row(RegionIx::new(2)).get(),
                map.rows_in(RegionIx::new(1))
            ),
            (1, 1, 0)
        );
        assert_eq!(rows(&doc, PaneSet::LeftBaseRight)[1], (1, vec![None, Some(1), None]));
    }

    fn deleted(doc: &MergeDocument, region: RegionIx) -> Vec<Option<usize>> {
        PaneSet::LeftBaseRight
            .sources()
            .into_iter()
            .map(|s| deleted_lines(doc.region(region), s))
            .collect()
    }

    #[test]
    fn a_side_that_deletes_base_lines_in_a_conflict_marks_the_deletion() {
        // Left deletes b, c; right changes them. One conflict: base 1..3, left 1..1, right 1..3.
        let doc = doc("a\nb\nc\nz\n", "a\nz\n", "a\nB\nC\nz\n");
        assert_eq!(doc.regions()[1].kind, Kind::Conflict);
        assert_eq!(deleted(&doc, RegionIx::new(1)), [Some(2), None, None]);
    }

    #[test]
    fn a_one_side_deletion_marks_only_the_deleting_side() {
        let doc = doc("a\nb\nz\n", "a\nb\nz\n", "a\nz\n");
        assert_eq!(doc.regions()[1].kind, Kind::OneSide(1));
        assert_eq!(deleted(&doc, RegionIx::new(1)), [None, None, Some(1)]);
    }

    #[test]
    fn a_deletion_on_both_sides_marks_both() {
        let doc = doc("a\nb\nc\nz\n", "a\nz\n", "a\nz\n");
        assert_eq!(doc.regions()[1].kind, Kind::AllSame);
        assert_eq!(deleted(&doc, RegionIx::new(1)), [Some(2), None, Some(2)]);
    }

    #[test]
    fn an_insertion_is_no_deletion() {
        // Left inserts X: base and right have no lines in the region.
        let doc = doc("a\nz\n", "a\nX\nz\n", "a\nz\n");
        assert_eq!(deleted(&doc, RegionIx::new(1)), [None, None, None]);
    }

    #[test]
    fn a_shorter_change_is_no_deletion() {
        // Left turns b, c into one line: filler rows, but left still has lines.
        let doc = doc("a\nb\nc\nz\n", "a\nL\nz\n", "a\nb\nc\nz\n");
        assert_eq!(deleted(&doc, RegionIx::new(1)), [None, None, None]);
    }

    #[test]
    fn unchanged_regions_mark_nothing() {
        let doc = doc("a\n", "a\n", "a\n");
        assert_eq!(deleted(&doc, RegionIx::new(0)), [None, None, None]);
    }

    #[test]
    fn three_sides_show_one_cell_each() {
        let inputs = Inputs::new(
            vec![text("a\nb\n"), text("a\nb\n"), text("a\nB\nB2\n")],
            vec![text("a\nb\n"), text("a\nb\n")],
        )
        .expect("three sides, two bases");
        let doc =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        assert_eq!(
            rows(&doc, PaneSet::sides(3)),
            [
                (0, vec![Some(0), Some(0), Some(0)]),
                (1, vec![Some(1), Some(1), Some(1)]),
                (1, vec![None, None, Some(2)]),
            ]
        );
    }

    #[test]
    fn a_collapsed_side_keeps_its_rows() {
        // Side 2 alone has a second line in region 1.
        let inputs = Inputs::new(
            vec![text("a\nb\n"), text("a\nb\n"), text("a\nB\nB2\n")],
            vec![text("a\nb\n"), text("a\nb\n")],
        )
        .expect("three sides, two bases");
        let doc =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        let panes = PaneSet::sides(3).toggled(Source::Side(2)).expect("two others are open");
        assert_eq!(
            rows(&doc, panes),
            [(0, vec![Some(0), Some(0)]), (1, vec![Some(1), Some(1)]), (1, vec![None, None])]
        );
    }

    #[test]
    fn a_collapsed_side_is_a_strip_in_its_place() {
        let panes = PaneSet::sides(3).toggled(Source::Side(1)).expect("two others are open");
        assert_eq!(panes.sources()[..], [Source::Side(0), Source::Side(2)]);
        assert_eq!(
            panes.columns()[..],
            [Column::Pane(0), Column::Strip(Source::Side(1)), Column::Pane(1)]
        );
        assert_eq!(panes.toggled(Source::Side(1)), Some(PaneSet::sides(3)));
    }

    #[test]
    fn the_last_open_side_and_the_panes_of_a_three_way_merge_do_not_collapse() {
        let one = PaneSet::sides(3)
            .toggled(Source::Side(0))
            .and_then(|two| two.toggled(Source::Side(1)))
            .expect("side 2 open");
        assert_eq!(one.toggled(Source::Side(2)), None);
        assert!(!one.collapses(Source::Side(2)));
        assert_eq!(PaneSet::LeftBaseRight.toggled(Source::Base(0)), None);
        assert!(!PaneSet::LeftRight.collapses(Source::Side(0)));
        // Past the last side that a set holds.
        assert_eq!(PaneSet::sides(70).toggled(Source::Side(64)), None);
        assert_eq!(PaneSet::sides(3).toggled(Source::Side(3)), None);
    }

    /// Four sides over three bases. The first and the last base are the same.
    fn over_two_bases() -> MergeDocument {
        let inputs = Inputs::new(
            ["w\n", "x\n", "y\n", "z\n"].map(text).to_vec(),
            ["b\n", "c\nd\n", "b\n"].map(text).to_vec(),
        );
        let inputs = inputs.expect("four sides, three bases");
        MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels")
    }

    #[test]
    fn each_different_base_shows_once_before_the_sides() {
        let doc = over_two_bases();
        let hidden = PaneSet::sides(4);
        let shown = hidden.with_base(true, doc.inputs());
        assert_eq!(
            shown.sources()[..],
            [
                Source::Base(0),
                Source::Base(1),
                Source::Side(0),
                Source::Side(1),
                Source::Side(2),
                Source::Side(3)
            ]
        );
        assert_eq!([0, 1, 2].map(|base| shown.base_number(base)), [Some(1), Some(2), None]);
        assert_eq!([hidden, shown].map(PaneSet::shows_base), [false, true]);
        assert_eq!(shown.with_base(false, doc.inputs()), hidden);
        // Base 1 has the only second line.
        assert_eq!(rows(&doc, shown).len(), 2);
        assert_eq!(rows(&doc, hidden).len(), 1);
    }

    #[test]
    fn one_base_has_no_number() {
        let inputs =
            Inputs::new(["x\n", "y\n", "z\n"].map(text).to_vec(), ["b\n"; 2].map(text).to_vec());
        let shown = PaneSet::sides(3).with_base(true, &inputs.expect("three sides, two bases"));
        assert_eq!(shown.sources().len(), 4);
        assert_eq!(shown.base_number(0), None);
    }

    #[test]
    fn a_base_collapses_and_does_not_count_as_an_open_side() {
        let doc = over_two_bases();
        let shown = PaneSet::sides(2).with_base(true, doc.inputs());
        let strip = shown.toggled(Source::Base(0)).expect("a base collapses");
        assert_eq!(
            strip.columns()[..],
            [Column::Strip(Source::Base(0)), Column::Pane(0), Column::Pane(1), Column::Pane(2)]
        );
        assert_eq!(strip.toggled(Source::Base(0)), Some(shown));
        // Two bases stay open beside the last side, which cannot collapse.
        let one = shown.toggled(Source::Side(0)).expect("side 1 is open");
        assert_eq!(one.toggled(Source::Side(1)), None);
        // Hidden and shown again, the base opens in its pane, and the side stays collapsed.
        let again = strip.toggled(Source::Side(0)).expect("side 1 is open");
        let again = again.with_base(false, doc.inputs()).with_base(true, doc.inputs());
        assert_eq!(again, one);
        assert_eq!(PaneSet::sides(2).toggled(Source::Base(0)), None);
    }

    #[test]
    fn the_last_bases_collapse_before_the_last_sides() {
        let doc = over_two_bases();
        let shown = PaneSet::sides(4).with_base(true, doc.inputs());
        let [b0, b1] = [0, 1].map(Source::Base);
        let [s0, s1, s2, s3] = [0, 1, 2, 3].map(Source::Side);
        let open = |limit| shown.at_most(limit).sources().to_vec();
        assert_eq!(open(6), [b0, b1, s0, s1, s2, s3]);
        assert_eq!(open(5), [b0, s0, s1, s2, s3]);
        assert_eq!(open(4), [s0, s1, s2, s3]);
        assert_eq!(open(2), [s0, s1]);
        // One side stays open.
        assert_eq!(open(0), [s0]);
        // Each collapsed input keeps its column.
        assert_eq!(shown.at_most(2).columns().len(), 6);
        assert_eq!(PaneSet::LeftBaseRight.at_most(1), PaneSet::LeftBaseRight);
    }

    #[test]
    fn bases_collapse_without_the_sides() {
        let doc = over_two_bases();
        let shown = PaneSet::sides(4).with_base(true, doc.inputs());
        assert_eq!(shown.with_bases_at_most(5).sources().len(), 5);
        // The first base stays open over the limit.
        let sides = [0, 1, 2, 3].map(Source::Side);
        assert_eq!(
            shown.with_bases_at_most(2).sources()[..],
            [&[Source::Base(0)], &sides[..]].concat()
        );
    }

    #[test]
    fn a_pane_without_an_input_is_an_error() {
        let doc = doc("a\n", "a\n", "a\n");
        assert_eq!(
            RowMap::new(&doc, PaneSet::sides(3)).err(),
            Some(PaneError { input: Source::Side(2), sides: 2, bases: 1 })
        );
    }

    #[test]
    fn empty_inputs_have_no_rows() {
        let doc = doc("", "", "");
        let map = RowMap::new(&doc, PaneSet::LeftBaseRight).expect("panes fit");
        assert_eq!((map.row_count(), map.first_row(RegionIx::new(0)).get()), (0, 0));
    }

    #[test]
    fn rows_follow_a_merging_edit_and_its_undo() {
        // Regions: a | L (left only) | m | R (right only) | z. Result "a\nL\nm\nR\nz\n".
        let mut doc = doc("a\nm\nz\n", "a\nL\nm\nz\n", "a\nm\nR\nz\n");
        let mut map = RowMap::new(&doc, PaneSet::LeftRight).expect("panes fit");
        assert_eq!((map.row_count(), map.first_row(RegionIx::new(4)).get()), (5, 4));

        // Deleting "\nm\nR" joins L, m and R into one region: left 1..3, right 1..3.
        let delete = TextPatch { range: 3..7, text: String::new() };
        let applied = doc.apply(Command::Edit(EditBatch(vec![delete]))).expect("edit");
        assert_eq!(doc.regions().len(), 3);
        map.update(&doc, &applied);
        assert_eq!(map.row_count(), 4);
        assert_eq!(map.row(&doc, RowIx::new(2)).cells.to_vec(), [Some(2), Some(2)]);
        assert_eq!(
            (map.row(&doc, RowIx::new(3)).region.get(), map.first_row(RegionIx::new(2)).get()),
            (2, 3)
        );

        let applied = doc.apply(Command::Undo).expect("undo");
        map.update(&doc, &applied);
        assert_eq!((map.row_count(), map.first_row(RegionIx::new(4)).get()), (5, 4));
        assert_eq!(map.row(&doc, RowIx::new(3)).cells.to_vec(), [None, Some(2)]);
    }

    #[test]
    fn a_pick_leaves_the_rows_alone() {
        let mut doc = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        let mut map = RowMap::new(&doc, PaneSet::LeftRight).expect("panes fit");
        let applied = doc
            .apply(Command::Toggle { region: RegionIx::new(1), source: Source::Side(1) })
            .expect("toggle");
        map.update(&doc, &applied);
        assert_eq!((map.row_count(), map.rows_in(RegionIx::new(1))), (4, 2));
    }
}
