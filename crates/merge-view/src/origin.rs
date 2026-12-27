//! Line origins in the merge window (spec §5, §7.3): the commit behind each row of the top
//! panes and each line of the result pane, the gutter label at the start of each run, and the
//! hover text.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use merge_core::document::{MergeDocument, Resolution};
use merge_core::index::{ByteOffset, Line};
use merge_core::merge3::{Inputs, Kind, Region, Source};
use smallvec::SmallVec;
use vcs::{Annotation, Divergence, IdKind, LineOrigin};

use crate::local_time::LocalOffset;

/// Inputs a result line can show at once: every input of a three-way merge.
const SHOWN: usize = 3;

/// The input lines a result line shows, in order of preference.
pub type Shown = SmallVec<[(Source, usize); SHOWN]>;

/// An origin by place: its input, and its index in that input's annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginKey {
    pub source: Source,
    pub index: usize,
}

/// A source the merge does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the merge has no {0:?}")]
pub struct NoInput(pub Source);

/// The annotation of each input, as far as it is known. Lines no run covers have no origin.
/// Each annotation is shared, so a copy for another thread or a hover card costs one
/// reference count per input.
#[derive(Debug, Clone, Default)]
pub struct Origins {
    sides: Vec<Option<Arc<Annotation>>>,
    bases: Vec<Option<Arc<Annotation>>>,
}

impl Origins {
    /// No origins yet for a merge of `sides` sides and `bases` bases.
    #[must_use]
    pub fn new(sides: usize, bases: usize) -> Self {
        Self { sides: vec![None; sides], bases: vec![None; bases] }
    }

    /// Whether any input has its annotation, so there is blame to show.
    #[must_use]
    pub fn loaded(&self) -> bool {
        self.sides.iter().chain(&self.bases).any(Option::is_some)
    }

    fn slot(&mut self, source: Source) -> Option<&mut Option<Arc<Annotation>>> {
        match source {
            Source::Side(i) => self.sides.get_mut(i),
            Source::Base(i) => self.bases.get_mut(i),
        }
    }

    /// Give `source` its annotation, replacing any it had.
    ///
    /// # Errors
    ///
    /// [`NoInput`] when the merge has no such input.
    pub fn set(&mut self, source: Source, annotation: Annotation) -> Result<(), NoInput> {
        let slot = self.slot(source).ok_or(NoInput(source))?;
        *slot = Some(Arc::new(annotation));
        Ok(())
    }

    /// The origin of `line` of `source`.
    #[must_use]
    pub fn line(&self, source: Source, line: usize) -> Option<&LineOrigin> {
        self.annotation(source)?.origin(line)
    }

    /// The origin of a top pane's cell; a filler row has none.
    #[must_use]
    pub fn cell(&self, source: Source, cell: Option<usize>) -> Option<&LineOrigin> {
        self.line(source, cell?)
    }

    /// The gutter label of a top pane's cell: the [`gutter_id`] of `kind` on the first line of each
    /// run of lines from one commit.
    #[must_use]
    pub fn cell_label(
        &self,
        source: Source,
        cell: Option<usize>,
        kind: IdKind,
    ) -> Option<Cow<'_, str>> {
        let line = cell?;
        let above = line.checked_sub(1).and_then(|l| self.line(source, l));
        label(self.line(source, line), above, kind)
    }

    /// The origin of result line `line`: that of the first input line it shows that has one.
    #[must_use]
    pub fn result_line(&self, doc: &MergeDocument, line: Line) -> Option<&LineOrigin> {
        shown_from(doc, line).into_iter().find_map(|(source, line)| self.line(source, line))
    }

    /// The origin `key` names; none when its input has no such origin.
    #[must_use]
    pub fn origin(&self, key: OriginKey) -> Option<&LineOrigin> {
        self.annotation(key.source)?.origins.get(key.index)
    }

    /// `source`'s annotation, shared.
    #[must_use]
    pub fn annotation(&self, source: Source) -> Option<&Arc<Annotation>> {
        match source {
            Source::Side(i) => self.sides.get(i),
            Source::Base(i) => self.bases.get(i),
        }?
        .as_ref()
    }

    /// The runs of `source`'s lines from one commit, each with its origin's key, in order:
    /// its annotation's runs, which never touch a run of the same commit.
    pub fn runs(&self, source: Source) -> impl Iterator<Item = (Range<usize>, OriginKey)> {
        self.annotation(source).into_iter().flat_map(move |annotation| {
            annotation
                .runs
                .iter()
                .map(move |run| (run.lines.clone(), OriginKey { source, index: run.origin }))
        })
    }

    /// The key of the origin of `line` of `source`.
    fn line_key(&self, source: Source, line: usize) -> Option<OriginKey> {
        let runs = &self.annotation(source)?.runs;
        let run = runs.get(runs.partition_point(|run| run.lines.end <= line))?;
        run.lines.contains(&line).then_some(OriginKey { source, index: run.origin })
    }

    /// The runs of result lines that come from one commit, each with the key of its first
    /// line's origin, in order: [`commit_runs`] over [`Origins::result_line`], as owned keys
    /// another thread can hand back. It visits every line: 240 ms at 1M lines.
    #[must_use]
    pub fn result_runs(&self, doc: &MergeDocument) -> Vec<(Range<usize>, OriginKey)> {
        let mut runs: Vec<(Range<usize>, OriginKey, &LineOrigin)> = Vec::new();
        for line in 0..doc.line_count() {
            let found = shown_from(doc, Line::new(line))
                .into_iter()
                .find_map(|(source, line)| self.line_key(source, line));
            let Some((key, origin)) = found.and_then(|key| Some((key, self.origin(key)?))) else {
                continue;
            };
            match runs.last_mut() {
                Some((lines, _, last))
                    if lines.end == line && last.change.commit == origin.change.commit =>
                {
                    lines.end = line + 1;
                }
                _ => runs.push((line..line + 1, key, origin)),
            }
        }
        runs.into_iter().map(|(lines, key, _)| (lines, key)).collect()
    }

    /// The gutter label of result line `line`: the [`gutter_id`] of `kind` on the first line of
    /// each run of lines from one commit.
    #[must_use]
    pub fn result_label(
        &self,
        doc: &MergeDocument,
        line: usize,
        kind: IdKind,
    ) -> Option<Cow<'_, str>> {
        let above = line.checked_sub(1).and_then(|l| self.result_line(doc, Line::new(l)));
        label(self.result_line(doc, Line::new(line)), above, kind)
    }
}

/// `origin`'s [`gutter_id`] of `kind`, unless the line above comes from the same commit.
fn label<'a>(
    origin: Option<&'a LineOrigin>,
    above: Option<&LineOrigin>,
    kind: IdKind,
) -> Option<Cow<'a, str>> {
    let origin = origin?;
    let continues = above.is_some_and(|above| above.change.commit == origin.change.commit);
    (!continues).then(|| gutter_id(origin, kind))
}

/// The runs of `lines` that come from one commit, each with the origin of its first line, in
/// order. Lines without an origin belong to no run.
pub fn commit_runs<'a>(
    lines: impl IntoIterator<Item = Option<&'a LineOrigin>>,
) -> Vec<(Range<usize>, &'a LineOrigin)> {
    let mut runs: Vec<(Range<usize>, &LineOrigin)> = Vec::new();
    for (line, origin) in lines.into_iter().enumerate() {
        let Some(origin) = origin else {
            continue;
        };
        match runs.last_mut() {
            Some((lines, last))
                if lines.end == line && last.change.commit == origin.change.commit =>
            {
                lines.end = line + 1;
            }
            _ => runs.push((line..line + 1, origin)),
        }
    }
    runs
}

/// The input lines result line `line` shows, each with its line number in that input. An
/// automatic unchanged line shows base and every side, in that order, unless a side's bytes
/// differ under a whitespace mode, which then shows that side alone (spec §4.2). A line of a
/// pick or an unresolved conflict shows its block's source, and a line of picked lines its
/// run's input line. Edited and word-merged text, and a
/// line past the end, show none: no one input line holds them.
#[must_use]
pub fn shown_from(doc: &MergeDocument, line: Line) -> Shown {
    if line.get() >= doc.line_count() {
        return Shown::new();
    }
    let byte = doc.byte_of_line(line);
    let index = doc.region_at_byte(byte);
    let region = doc.region(index);
    match doc.resolution(index) {
        Resolution::Edited => Shown::new(),
        Resolution::Auto => {
            let start = doc.line_of_byte(doc.region_start(index));
            automatic(doc.inputs(), region, line.since(start))
        }
        Resolution::Pick(_) | Resolution::Unresolved => doc
            .blocks(index)
            .into_iter()
            .find(|(_, bytes)| bytes.contains(&byte.get()))
            .map(|(source, bytes)| {
                let offset = line.since(doc.line_of_byte(ByteOffset::new(bytes.start)));
                (source, lines(region, source).start + offset)
            })
            .into_iter()
            .collect(),
        Resolution::Lines(selection) => doc
            .blocks(index)
            .into_iter()
            .zip(selection)
            .find(|((_, bytes), _)| bytes.contains(&byte.get()))
            .map(|((source, bytes), picked)| {
                let offset = line.since(doc.line_of_byte(ByteOffset::new(bytes.start)));
                (source, lines(region, source).start + picked.lines.start + offset)
            })
            .into_iter()
            .collect(),
    }
}

/// The input lines line `n` of an automatic region shows, as `auto_text` renders it.
fn automatic(inputs: &Inputs, region: &Region, n: usize) -> Shown {
    let side = |i: usize| (Source::Side(i), region.sides[i].start + n);
    let sides = 0..inputs.sides().len();
    match region.kind {
        Kind::Unchanged => {
            let base_line = region.bases[0].start + n;
            let base = inputs.bases()[0].line(base_line);
            match sides.clone().find(|&i| inputs.sides()[i].line(side(i).1) != base) {
                Some(changed) => std::iter::once(side(changed)).collect(),
                None => {
                    std::iter::once((Source::Base(0), base_line)).chain(sides.map(side)).collect()
                }
            }
        }
        Kind::OneSide(i) => std::iter::once(side(i)).collect(),
        Kind::AllSame => sides.map(side).collect(),
        Kind::WordMerged | Kind::Conflict => Shown::new(),
    }
}

fn lines(region: &Region, source: Source) -> Range<usize> {
    match source {
        Source::Side(i) => region.sides[i].clone(),
        Source::Base(i) => region.bases[i].clone(),
    }
}

/// jj's mark for the working-copy commit, as `jj log` draws it.
pub const WORKING_COPY_MARK: &str = "@";

/// What a gutter names `origin` by (spec §5): [`WORKING_COPY_MARK`] for jj's working-copy
/// commit, the [`short_id`] of `kind` for each other commit. The change ID of a divergent copy
/// loses characters at its end to make room for the number, but none of its unique prefix.
#[must_use]
pub fn gutter_id(origin: &LineOrigin, kind: IdKind) -> Cow<'_, str> {
    if origin.working_copy {
        return WORKING_COPY_MARK.into();
    }
    match copy_number(origin, kind) {
        Some(number) => {
            let id = origin.change.id(kind);
            let unique = origin.change.unique(kind).unwrap_or_default();
            let kept = id.len().saturating_sub(number.len()).max(unique);
            format!("{}{number}", id.get(..kept).unwrap_or(id)).into()
        }
        None => short_id(origin, kind),
    }
}

/// `/0`, the number that jj gives `origin`'s commit in a divergent change. None when `kind`
/// shows a commit ID.
fn copy_number(origin: &LineOrigin, kind: IdKind) -> Option<String> {
    match (shown_kind(origin, kind), origin.divergence) {
        (IdKind::Change, Some(Divergence::Copy(number))) => Some(format!("/{number}")),
        _ => None,
    }
}

/// The short ID of `origin` (spec §6.4): of [`shown_kind`], with the number of a divergent copy
/// after a change ID.
#[must_use]
pub fn short_id(origin: &LineOrigin, kind: IdKind) -> Cow<'_, str> {
    let id = origin.change.id(shown_kind(origin, kind));
    match copy_number(origin, kind) {
        Some(number) => format!("{id}{number}").into(),
        None => id.into(),
    }
}

/// The kind of ID that names `origin` when the settings ask for `kind`: a commit's under git,
/// and for a hidden commit, which its change ID does not name.
#[must_use]
pub fn shown_kind(origin: &LineOrigin, kind: IdKind) -> IdKind {
    if origin.change.change_id.is_none() || origin.hidden { IdKind::Commit } else { kind }
}

/// A pane heading's title and revision chip, for a pane whose input shows the commit `origin`
/// (spec §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionHeading<'t, 'o> {
    /// The title without the leading IDs of the commit, which the chip shows.
    pub title: &'t str,
    /// Whether the title starts with the change ID, so the chip goes in its place, before the
    /// title.
    pub leads: bool,
    /// The chip's short ID, of the kind the settings pick.
    pub id: Cow<'o, str>,
}

/// The heading of a pane titled `title` whose input shows the commit `origin`. The chip
/// holds the short ID of `kind`. A title that starts with one of the commit's IDs as a word,
/// as the title of a jj or git term without a label does, loses it and the space after it. The
/// label that jj gives a term, `CHANGE COMMIT "summary"`, loses both IDs. A
/// title that is only [`WORKING_COPY_MARK`] is empty for that commit, whose chip has the mark.
#[must_use]
pub fn revision_heading<'t, 'o>(
    origin: &'o LineOrigin,
    title: &'t str,
    kind: IdKind,
) -> RevisionHeading<'t, 'o> {
    let change = &origin.change;
    let after_id = |title: &'t str, id: &str| {
        let rest = title.strip_prefix(id)?;
        if rest.is_empty() { Some(rest) } else { rest.strip_prefix(' ') }
    };
    let after_change = change.change_id.as_deref().and_then(|id| {
        let numbered = copy_number(origin, IdKind::Change)
            .and_then(|number| after_id(title, &format!("{id}{number}")));
        numbered.or_else(|| after_id(title, id))
    });
    let leads = after_change.is_some();
    let title = after_change.unwrap_or(title);
    let title = after_id(title, &change.commit)
        .or_else(|| (origin.working_copy && title == WORKING_COPY_MARK).then_some(""))
        .unwrap_or(title);
    RevisionHeading { title, leads, id: short_id(origin, kind) }
}

/// The hover card's text for `origin`: its IDs, the author and the author's time at `offset`,
/// then the whole description. The change ID has the number of a divergent copy. `state`, such
/// as `(divergent)`, is after the IDs.
#[must_use]
pub fn hover_text(origin: &LineOrigin, offset: LocalOffset, state: Option<&str>) -> String {
    let change = &origin.change;
    let number = copy_number(origin, IdKind::Change).unwrap_or_default();
    let change_id = change.change_id.as_ref().map(|id| format!("{id}{number}"));
    let ids: Vec<&str> =
        change_id.as_deref().into_iter().chain([change.commit.as_str()]).chain(state).collect();
    let text = format!("{}\n{}, {}", ids.join(" "), origin.author, offset.show(origin.time));
    match origin.description.trim_end() {
        "" => text,
        description => format!("{text}\n{description}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::rows::RowIx;
    use merge_core::diff::{DiffOptions, Whitespace};
    use merge_core::document::{Command, EditBatch, MergeOptions, TextPatch};
    use merge_core::index::RegionIx;
    use merge_core::merge3::HunkLevel;
    use merge_core::testing::{doc, doc_with};

    use vcs::{ChangeInfo, Divergence, OriginRun, Timestamp};

    use super::*;
    use crate::rows::{PaneSet, RowMap};

    const L: Source = Source::Side(0);
    const R: Source = Source::Side(1);
    const B: Source = Source::Base(0);

    /// The text of a label that is an ID as the backend gives it, which allocates nothing.
    fn unchanged(label: Option<Cow<'_, str>>) -> Option<&str> {
        label.map(|label| match label {
            Cow::Borrowed(id) => id,
            Cow::Owned(id) => panic!("{id} is a copy"),
        })
    }

    fn git(commit: &str) -> LineOrigin {
        LineOrigin {
            change: ChangeInfo {
                commit: commit.to_owned(),
                change_id: None,
                full: vcs::FullIds::default(),
                summary: Some(format!("summary of {commit}")),
                unique: vcs::UniquePrefixes::default(),
            },
            description: format!("summary of {commit}"),
            author: "Ada".to_owned(),
            time: Timestamp { seconds: 0, offset_seconds: 0 },
            working_copy: false,
            divergence: None,
            hidden: false,
        }
    }

    /// Runs of lines, each naming a commit; each commit is one origin.
    fn annotation(runs: &[(Range<usize>, &str)]) -> Annotation {
        let mut commits: Vec<&str> = Vec::new();
        let runs = runs
            .iter()
            .map(|(lines, commit)| {
                let origin = commits.iter().position(|c| c == commit).unwrap_or_else(|| {
                    commits.push(commit);
                    commits.len() - 1
                });
                OriginRun { lines: lines.clone(), origin }
            })
            .collect();
        Annotation { origins: commits.into_iter().map(git).collect(), runs }
    }

    fn origins(annotated: &[(Source, Annotation)]) -> Origins {
        let mut origins = Origins::new(2, 1);
        for (source, annotation) in annotated {
            origins.set(*source, annotation.clone()).expect("the input exists");
        }
        origins
    }

    fn commit(origin: Option<&LineOrigin>) -> Option<&str> {
        origin.map(|o| o.change.commit.as_str())
    }

    fn shown(doc: &MergeDocument) -> Vec<Vec<(Source, usize)>> {
        (0..=doc.line_count()).map(|line| shown_from(doc, Line::new(line)).to_vec()).collect()
    }

    #[test]
    fn an_input_line_takes_its_runs_origin() {
        let origins = origins(&[(L, annotation(&[(0..2, "c1"), (2..3, "c2")]))]);
        let lines: Vec<_> = (0..4).map(|n| commit(origins.line(L, n))).collect();
        assert_eq!(lines, [Some("c1"), Some("c1"), Some("c2"), None]);
        assert_eq!(commit(origins.line(R, 0)), None, "right has no annotation");
        assert_eq!(commit(origins.line(B, 0)), None, "base has no annotation");
    }

    #[test]
    fn the_result_runs_name_each_runs_first_origin_by_input_and_index() {
        // Result: a, L, R, c. `a` and `c` show base; L and R their own sides.
        let d = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n");
        let origins = origins(&[
            (B, annotation(&[(0..3, "c0")])),
            (L, annotation(&[(0..1, "c1"), (1..2, "cL"), (2..3, "c1")])),
            (R, annotation(&[(0..1, "c1"), (1..2, "cR"), (2..3, "c1")])),
        ]);
        let base = OriginKey { source: B, index: 0 };
        let runs = origins.result_runs(&d);
        assert_eq!(
            runs,
            [
                (0..1, base),
                (1..2, OriginKey { source: L, index: 1 }),
                (2..3, OriginKey { source: R, index: 1 }),
                (3..4, base),
            ]
        );
        let commits: Vec<_> = runs.iter().map(|(_, key)| commit(origins.origin(*key))).collect();
        assert_eq!(commits, [Some("c0"), Some("cL"), Some("cR"), Some("c0")]);
    }

    #[test]
    fn a_result_run_spans_inputs_while_the_commit_stays() {
        // Without base's origins, `a` and `c` show left's. Right's line 1 and left's line 2
        // come from one commit, so result lines 2 and 3 make one run, named by right.
        let d = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n");
        let origins = origins(&[
            (L, annotation(&[(0..1, "c1"), (1..2, "cL"), (2..3, "c1")])),
            (R, annotation(&[(0..3, "c1")])),
        ]);
        assert_eq!(
            origins.result_runs(&d),
            [
                (0..1, OriginKey { source: L, index: 0 }),
                (1..2, OriginKey { source: L, index: 1 }),
                (2..4, OriginKey { source: R, index: 0 }),
            ]
        );
    }

    #[test]
    fn edited_lines_and_lines_without_origins_belong_to_no_result_run() {
        let mut d = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n");
        // Line 1, `L`, typed over: the region is edited and shows no input.
        let typed = TextPatch { range: 2..3, text: "X".to_owned() };
        d.apply(Command::Edit(EditBatch(vec![typed]))).expect("applies");
        let origins = origins(&[(B, annotation(&[(0..1, "c0")]))]);
        assert_eq!(origins.result_runs(&d), [(0..1, OriginKey { source: B, index: 0 })]);
        assert_eq!(Origins::new(2, 1).result_runs(&d), []);
        assert_eq!(origins.origin(OriginKey { source: R, index: 0 }), None);
        assert_eq!(origins.origin(OriginKey { source: B, index: 1 }), None);
    }

    #[test]
    fn an_inputs_runs_name_their_origins_by_key() {
        let origins = origins(&[(L, annotation(&[(0..2, "c1"), (2..3, "c2"), (4..5, "c1")]))]);
        let key = |index| OriginKey { source: L, index };
        assert_eq!(
            origins.runs(L).collect::<Vec<_>>(),
            [(0..2, key(0)), (2..3, key(1)), (4..5, key(0))]
        );
        assert_eq!(origins.runs(R).count(), 0, "right has no annotation");
        assert_eq!(origins.runs(Source::Side(2)).count(), 0, "no such input");
    }

    #[test]
    fn a_copy_of_the_origins_shares_each_annotation_and_keeps_its_own_slots() {
        let mut origins = origins(&[(L, annotation(&[(0..1, "c1")]))]);
        let copy = origins.clone();
        let (original, copied) = (origins.annotation(L), copy.annotation(L));
        assert!(Arc::ptr_eq(original.expect("left"), copied.expect("left")), "shared, not copied");
        origins.set(L, annotation(&[(0..1, "c2")])).expect("the input exists");
        assert_eq!(commit(copy.line(L, 0)), Some("c1"));
        assert_eq!(commit(origins.line(L, 0)), Some("c2"));
    }

    #[test]
    fn a_source_the_merge_lacks_is_refused() {
        let mut origins = Origins::new(2, 1);
        assert_eq!(
            origins.set(Source::Side(2), Annotation::default()),
            Err(NoInput(Source::Side(2)))
        );
        assert_eq!(
            origins.set(Source::Base(1), Annotation::default()),
            Err(NoInput(Source::Base(1)))
        );
        assert_eq!(origins.set(R, Annotation::default()), Ok(()));
    }

    #[test]
    fn origins_are_loaded_once_any_input_has_an_annotation() {
        let mut origins = Origins::new(2, 1);
        assert!(!origins.loaded(), "none before any annotation");
        assert_eq!(
            origins.set(Source::Side(2), Annotation::default()),
            Err(NoInput(Source::Side(2)))
        );
        assert!(!origins.loaded(), "a refused annotation loads nothing");
        assert_eq!(origins.set(B, Annotation::default()), Ok(()));
        assert!(origins.loaded(), "the base alone is enough");
    }

    #[test]
    fn a_later_annotation_replaces_an_earlier_one() {
        let mut origins = origins(&[(L, annotation(&[(0..1, "old")]))]);
        origins.set(L, annotation(&[(0..1, "new")])).expect("the input exists");
        assert_eq!(commit(origins.line(L, 0)), Some("new"));
    }

    #[test]
    fn side_pane_rows_take_their_lines_origins_and_filler_rows_none() {
        // Rows: a | X, Y (left only, right fills) | b.
        let doc = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        let map = RowMap::new(&doc, PaneSet::LeftRight).expect("panes fit");
        let origins = origins(&[
            (L, annotation(&[(0..1, "c1"), (1..3, "c2"), (3..4, "c1")])),
            (R, annotation(&[(0..2, "r1")])),
        ]);
        let pane = |pane: usize, source: Source| -> Vec<(Option<&str>, Option<&str>)> {
            (0..map.row_count())
                .map(|row| {
                    let cell = map.row(&doc, RowIx::new(row)).cells[pane];
                    (
                        commit(origins.cell(source, cell)),
                        unchanged(origins.cell_label(source, cell, IdKind::Change)),
                    )
                })
                .collect()
        };
        assert_eq!(
            pane(0, L),
            [
                (Some("c1"), Some("c1")),
                (Some("c2"), Some("c2")),
                (Some("c2"), None),
                (Some("c1"), Some("c1")),
            ]
        );
        assert_eq!(
            pane(1, R),
            [(Some("r1"), Some("r1")), (None, None), (None, None), (Some("r1"), None),]
        );
    }

    #[test]
    fn a_line_no_run_covers_has_no_origin_and_the_next_covered_line_is_labelled() {
        // A working copy's annotation from its parent: line 1 changed, so no run covers it.
        let origins = origins(&[(L, annotation(&[(0..1, "c1"), (2..3, "c1")]))]);
        let labels: Vec<_> =
            (0..3).map(|n| unchanged(origins.cell_label(L, Some(n), IdKind::Change))).collect();
        assert_eq!(labels, [Some("c1"), None, Some("c1")]);
    }

    #[test]
    fn automatic_lines_show_base_then_each_side_or_the_side_that_changed() {
        let doc = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        assert_eq!(
            shown(&doc),
            [
                vec![(B, 0), (L, 0), (R, 0)],
                vec![(L, 1)],
                vec![(L, 2)],
                vec![(B, 1), (L, 3), (R, 1)],
                vec![],
            ]
        );
    }

    #[test]
    fn the_same_change_on_both_sides_shows_both() {
        let doc = doc("a\n", "b\n", "b\n");
        assert_eq!(doc.regions()[0].kind, Kind::AllSame);
        assert_eq!(shown(&doc), [vec![(L, 0), (R, 0)], vec![]]);
    }

    #[test]
    fn an_unchanged_line_that_differs_in_whitespace_shows_the_side_it_comes_from() {
        let options = MergeOptions {
            diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        let doc = doc_with("x\ny\n", "x\ny\n", "x \ny\n", options);
        assert_eq!(doc.text(), "x \ny\n");
        assert_eq!(shown(&doc), [vec![(R, 0)], vec![(B, 1), (L, 1), (R, 1)], vec![]]);
    }

    #[test]
    fn an_unresolved_conflict_shows_each_side_in_turn() {
        let doc = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR1\nR2\nc\n");
        assert_eq!(doc.resolutions()[1], Resolution::Unresolved);
        assert_eq!(doc.text(), "a\nL\nR1\nR2\nc\n");
        assert_eq!(
            shown(&doc)[1..5],
            [vec![(L, 1)], vec![(R, 1)], vec![(R, 2)], vec![(B, 2), (L, 2), (R, 3)]]
        );
    }

    #[test]
    fn a_pick_shows_its_sources_in_its_order() {
        let mut doc = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR1\nR2\nc\n");
        doc.apply(Command::Pick { region: RegionIx::new(1), sources: vec![R, B, L] })
            .expect("the pick applies");
        assert_eq!(doc.text(), "a\nR1\nR2\nb\nL\nc\n");
        assert_eq!(shown(&doc)[1..5], [vec![(R, 1)], vec![(R, 2)], vec![(B, 1)], vec![(L, 1)]]);
    }

    #[test]
    fn picked_lines_show_the_input_lines_they_come_from() {
        let mut doc = doc("a\nb\nc\n", "a\nL1\nL2\nL3\nc\n", "a\nR1\nR2\nc\n");
        let mut lines = |source, lines| {
            doc.apply(Command::ToggleLines { region: RegionIx::new(1), source, lines })
                .expect("the lines exist");
        };
        lines(R, 1..2);
        lines(L, 1..2);
        lines(B, 0..1);
        assert_eq!(doc.text(), "a\nR2\nL2\nb\nc\n");
        assert_eq!(shown(&doc)[1..4], [vec![(R, 2)], vec![(L, 2)], vec![(B, 1)]]);
    }

    #[test]
    fn a_source_without_a_final_newline_keeps_its_lines() {
        let mut doc = doc("a\nb", "a\nL", "a\nR");
        doc.apply(Command::Pick { region: RegionIx::new(1), sources: vec![L, R] })
            .expect("the pick applies");
        assert_eq!(doc.text(), "a\nL\nR");
        assert_eq!(shown(&doc), [vec![(B, 0), (L, 0), (R, 0)], vec![(L, 1)], vec![(R, 1)], vec![]]);
    }

    #[test]
    fn edited_and_word_merged_text_shows_no_input() {
        let mut conflict = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR1\nR2\nc\n");
        conflict
            .apply(Command::Edit(EditBatch(vec![TextPatch { range: 2..3, text: "M".to_owned() }])))
            .expect("the edit applies");
        assert_eq!(conflict.text(), "a\nM\nR1\nR2\nc\n");
        assert_eq!(conflict.resolutions()[1], Resolution::Edited);
        assert_eq!(shown(&conflict)[1..4], [vec![], vec![], vec![]]);

        // An edit inside text one side gave: the left side no longer holds it.
        let mut one_side = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        one_side
            .apply(Command::Edit(EditBatch(vec![TextPatch { range: 2..3, text: "Z".to_owned() }])))
            .expect("the edit applies");
        assert_eq!(one_side.text(), "a\nZ\nY\nb\n");
        assert_eq!(one_side.resolutions()[1], Resolution::Edited);
        assert_eq!(shown(&one_side)[1..3], [vec![], vec![]]);

        let options = MergeOptions { hunk_level: HunkLevel::Word, ..MergeOptions::default() };
        let doc = doc_with("a b c\n", "A b c\n", "a b C\n", options);
        assert_eq!(doc.regions()[0].kind, Kind::WordMerged);
        assert_eq!(shown(&doc), [vec![], vec![]]);
    }

    #[test]
    fn a_result_line_takes_the_first_shown_input_with_an_origin() {
        let doc = doc("a\nb\n", "a\nX\nY\nb\n", "a\nb\n");
        let origins = origins(&[
            (L, annotation(&[(0..1, "l1"), (1..3, "l2"), (3..4, "l1")])),
            (R, annotation(&[(0..2, "r1")])),
        ]);
        let lines: Vec<_> =
            (0..5).map(|n| commit(origins.result_line(&doc, Line::new(n)))).collect();
        assert_eq!(lines, [Some("l1"), Some("l2"), Some("l2"), Some("l1"), None]);

        let with_base = {
            let mut o = origins.clone();
            o.set(B, annotation(&[(0..2, "b1")])).expect("base exists");
            o
        };
        let lines: Vec<_> =
            (0..4).map(|n| commit(with_base.result_line(&doc, Line::new(n)))).collect();
        assert_eq!(lines, [Some("b1"), Some("l2"), Some("l2"), Some("b1")]);
    }

    #[test]
    fn the_result_gutter_labels_each_runs_first_line() {
        let mut doc = doc("a\nb\nc\n", "a\nL\nc\n", "a\nR1\nR2\nc\n");
        doc.apply(Command::Pick { region: RegionIx::new(1), sources: vec![R, L] })
            .expect("the pick applies");
        // Result: a (l1) | R1, R2 (r2) | L (l2) | c (l1).
        let origins = origins(&[
            (L, annotation(&[(0..1, "l1"), (1..2, "l2"), (2..3, "l1")])),
            (R, annotation(&[(0..1, "r1"), (1..3, "r2"), (3..4, "r1")])),
        ]);
        let labels: Vec<_> =
            (0..6).map(|n| unchanged(origins.result_label(&doc, n, IdKind::Change))).collect();
        assert_eq!(labels, [Some("l1"), Some("r2"), None, Some("l2"), Some("l1"), None]);
    }

    #[test]
    fn the_gutter_shows_jjs_change_id_and_gits_commit() {
        let mut jj = git("1a2b3c4d");
        jj.change.change_id = Some("kxqvmnop".to_owned());
        assert_eq!(short_id(&jj, IdKind::Change), "kxqvmnop");
        assert_eq!(short_id(&git("1a2b3c4"), IdKind::Change), "1a2b3c4");
    }

    #[test]
    fn the_commit_kind_shows_jjs_commit() {
        let mut jj = git("1a2b3c4d");
        jj.change.change_id = Some("kxqvmnop".to_owned());
        assert_eq!(short_id(&jj, IdKind::Commit), "1a2b3c4d");
        assert_eq!(short_id(&git("1a2b3c4"), IdKind::Commit), "1a2b3c4");
    }

    /// `annotation` with a jj change ID, `change of COMMIT`, on each origin.
    fn jj_annotation(runs: &[(Range<usize>, &str)]) -> Annotation {
        let mut jj = annotation(runs);
        for origin in &mut jj.origins {
            origin.change.change_id = Some(format!("change of {}", origin.change.commit));
        }
        jj
    }

    #[test]
    fn every_gutter_label_takes_the_kind() {
        let doc = doc("a\nb\n", "a\nb\n", "a\nb\n");
        let origins = origins(&[(B, jj_annotation(&[(0..1, "c1"), (1..2, "c2")]))]);
        let cells = |kind| {
            (0..2).map(|n| unchanged(origins.cell_label(B, Some(n), kind))).collect::<Vec<_>>()
        };
        let results = |kind| {
            (0..2).map(|n| unchanged(origins.result_label(&doc, n, kind))).collect::<Vec<_>>()
        };
        assert_eq!(cells(IdKind::Change), [Some("change of c1"), Some("change of c2")]);
        assert_eq!(cells(IdKind::Commit), [Some("c1"), Some("c2")]);
        assert_eq!(results(IdKind::Change), [Some("change of c1"), Some("change of c2")]);
        assert_eq!(results(IdKind::Commit), [Some("c1"), Some("c2")]);
    }

    fn jj(commit: &str, change_id: &str) -> LineOrigin {
        let mut origin = git(commit);
        origin.change.change_id = Some(change_id.to_owned());
        origin
    }

    /// Commit `1a2b3c4d` of change `kxqvmnop`, which other commits have too.
    fn divergent(divergence: Divergence) -> LineOrigin {
        let hidden = divergence == Divergence::Hidden;
        LineOrigin { divergence: Some(divergence), hidden, ..jj("1a2b3c4d", "kxqvmnop") }
    }

    #[test]
    fn the_gutter_ends_the_id_of_a_divergent_copy_with_its_number_in_the_same_width() {
        let shown =
            |offset| gutter_id(&divergent(Divergence::Copy(offset)), IdKind::Change).into_owned();
        assert_eq!(shown(0), "kxqvmn/0");
        assert_eq!(shown(1), "kxqvmn/1");
        assert_eq!(shown(12), "kxqvm/12");
    }

    #[test]
    fn the_gutter_never_cuts_the_unique_prefix_of_a_divergent_change() {
        let mut origin = divergent(Divergence::Copy(1));
        origin.change.unique.change = Some(6);
        assert_eq!(gutter_id(&origin, IdKind::Change), "kxqvmn/1");
        origin.change.unique.change = Some(7);
        assert_eq!(gutter_id(&origin, IdKind::Change), "kxqvmno/1");
        origin.change.unique.change = Some(8);
        assert_eq!(gutter_id(&origin, IdKind::Change), "kxqvmnop/1");
    }

    #[test]
    fn a_commit_id_and_the_mark_of_the_working_copy_take_no_number() {
        let mut origin = divergent(Divergence::Copy(0));
        assert_eq!(gutter_id(&origin, IdKind::Commit), "1a2b3c4d");
        origin.working_copy = true;
        assert_eq!(gutter_id(&origin, IdKind::Change), "@");
    }

    #[test]
    fn a_hidden_commit_of_a_divergent_change_shows_its_commit_id() {
        let origin = divergent(Divergence::Hidden);
        assert_eq!(gutter_id(&origin, IdKind::Change), "1a2b3c4d");
        assert_eq!(shown_kind(&origin, IdKind::Change), IdKind::Commit);
        assert_eq!(heading(&origin, "a.txt", IdKind::Change), ("a.txt", "1a2b3c4d".to_owned()));
    }

    #[test]
    fn a_hidden_commit_of_a_change_with_one_visible_commit_shows_its_commit_id() {
        let origin = LineOrigin { hidden: true, ..jj("1a2b3c4d", "kxqvmnop") };
        assert_eq!(gutter_id(&origin, IdKind::Change), "1a2b3c4d");
        assert_eq!(shown_kind(&origin, IdKind::Change), IdKind::Commit);
        assert_eq!(heading(&origin, "a.txt", IdKind::Change), ("a.txt", "1a2b3c4d".to_owned()));
    }

    #[test]
    fn a_heading_shows_the_number_of_a_divergent_copy_after_the_whole_short_id() {
        let origin = divergent(Divergence::Copy(1));
        let id = || "kxqvmnop/1".to_owned();
        for (title, rest) in [
            ("a.txt", "a.txt"),
            ("kxqvmnop 1a2b3c4d \"fix\"", "\"fix\""),
            ("kxqvmnop/1 fix", "fix"),
            ("kxqvmnop/1", ""),
            ("kxqvmnop/1-", "kxqvmnop/1-"),
            ("kxqvmnop/12 fix", "kxqvmnop/12 fix"),
        ] {
            assert_eq!(heading(&origin, title, IdKind::Change), (rest, id()), "{title}");
        }
    }

    #[test]
    fn the_hover_gives_the_number_and_the_state_of_a_commit_of_a_divergent_change() {
        assert_eq!(
            hover_text(&divergent(Divergence::Copy(1)), LocalOffset::UTC, Some("(divergent)")),
            "kxqvmnop/1 1a2b3c4d (divergent)\nAda, 1970-01-01 00:00:00\nsummary of 1a2b3c4d"
        );
        assert_eq!(
            hover_text(&divergent(Divergence::Hidden), LocalOffset::UTC, Some("(hidden)")),
            "kxqvmnop 1a2b3c4d (hidden)\nAda, 1970-01-01 00:00:00\nsummary of 1a2b3c4d"
        );
    }

    fn heading<'t>(origin: &LineOrigin, title: &'t str, kind: IdKind) -> (&'t str, String) {
        let h = revision_heading(origin, title, kind);
        (h.title, h.id.into_owned())
    }

    #[test]
    fn a_heading_names_its_commit_beside_a_label_or_file_name() {
        let origin = jj("1a2b3c4d", "kxqvmnop");
        assert_eq!(heading(&origin, "main", IdKind::Change), ("main", "kxqvmnop".to_owned()));
        assert_eq!(heading(&origin, "a.txt", IdKind::Commit), ("a.txt", "1a2b3c4d".to_owned()));
        assert_eq!(
            heading(&git("1a2b3c4"), "a_LOCAL_1234.txt", IdKind::Change),
            ("a_LOCAL_1234.txt", "1a2b3c4".to_owned())
        );
    }

    #[test]
    fn a_title_that_starts_with_the_change_id_loses_it_to_the_chip() {
        let origin = jj("1a2b3c4d", "kxqvmnop");
        assert_eq!(
            heading(&origin, "kxqvmnop fix parsing", IdKind::Change),
            ("fix parsing", "kxqvmnop".to_owned())
        );
        assert_eq!(
            heading(&origin, "kxqvmnop fix parsing", IdKind::Commit),
            ("fix parsing", "1a2b3c4d".to_owned()),
            "the chip names the commit; the title names neither ID"
        );
        assert_eq!(
            heading(&origin, "kxqvmnop", IdKind::Change),
            ("", "kxqvmnop".to_owned()),
            "a title of the ID alone is left empty"
        );
    }

    #[test]
    fn the_label_of_a_jj_term_loses_both_ids_and_the_chip_goes_first() {
        let origin = jj("1a2b3c4d", "kxqvmnop");
        let label = "kxqvmnop 1a2b3c4d \"fix parsing\"";
        for kind in [IdKind::Change, IdKind::Commit] {
            let heading = revision_heading(&origin, label, kind);
            assert_eq!((heading.title, heading.leads), ("\"fix parsing\"", true));
        }
        // A name before the IDs, and a title without a change ID, keep the chip after them.
        for title in ["main", "tree of kxqvmnop 1a2b3c4d \"fix\"", "1a2b3c4d fix"] {
            assert!(!revision_heading(&origin, title, IdKind::Change).leads, "{title}");
        }
    }

    #[test]
    fn a_git_title_that_starts_with_the_commit_loses_it_to_the_chip() {
        assert_eq!(
            heading(&git("1a2b3c4"), "1a2b3c4 fix parsing", IdKind::Change),
            ("fix parsing", "1a2b3c4".to_owned())
        );
    }

    #[test]
    fn a_title_that_only_begins_with_the_ids_characters_keeps_them() {
        let origin = git("1a2b3c4");
        assert_eq!(
            heading(&origin, "1a2b3c4d.txt", IdKind::Commit),
            ("1a2b3c4d.txt", "1a2b3c4".to_owned())
        );
        assert_eq!(
            heading(&origin, "x 1a2b3c4", IdKind::Commit),
            ("x 1a2b3c4", "1a2b3c4".to_owned())
        );
    }

    #[test]
    fn a_heading_titled_with_the_mark_alone_leaves_the_mark_to_its_chip() {
        let mut at = jj("1a2b3c4d", "kxqvmnop");
        let title =
            |at: &LineOrigin, title| revision_heading(at, title, IdKind::Change).title.to_owned();
        assert_eq!(title(&at, "@"), "@", "a commit that is not the working copy's");
        at.working_copy = true;
        assert_eq!(title(&at, "@"), "");
        for kept in ["@-", "@ at operation 1f2e", "a@b.txt"] {
            assert_eq!(title(&at, kept), kept);
        }
    }

    #[test]
    fn the_hover_names_the_change_author_time_and_summary() {
        let origin = LineOrigin {
            change: ChangeInfo {
                commit: "1a2b3c4d".to_owned(),
                change_id: Some("kxqvmnop".to_owned()),
                full: vcs::FullIds::default(),
                summary: Some("fix parsing".to_owned()),
                unique: vcs::UniquePrefixes::default(),
            },
            description: "fix parsing\n".to_owned(),
            author: "Ada".to_owned(),
            // 2001-02-03T04:05:06Z, recorded at UTC+01:00.
            time: Timestamp { seconds: 981_173_106, offset_seconds: 3600 },
            working_copy: false,
            divergence: None,
            hidden: false,
        };
        assert_eq!(
            hover_text(&origin, LocalOffset(jiff::tz::offset(-5)), None),
            "kxqvmnop 1a2b3c4d\nAda, 2001-02-02 23:05:06\nfix parsing"
        );
    }

    #[test]
    fn the_hover_of_a_git_commit_without_a_summary_names_no_change_id() {
        let origin = LineOrigin {
            change: ChangeInfo {
                commit: "1a2b3c4".to_owned(),
                change_id: None,
                full: vcs::FullIds::default(),
                summary: None,
                unique: vcs::UniquePrefixes::default(),
            },
            description: String::new(),
            author: "Ada".to_owned(),
            time: Timestamp { seconds: 0, offset_seconds: -5400 },
            working_copy: false,
            divergence: None,
            hidden: false,
        };
        assert_eq!(
            hover_text(&origin, LocalOffset::UTC, None),
            "1a2b3c4\nAda, 1970-01-01 00:00:00"
        );
    }

    #[test]
    fn the_hover_gives_the_whole_description_without_its_last_line_end() {
        let mut origin = git("1a2b3c4");
        origin.description = "fix parsing\n\nThe lexer kept a CR.\n- drop it\n".to_owned();
        assert_eq!(
            hover_text(&origin, LocalOffset::UTC, None),
            "1a2b3c4\nAda, 1970-01-01 00:00:00\nfix parsing\n\nThe lexer kept a CR.\n- drop it"
        );
    }

    #[test]
    fn the_hover_of_a_time_out_of_range_shows_the_raw_seconds() {
        let mut origin = git("1a2b3c4");
        origin.time = Timestamp { seconds: i64::MAX, offset_seconds: 0 };
        assert_eq!(
            hover_text(&origin, LocalOffset::UTC, None),
            format!("1a2b3c4\nAda, {} s\nsummary of 1a2b3c4", i64::MAX)
        );
    }

    #[test]
    fn the_hover_of_an_offset_beyond_a_day_still_shows_the_time() {
        // Git records offsets up to ±99:99; no time zone lies more than 26 hours from UTC.
        const OFFSET_BEYOND_ANY_ZONE: i32 = 27 * 3600;
        let mut origin = git("1a2b3c4");
        origin.time = Timestamp { seconds: 0, offset_seconds: OFFSET_BEYOND_ANY_ZONE };
        assert_eq!(
            hover_text(&origin, LocalOffset::UTC, None),
            "1a2b3c4\nAda, 1970-01-01 00:00:00\nsummary of 1a2b3c4"
        );
    }

    #[test]
    fn lines_from_one_commit_in_a_row_make_one_run() {
        let (one, two) = (git("c1"), git("c2"));
        let lines = [Some(&one), Some(&one), None, Some(&two), Some(&one), Some(&one)];
        assert_eq!(commit_runs(lines), [(0..2, &one), (3..4, &two), (4..6, &one)]);
    }

    #[test]
    fn lines_without_origins_make_no_runs() {
        assert_eq!(commit_runs([]), []);
        assert_eq!(commit_runs([None, None]), []);
        let one = git("c1");
        assert_eq!(commit_runs([None, Some(&one)]), [(1..2, &one)]);
        // A line without an origin ends the run, even between lines of one commit.
        assert_eq!(commit_runs([Some(&one), None, Some(&one)]), [(0..1, &one), (2..3, &one)]);
    }

    #[test]
    fn origins_of_one_commit_are_one_run_whoever_holds_them() {
        // Two copies of one commit's origin, as two inputs give them.
        let (one, again) = (git("c1"), git("c1"));
        assert_eq!(commit_runs([Some(&one), Some(&again)]), [(0..2, &one)]);
    }
}
