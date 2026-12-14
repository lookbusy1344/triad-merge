//! Collapsed unchanged regions in the two-way diff (spec §5): which lines each side hides, the
//! fold row that stands in for them, and which folds the user opened.
//!
//! An unchanged region keeps `context` lines at each end that faces a change and hides the
//! rest, when that hides at least [`MIN_FOLDED_LINES`]. The first region keeps no lines at its
//! top and the last none at its bottom. Both sides of an unchanged region have the same number
//! of lines, so each side hides as many lines as the other and the panes stay level.

use std::ops::Range;

use merge_core::diff2::{DiffDocument, Kind2, Region2, Side};
use merge_core::edit::TextPatch;
use merge_core::index::RegionIx;

use crate::spacer::{FOLD_ROWS, LineSpacer, RegionSpacer};

/// The fewest lines a fold hides: one hidden line takes no less room than its fold row.
pub const MIN_FOLDED_LINES: usize = 2;

/// The lines one unchanged region hides on each side; as many on each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    pub left: Range<usize>,
    pub right: Range<usize>,
}

impl Fold {
    #[must_use]
    pub fn lines(&self, side: Side) -> Range<usize> {
        match side {
            Side::Left => self.left.clone(),
            Side::Right => self.right.clone(),
        }
    }

    /// The number of lines hidden on each side.
    #[must_use]
    pub fn len(&self) -> usize {
        self.left.len()
    }

    /// Always false: a fold hides at least [`MIN_FOLDED_LINES`].
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }
}

/// The unchanged regions the user opened, by their lines on each side. Edits move them with
/// the text, so they survive a recompute that renumbers the regions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Opened {
    regions: Vec<Fold>,
}

impl Opened {
    /// Open the unchanged region that `fold` hides lines of.
    pub fn open(&mut self, fold: &Fold) {
        self.regions.push(fold.clone());
    }

    /// Close every region.
    pub fn clear(&mut self) {
        self.regions.clear();
    }

    /// Whether the user opened an unchanged region that shares lines with `region`.
    #[must_use]
    pub fn holds(&self, region: &Region2) -> bool {
        self.regions
            .iter()
            .any(|open| overlaps(&open.left, &region.left) || overlaps(&open.right, &region.right))
    }

    /// Move the opened lines on `side` past `edit`.
    pub fn shift(&mut self, side: Side, edit: &LineEdit) {
        let (from, delta) = (edit.lines.end, edit.delta);
        for open in &mut self.regions {
            let lines = match side {
                Side::Left => &mut open.left,
                Side::Right => &mut open.right,
            };
            if lines.start >= from {
                lines.start = lines.start.saturating_add_signed(delta);
            }
            if lines.end >= from {
                lines.end = lines.end.saturating_add_signed(delta);
            }
            lines.end = lines.end.max(lines.start);
        }
    }

    /// Open the folds of `folds` that `patches` to `side` touch, and move the opened lines
    /// past them. The patches' offsets are in the text before any of them: `line_start` gives
    /// the line of one of its bytes and the byte that line starts at, and `slice` a run of its
    /// bytes.
    pub fn note_patches<S: AsRef<str>>(
        &mut self,
        folds: &[Fold],
        side: Side,
        patches: &[TextPatch],
        line_start: impl Fn(usize) -> (usize, usize),
        slice: impl Fn(Range<usize>) -> S,
    ) {
        // The last patch first, so the lines of the ones before it stay put.
        for patch in patches.iter().rev() {
            let (line, head) = line_start(patch.range.start);
            // From the start of the patch's first line, so a replace-all that keeps most of
            // the text names only the lines that differ.
            let old = slice(head..patch.range.end);
            let edit = LineEdit::spliced(old.as_ref(), patch.range.start - head, &patch.text, line);
            for touched in folds_over(folds, side, edit.lines.clone()) {
                self.open(touched);
            }
            self.shift(side, &edit);
        }
    }

    /// Keep only the regions `doc` still has, by their current lines: after a recompute.
    pub fn renew(&mut self, doc: &DiffDocument) {
        let regions = doc
            .regions()
            .iter()
            .filter(|region| region.kind == Kind2::Unchanged && self.holds(region))
            .map(|region| Fold { left: region.left.clone(), right: region.right.clone() })
            .collect();
        self.regions = regions;
    }
}

/// The lines a text edit changes, after the lines its old and new text share at either end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineEdit {
    /// The old lines the edit changes; empty for whole lines put in before `lines.start`.
    /// Old lines from `lines.end` on move by `delta`.
    pub lines: Range<usize>,
    /// The change in the line count.
    pub delta: isize,
}

impl LineEdit {
    /// The edit that replaces `old` with `new`. Both start at the start of line `line`.
    #[must_use]
    pub fn new(old: &str, new: &str, line: usize) -> Self {
        Self::spliced(old, 0, new, line)
    }

    /// The edit that replaces `old` with `old[..kept]` then `insert`, as a patch does that
    /// starts `kept` bytes into its first line. `old` starts at the start of line `line`.
    #[must_use]
    pub fn spliced(old: &str, kept: usize, insert: &str, line: usize) -> Self {
        let (old, insert) = (old.as_bytes(), insert.as_bytes());
        // The new text starts with `old[..kept]`, so it shares at least those bytes.
        let prefix = kept + common(old[kept..].iter(), insert.iter());
        let suffix = common(old[prefix..].iter().rev(), insert[prefix - kept..].iter().rev());
        let changed = &old[prefix..old.len() - suffix];
        let start = line + breaks(&old[..prefix]);
        let end = match changed.split_last() {
            // The line of the last changed byte is the last changed line.
            Some((_, before_last)) => start + breaks(before_last) + 1,
            // Text put in at a line start changes no old line.
            None if prefix == 0 || old[prefix - 1] == b'\n' => start,
            None => start + 1,
        };
        let new_breaks = breaks(&old[..kept]) + breaks(insert);
        Self { lines: start..end, delta: new_breaks.cast_signed() - breaks(old).cast_signed() }
    }
}

/// The number of leading items `a` and `b` share.
fn common<'a>(a: impl Iterator<Item = &'a u8>, b: impl Iterator<Item = &'a u8>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

#[expect(
    clippy::naive_bytecount,
    reason = "a patch is a few lines, a replace-all's whole text at most; not worth a dependency"
)]
fn breaks(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&byte| byte == b'\n').count()
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// The folds of `doc`'s unchanged regions with `context` lines kept at each end that faces a
/// change, leaving out the regions in `opened`. Sorted by line.
#[must_use]
pub fn folds(doc: &DiffDocument, context: usize, opened: &Opened) -> Vec<Fold> {
    let regions = doc.regions();
    let last = regions.len().saturating_sub(1);
    regions
        .iter()
        .enumerate()
        .filter(|(_, region)| region.kind == Kind2::Unchanged && !opened.holds(region))
        .filter_map(|(ix, region)| {
            let top = if ix == 0 { 0 } else { context };
            let bottom = if ix == last { 0 } else { context };
            let hidden = region.left.len().checked_sub(top + bottom)?;
            (hidden >= MIN_FOLDED_LINES).then(|| {
                let at = |lines: &Range<usize>| lines.start + top..lines.start + top + hidden;
                Fold { left: at(&region.left), right: at(&region.right) }
            })
        })
        .collect()
}

/// The fold whose row sits above `line` on `side`: the one whose hidden lines end there.
#[must_use]
pub fn fold_above(folds: &[Fold], side: Side, line: usize) -> Option<&Fold> {
    folds.iter().find(|fold| fold.lines(side).end == line)
}

/// The folds that hide any line of `lines` on `side`.
pub fn folds_over(
    folds: &[Fold],
    side: Side,
    lines: Range<usize>,
) -> impl Iterator<Item = &Fold> + '_ {
    folds.iter().filter(move |fold| {
        let hidden = fold.lines(side);
        hidden.start < lines.end.max(lines.start + 1) && lines.start < hidden.end
    })
}

/// A fold row: a spacer row above `line` that names how many lines the fold hides. `before`
/// spacer rows sit above `line` ahead of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldRow {
    pub line: usize,
    pub before: usize,
    pub hidden: usize,
}

/// `side`'s spacers with `folds` collapsed, and the fold rows among them.
///
/// A spacer above a hidden line moves to the line after the fold, since the editor drops
/// spacers on hidden lines; it levels the change above the fold, so it stays ahead of the
/// fold row. Each fold adds one spacer row above the line after it, after the last line for a
/// fold at the end. `folds` are in line order, as [`folds`] gives them, so each spacer finds
/// its fold by binary search.
#[must_use]
pub fn fold_spacers(
    spacers: impl IntoIterator<Item = LineSpacer>,
    folds: &[Fold],
    side: Side,
) -> (Vec<LineSpacer>, Vec<FoldRow>) {
    // The first fold that ends after `line`, the only one that can hide it.
    let fold_at = |line: usize| folds.partition_point(|fold| fold.lines(side).end <= line);
    let after_fold = |line: usize| {
        folds
            .get(fold_at(line))
            .map(|fold| fold.lines(side))
            .filter(|hidden| hidden.contains(&line))
            .map_or(line, |hidden| hidden.end)
    };
    let mut moved: Vec<LineSpacer> = spacers
        .into_iter()
        .map(|spacer| LineSpacer { line: after_fold(spacer.line), ..spacer })
        .collect();
    let mut before = vec![0; folds.len()];
    for spacer in &moved {
        // The fold whose end is the spacer's line, if any: the one before the first that
        // ends after it.
        let ending = fold_at(spacer.line)
            .checked_sub(1)
            .filter(|&i| folds[i].lines(side).end == spacer.line);
        if let Some(i) = ending {
            before[i] += spacer.rows;
        }
    }
    let rows = folds
        .iter()
        .zip(before)
        .map(|(fold, before)| FoldRow { line: fold.lines(side).end, before, hidden: fold.len() })
        .collect();
    moved.extend(
        folds.iter().map(|fold| LineSpacer { line: fold.lines(side).end, rows: FOLD_ROWS }),
    );
    (moved, rows)
}

/// What a run of spacer rows above a line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillerNote {
    /// Nothing: it holds the rows of a region that is not current.
    Blank,
    /// The current region's filler rows, which take its edge bar.
    Current,
    /// A fold row naming how many lines the fold hides.
    Fold { hidden: usize },
}

/// A run of spacer rows above `line`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillerRun {
    pub line: usize,
    pub rows: usize,
    pub note: FillerNote,
}

/// The spacer runs an editor needs notes for, in the order it stacks them above each line:
/// the lines holding a fold row, the filler rows of `current`, or a line in `marked`, each
/// with every run above it. `fillers` are each region's spacer rows as `fold_spacers` placed
/// them, in region order; a line's fold row sits under its fillers. `marked` holds the lines
/// whose filler rows carry a mark of the host. One sort and one pass over the runs.
#[must_use]
pub fn filler_runs(
    fillers: &[RegionSpacer],
    fold_rows: &[FoldRow],
    current: Option<RegionIx>,
    marked: &[usize],
) -> Vec<FillerRun> {
    let mut runs: Vec<FillerRun> = fillers
        .iter()
        .map(|f| {
            let note =
                if Some(f.region) == current { FillerNote::Current } else { FillerNote::Blank };
            FillerRun { line: f.spacer.line, rows: f.spacer.rows, note }
        })
        .chain(fold_rows.iter().map(|row| FillerRun {
            line: row.line,
            rows: FOLD_ROWS,
            note: FillerNote::Fold { hidden: row.hidden },
        }))
        .collect();
    // Stable: a line's fillers keep their region order, and its fold row goes under them.
    runs.sort_by_key(|run| (run.line, matches!(run.note, FillerNote::Fold { .. })));
    runs.chunk_by(|a, b| a.line == b.line)
        .filter(|line| {
            marked.contains(&line[0].line) || line.iter().any(|run| run.note != FillerNote::Blank)
        })
        .flatten()
        .copied()
        .collect()
}

#[cfg(test)]
#[expect(
    clippy::single_range_in_vec_init,
    reason = "expected values are lists of line ranges, some with one range"
)]
mod tests {
    use merge_core::diff::DiffOptions;
    use merge_core::testing::text;

    use super::*;

    const CONTEXT: usize = 3;

    /// Typed: `jj-core`'s regex dependencies add `PartialEq<Span>` impls for `Range`.
    const NO_LINES: [Range<usize>; 0] = [];
    const NO_FOLDS: [Fold; 0] = [];

    fn doc(left: &str, right: &str) -> DiffDocument {
        DiffDocument::new(&text(left), &text(right), DiffOptions::default())
    }

    /// Lines `0..n` as "l0\n", "l1\n", ….
    fn lines(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("l{i}\n")).collect()
    }

    /// `left` lines with line `changed` replaced on the right.
    fn one_change(len: usize, changed: usize) -> DiffDocument {
        let left = lines(len);
        let mut right = left.clone();
        "changed\n".clone_into(&mut right[changed]);
        doc(&left.concat(), &right.concat())
    }

    fn left_folds(doc: &DiffDocument, context: usize) -> Vec<Range<usize>> {
        folds(doc, context, &Opened::default()).into_iter().map(|fold| fold.left).collect()
    }

    /// Changes at lines 0 and `gap + 1`, with `gap` unchanged lines between them.
    fn gap(gap: usize) -> DiffDocument {
        let left = lines(gap + 2);
        let mut right = left.clone();
        "x\n".clone_into(&mut right[0]);
        "y\n".clone_into(&mut right[gap + 1]);
        doc(&left.concat(), &right.concat())
    }

    #[test]
    fn a_middle_region_folds_from_two_hidden_lines() {
        // 2c and 2c + 1 lines between the changes hide 0 and 1: no fold.
        assert_eq!(left_folds(&gap(2 * CONTEXT), CONTEXT), NO_LINES);
        assert_eq!(left_folds(&gap(2 * CONTEXT + 1), CONTEXT), NO_LINES);
        // 2c + 2 hides the two lines after the top context: lines 1 + 3 = 4 and 5.
        assert_eq!(left_folds(&gap(2 * CONTEXT + 2), CONTEXT), [4..6]);
    }

    #[test]
    fn the_first_and_last_regions_keep_context_only_towards_the_change() {
        // 20 lines, line 10 changed: 0..10 unchanged, 10 changed, 11..20 unchanged.
        let d = one_change(20, 10);
        assert_eq!(left_folds(&d, CONTEXT), [0..7, 14..20]);
    }

    #[test]
    fn edge_regions_fold_from_two_hidden_lines() {
        // Line c + 1 changed: the first region has c + 1 lines and hides 1.
        assert_eq!(left_folds(&one_change(CONTEXT + 2, CONTEXT + 1), CONTEXT), NO_LINES);
        // Line c + 2 changed: the first region hides 0..2.
        assert_eq!(left_folds(&one_change(CONTEXT + 3, CONTEXT + 2), CONTEXT), [0..2]);
    }

    #[test]
    fn a_file_with_no_changes_folds_whole() {
        let same = lines(5).concat();
        assert_eq!(left_folds(&doc(&same, &same), CONTEXT), [0..5]);
        assert_eq!(left_folds(&doc("one\n", "one\n"), CONTEXT), NO_LINES);
    }

    #[test]
    fn no_context_hides_the_whole_region() {
        assert_eq!(left_folds(&gap(2), 0), [1..3]);
        assert_eq!(left_folds(&one_change(20, 10), 0), [0..10, 11..20]);
    }

    #[test]
    fn each_side_hides_its_own_lines_and_as_many() {
        // Left line 2 becomes three lines on the right: right lines after it sit two lower.
        let left = lines(20);
        let mut right = left.clone();
        right.splice(2..3, ["x\n".to_owned(), "y\n".to_owned(), "z\n".to_owned()]);
        let d = doc(&left.concat(), &right.concat());
        let folds = folds(&d, CONTEXT, &Opened::default());
        assert_eq!(folds, [Fold { left: 6..20, right: 8..22 }]);
        assert_eq!(folds[0].len(), 14);
    }

    #[test]
    fn an_opened_region_does_not_fold() {
        let d = one_change(20, 10);
        let mut opened = Opened::default();
        let all = folds(&d, CONTEXT, &opened);
        opened.open(&all[1]);
        assert_eq!(folds(&d, CONTEXT, &opened), [all[0].clone()]);
        opened.clear();
        assert_eq!(folds(&d, CONTEXT, &opened), all);
    }

    #[test]
    fn either_side_holds_an_opened_region() {
        // The left lines are stale, as after an edit the shift missed; the right still match.
        let d = one_change(20, 10);
        let mut opened = Opened::default();
        opened.open(&Fold { left: 100..110, right: 15..17 });
        assert_eq!(folds(&d, CONTEXT, &opened), [Fold { left: 0..7, right: 0..7 }]);
    }

    #[test]
    fn an_opened_region_follows_edits_above_it() {
        // Open the last region, 11..20, then add two lines at left line 0.
        let d = one_change(20, 10);
        let mut opened = Opened::default();
        opened.open(&folds(&d, CONTEXT, &opened)[1]);
        // The fold hid 14..20 on each side; the left moves down two.
        opened.shift(Side::Left, &LineEdit::new("", "new\nnew\n", 0));
        assert_eq!(opened.regions, [Fold { left: 16..22, right: 14..20 }]);

        let mut left = lines(20);
        left.splice(0..0, ["new\n".to_owned(), "new\n".to_owned()]);
        let mut right = lines(20);
        "changed\n".clone_into(&mut right[10]);
        let d = doc(&left.concat(), &right.concat());
        opened.renew(&d);
        // The edit is a change at the top; the unchanged regions are 2..12 and 13..22 on the
        // left. The second holds the opened lines, and renew keeps it whole.
        assert_eq!(opened.regions, [Fold { left: 13..22, right: 11..20 }]);
        let lefts: Vec<_> = folds(&d, CONTEXT, &opened).into_iter().map(|fold| fold.left).collect();
        assert_eq!(lefts, [5..9]);
    }

    /// An edit to the opened lines 10..20 on the left.
    fn shifted(edit: &LineEdit) -> Range<usize> {
        let mut opened = Opened::default();
        opened.open(&Fold { left: 10..20, right: 10..20 });
        opened.shift(Side::Left, edit);
        assert_eq!(opened.regions[0].right, 10..20, "the other side stays");
        opened.regions[0].left.clone()
    }

    #[test]
    fn a_shift_moves_the_lines_from_the_end_of_the_edit() {
        let edit = |lines, delta| LineEdit { lines, delta };
        assert_eq!(shifted(&edit(12..13, -1)), 10..19, "inside: the end moves");
        assert_eq!(shifted(&edit(10..11, 1)), 10..21, "on the first line: the start stays");
        assert_eq!(shifted(&edit(9..10, 1)), 11..21, "the line before: both move");
        assert_eq!(shifted(&edit(10..10, 2)), 12..22, "lines put in before it: both move");
        assert_eq!(shifted(&edit(25..30, 4)), 10..20, "below: nothing moves");
        // An end pulled above the start leaves an empty range, not a reversed one.
        assert_eq!(shifted(&edit(0..15, -20)), 10..10);
    }

    #[test]
    fn a_line_edit_names_the_lines_that_differ() {
        let edit = |old, new, line| LineEdit::new(old, new, line);
        // One character changed on line 11.
        assert_eq!(edit("a\nb\nc\n", "a\nB\nc\n", 10), LineEdit { lines: 11..12, delta: 0 });
        // Line 11 deleted: lines from 12 move up one.
        assert_eq!(edit("a\nb\nc\n", "a\nc\n", 10), LineEdit { lines: 11..12, delta: -1 });
        // A line put in before line 3 changes none; lines from 3 move down one.
        assert_eq!(edit("", "x\n", 3), LineEdit { lines: 3..3, delta: 1 });
        // Typing inside line 5: line 5 changes, nothing moves.
        assert_eq!(edit("ab", "axb", 5), LineEdit { lines: 5..6, delta: 0 });
        // A line split inside line 5: lines from 6 move down one.
        assert_eq!(edit("ab", "a\nb", 5), LineEdit { lines: 5..6, delta: 1 });
        // A line added after the last: nothing old changes.
        assert_eq!(edit("a\n", "a\nb\n", 0), LineEdit { lines: 1..1, delta: 1 });
        // A whole text that differs in one line names that line only.
        assert_eq!(
            edit("l0\nl1\nl2\nl3\n", "l0\nL1\nl2\nl3\n", 0),
            LineEdit { lines: 1..2, delta: 0 }
        );
        // No change at all.
        assert_eq!(edit("a\n", "a\n", 4), LineEdit { lines: 5..5, delta: 0 });
    }

    #[test]
    fn a_spliced_edit_matches_the_edit_of_the_whole_new_text() {
        // `new` is `old[..kept]` then `insert`.
        let spliced = |old, kept, insert, line| LineEdit::spliced(old, kept, insert, line);
        // Line 7's "b" typed over with "B".
        assert_eq!(spliced("ab", 1, "B", 7), LineEdit { lines: 7..8, delta: 0 });
        // The "b" after a line break deleted: line 1 changes, nothing moves.
        assert_eq!(spliced("a\nb", 2, "", 0), LineEdit { lines: 1..2, delta: 0 });
        // A line put in at the start of line 1, keeping line 0.
        assert_eq!(spliced("a\nb\n", 2, "x\nb\n", 0), LineEdit { lines: 1..1, delta: 1 });
        // The kept text and the insert give the old text back.
        assert_eq!(spliced("a\nb\n", 2, "b\n", 3), LineEdit { lines: 5..5, delta: 0 });
    }

    /// The line of `byte` in `text`, and the byte its line starts at.
    fn line_start(text: &str, byte: usize) -> (usize, usize) {
        let before = &text[..byte];
        (before.matches('\n').count(), before.rfind('\n').map_or(0, |at| at + 1))
    }

    fn patch(range: Range<usize>, text: &str) -> TextPatch {
        TextPatch { range, text: text.to_owned() }
    }

    /// `patches` to the left side of `text`, with `fold` hidden and `opened` open.
    fn note(text: &str, fold: &Fold, opened: &mut Opened, patches: &[TextPatch]) {
        opened.note_patches(
            std::slice::from_ref(fold),
            Side::Left,
            patches,
            |byte| line_start(text, byte),
            |bytes| &text[bytes],
        );
    }

    const FIVE: &str = "a\nb\nc\nd\ne\n";

    #[test]
    fn a_patch_inside_a_fold_opens_it() {
        let fold = Fold { left: 1..4, right: 1..4 };
        let mut opened = Opened::default();
        // "c", line 2, to "C".
        note(FIVE, &fold, &mut opened, &[patch(4..5, "C")]);
        assert_eq!(opened.regions, [fold]);
    }

    #[test]
    fn a_patch_that_writes_the_same_text_opens_nothing() {
        // A replace-all with the text it replaces changes no line.
        let fold = Fold { left: 1..4, right: 1..4 };
        let mut opened = Opened::default();
        note(FIVE, &fold, &mut opened, &[patch(0..FIVE.len(), FIVE)]);
        assert_eq!(opened, Opened::default());
    }

    #[test]
    fn a_line_put_in_above_moves_an_opened_region_and_opens_nothing() {
        let fold = Fold { left: 1..4, right: 1..4 };
        let mut opened = Opened { regions: vec![fold.clone()] };
        note(FIVE, &fold, &mut opened, &[patch(0..0, "x\n")]);
        assert_eq!(opened.regions, [Fold { left: 2..5, right: 1..4 }]);
    }

    #[test]
    fn patches_apply_from_the_last_so_earlier_lines_stay_put() {
        // Both patches' offsets are in the text before either. The change on line 2 opens the
        // fold at its old lines; the line put in at the top then moves it down one.
        let fold = Fold { left: 1..4, right: 1..4 };
        let mut opened = Opened::default();
        note(FIVE, &fold, &mut opened, &[patch(0..0, "x\n"), patch(4..5, "C")]);
        assert_eq!(opened.regions, [Fold { left: 2..5, right: 1..4 }]);
    }

    #[test]
    fn renew_drops_regions_that_are_gone() {
        let d = one_change(20, 10);
        let mut opened = Opened::default();
        opened.open(&Fold { left: 40..50, right: 40..50 });
        opened.renew(&d);
        assert_eq!(opened, Opened::default());
    }

    #[test]
    fn a_fold_row_is_found_by_the_line_below_it() {
        let d = one_change(20, 10);
        let all = folds(&d, CONTEXT, &Opened::default());
        assert_eq!(fold_above(&all, Side::Right, 7), Some(&all[0]));
        assert_eq!(fold_above(&all, Side::Left, 20), Some(&all[1]));
        assert_eq!(fold_above(&all, Side::Left, 8), None);
    }

    #[test]
    fn folds_over_lines_include_a_caret_line() {
        let d = one_change(20, 10);
        let all = folds(&d, CONTEXT, &Opened::default());
        let over = |lines| folds_over(&all, Side::Left, lines).cloned().collect::<Vec<_>>();
        assert_eq!(over(6..6), [all[0].clone()], "an empty range is its line");
        assert_eq!(over(7..7), NO_FOLDS);
        assert_eq!(over(5..15), all);
        assert_eq!(over(20..20), NO_FOLDS, "the line after the last fold");
    }

    #[test]
    fn a_fold_row_follows_the_spacers_it_moves() {
        // Left line 1 deleted on the right, with no context: the right's filler row sits
        // above right line 1, which the next fold hides.
        let left = lines(10);
        let mut right = left.clone();
        right.remove(1);
        let d = doc(&left.concat(), &right.concat());
        let folds = folds(&d, 0, &Opened::default());
        assert_eq!(folds, [Fold { left: 2..10, right: 1..9 }]);
        let spacers: Vec<_> = crate::diff::spacers(&d, Side::Right).collect();
        assert_eq!(spacers, [at(1, 1)]);
        let (moved, rows) = fold_spacers(spacers, &folds, Side::Right);
        assert_eq!(moved, [at(9, 1), at(9, 1)]);
        assert_eq!(rows, [FoldRow { line: 9, before: 1, hidden: 8 }]);
        // The left has no filler: its fold row is the first spacer above line 10.
        let (moved, rows) = fold_spacers(crate::diff::spacers(&d, Side::Left), &folds, Side::Left);
        assert_eq!(moved, [at(10, 1)]);
        assert_eq!(rows, [FoldRow { line: 10, before: 0, hidden: 8 }]);
    }

    fn at(line: usize, rows: usize) -> LineSpacer {
        LineSpacer { line, rows }
    }

    fn filler(region: usize, line: usize, rows: usize) -> RegionSpacer {
        RegionSpacer { region: RegionIx::new(region), spacer: at(line, rows) }
    }

    fn run(line: usize, rows: usize, note: FillerNote) -> FillerRun {
        FillerRun { line, rows, note }
    }

    #[test]
    fn the_current_regions_fillers_come_with_the_runs_above_them_on_their_line() {
        let r = RegionIx::new;
        // Regions 1 and 3 both level above line 5; region 7 above line 9.
        let fillers = [filler(1, 5, 2), filler(3, 5, 1), filler(7, 9, 4)];
        assert_eq!(
            filler_runs(&fillers, &[], Some(r(3)), &[]),
            [run(5, 2, FillerNote::Blank), run(5, 1, FillerNote::Current)]
        );
        assert_eq!(filler_runs(&fillers, &[], Some(r(7)), &[]), [run(9, 4, FillerNote::Current)]);
        assert_eq!(filler_runs(&fillers, &[], Some(r(2)), &[]), [], "no fillers, no notes");
        assert_eq!(filler_runs(&fillers, &[], None, &[]), []);
    }

    #[test]
    fn a_marked_line_keeps_its_blank_fillers() {
        // Region 7 levels above line 9, and the host marks line 9: its rows need a note.
        let fillers = [filler(1, 5, 2), filler(7, 9, 4)];
        assert_eq!(filler_runs(&fillers, &[], None, &[9]), [run(9, 4, FillerNote::Blank)]);
        assert_eq!(filler_runs(&fillers, &[], None, &[6]), [], "no fillers above line 6");
    }

    #[test]
    fn a_fold_row_sits_under_the_fillers_on_its_line() {
        let r = RegionIx::new;
        let fillers = [filler(1, 5, 2), filler(4, 12, 1)];
        let folds = [FoldRow { line: 5, before: 2, hidden: 6 }];
        assert_eq!(
            filler_runs(&fillers, &folds, None, &[]),
            [run(5, 2, FillerNote::Blank), run(5, 1, FillerNote::Fold { hidden: 6 })]
        );
        assert_eq!(
            filler_runs(&fillers, &folds, Some(r(4)), &[]),
            [
                run(5, 2, FillerNote::Blank),
                run(5, 1, FillerNote::Fold { hidden: 6 }),
                run(12, 1, FillerNote::Current),
            ]
        );
        assert_eq!(
            filler_runs(&fillers, &folds, Some(r(1)), &[]),
            [run(5, 2, FillerNote::Current), run(5, 1, FillerNote::Fold { hidden: 6 })]
        );
    }

    #[test]
    fn each_spacer_moves_past_the_fold_that_hides_its_line() {
        let folds = [Fold { left: 4..8, right: 4..8 }, Fold { left: 12..16, right: 12..16 }];
        let spacers = [at(5, 1), at(10, 2), at(13, 3), at(16, 1)];
        let (moved, rows) = fold_spacers(spacers, &folds, Side::Left);
        assert_eq!(
            moved,
            [at(8, 1), at(10, 2), at(16, 3), at(16, 1), at(8, FOLD_ROWS), at(16, FOLD_ROWS)]
        );
        assert_eq!(
            rows,
            [FoldRow { line: 8, before: 1, hidden: 4 }, FoldRow { line: 16, before: 4, hidden: 4 }]
        );
    }

    #[test]
    fn runs_on_lines_without_a_note_are_left_out_between_noted_ones() {
        let r = RegionIx::new;
        let fillers = [filler(1, 3, 1), filler(2, 5, 2), filler(3, 8, 1), filler(5, 8, 2)];
        let folds =
            [FoldRow { line: 3, before: 1, hidden: 4 }, FoldRow { line: 11, before: 0, hidden: 2 }];
        assert_eq!(
            filler_runs(&fillers, &folds, Some(r(5)), &[]),
            [
                run(3, 1, FillerNote::Blank),
                run(3, FOLD_ROWS, FillerNote::Fold { hidden: 4 }),
                run(8, 1, FillerNote::Blank),
                run(8, 2, FillerNote::Current),
                run(11, FOLD_ROWS, FillerNote::Fold { hidden: 2 }),
            ]
        );
    }

    #[test]
    fn spacers_outside_folds_stay() {
        let folds = [Fold { left: 4..8, right: 4..8 }];
        let (moved, rows) = fold_spacers([at(2, 3), at(8, 1), at(9, 2)], &folds, Side::Left);
        assert_eq!(moved, [at(2, 3), at(8, 1), at(9, 2), at(8, 1)]);
        assert_eq!(rows, [FoldRow { line: 8, before: 1, hidden: 4 }]);
    }
}
