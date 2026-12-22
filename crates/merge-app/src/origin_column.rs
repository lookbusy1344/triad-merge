//! The origin column both windows show (spec §6.4, §7.3): each input's line origins, whether
//! the column is turned on, the ID it names a commit by, and the commit each input shows in
//! its heading.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::input::{LineLabel, LineLabels};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Pixels, SharedString, Styled as _, TestSupportExt as _, div, px,
};
use merge_core::merge3::Source;
use merge_view::origin::{OriginKey, Origins, hover_text, revision_heading, short_id};
use vcs::{Annotation, ChangeInfo, IdKind, LineOrigin, VcsError};

use crate::id_chip::{FullId, ShortId, chip_width, series_chip};
use crate::local_offset;

/// The space between the line numbers and the chips (`docs/STYLE.md` § Gutter order).
const CHIP_GAP: Pixels = px(8.);
/// The space between the chips and the marks after them.
const CHIP_END_GAP: Pixels = px(4.);
/// The characters of a short ID (spec §6.5).
const ID_CHARACTERS: usize = 8;
/// A chip's height, relative to its text size.
const CHIP_LINE_SCALE: f32 = 1.5;
/// The least space over and under a chip, so the chips of two adjacent rows stay apart.
const CHIP_ROW_INSET: Pixels = px(1.);

/// The sizes of the origin column in a window's text size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ColumnSize {
    pub(crate) width: Pixels,
    /// The text size of the chips, as in a pane heading.
    text: Pixels,
}

impl ColumnSize {
    /// The column beside panes whose text is `pane_text` in size: as wide as a short ID's chip
    /// and the gaps around it.
    pub(crate) fn new(pane_text: Pixels, cx: &App) -> Self {
        let text = pane_text * crate::window::CHIP_TEXT_SCALE;
        Self { width: CHIP_GAP + chip_width(ID_CHARACTERS, text, cx) + CHIP_END_GAP, text }
    }
}

/// The chip of the first line of a run, `id`, in the colour of `slot` and a row `row_height`
/// tall: past the gap after the line numbers, at the middle of the row.
pub(crate) fn origin_chip(
    element: ElementId,
    id: &ShortId,
    slot: usize,
    size: ColumnSize,
    row_height: Pixels,
    cx: &App,
) -> AnyElement {
    let height = (size.text * CHIP_LINE_SCALE).min(row_height - CHIP_ROW_INSET * 2.);
    div()
        .flex()
        .items_center()
        .h(row_height)
        .pl(CHIP_GAP)
        .child(
            series_chip(id, slot, cx)
                .id(element)
                .test_support()
                .text_size(size.text)
                .line_height(height),
        )
        .into_any_element()
}

/// The chip on line `line` of an editor whose lines come from input `source`.
#[must_use]
pub fn label_chip_id(source: Source, line: usize) -> ElementId {
    ElementId::Name(format!("origin-label-{source:?}-{line}").into())
}

/// The place of each change in the column's series of colours, by its full ID.
type Slots = HashMap<String, usize>;

/// The full ID that a column of `kind` colours `change` by.
fn full_id(change: &ChangeInfo, kind: IdKind) -> &str {
    match (kind, &change.full.change) {
        (IdKind::Change, Some(id)) => id,
        _ => &change.full.commit,
    }
}

/// The place of `change` in `slots`, which hold every change of the annotations shown.
fn slot_of(slots: &Slots, change: &ChangeInfo, kind: IdKind) -> usize {
    slots.get(full_id(change, kind)).copied().unwrap_or_default()
}

/// The kind of ID that names `change` when the settings ask for `kind`: a commit's where the
/// VCS has no change IDs.
fn shown_kind(change: &ChangeInfo, kind: IdKind) -> IdKind {
    change.change_id.as_ref().map_or(IdKind::Commit, |_| kind)
}

/// Whether a column or a view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Visibility {
    #[default]
    Hidden,
    Shown,
}

impl Visibility {
    #[must_use]
    pub fn shown(self) -> bool {
        self == Self::Shown
    }

    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::Hidden => Self::Shown,
            Self::Shown => Self::Hidden,
        }
    }
}

impl From<bool> for Visibility {
    fn from(shown: bool) -> Self {
        if shown { Self::Shown } else { Self::Hidden }
    }
}

/// What a pane's origin column shows for one cell: the short ID on the first line of a run,
/// and the hover card's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginCell {
    pub label: Option<SharedString>,
    /// How many leading characters of the label name the commit alone.
    pub unique: Option<usize>,
    /// The change's place in the window's series of colours: one change has one place in
    /// every pane.
    pub slot: usize,
    pub hover: SharedString,
}

/// The chip that names the commit a pane's input shows (spec §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionChip {
    pub id: ShortId,
    /// Which ID `id` is: a commit's where the VCS has no change IDs.
    pub kind: IdKind,
    /// The hover card's text.
    pub hover: SharedString,
}

/// A pane heading as drawn (spec §5): its title, and the chip of the commit its input shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingText {
    /// The title, without a leading ID the chip shows.
    pub title: SharedString,
    pub chip: Option<RevisionChip>,
}

impl HeadingText {
    /// `title` alone, with no chip.
    #[must_use]
    pub fn plain(title: &SharedString) -> Self {
        Self { title: title.clone(), chip: None }
    }
}

/// What the VCS records about each input's commit.
pub(crate) type Described = Vec<Result<Option<LineOrigin>, VcsError>>;
/// Each input's annotation.
pub(crate) type Annotated = Vec<Result<Option<Annotation>, VcsError>>;

/// A window's line origins and how its column shows them.
pub(crate) struct OriginColumn {
    origins: Origins,
    column: Visibility,
    kind: IdKind,
    /// Shared with the editors' labels, which look their colour up when they draw.
    slots: Arc<Slots>,
    /// The commit each input shows, once loaded.
    revisions: Vec<(Source, LineOrigin)>,
}

impl OriginColumn {
    /// The column of a window over `sides` sides and `bases` bases, none loaded.
    pub(crate) fn new(sides: usize, bases: usize, column: Visibility, kind: IdKind) -> Self {
        Self {
            origins: Origins::new(sides, bases),
            column,
            kind,
            slots: Arc::default(),
            revisions: Vec::new(),
        }
    }

    pub(crate) fn origins(&self) -> &Origins {
        &self.origins
    }

    /// A copy of the origins for a task off the UI thread; it shares each annotation.
    pub(crate) fn shared(&self) -> Origins {
        self.origins.clone()
    }

    /// The ID the column and the headings name a commit by.
    pub(crate) fn kind(&self) -> IdKind {
        self.kind
    }

    /// Whether the column shows: it is turned on and the origins have loaded. A window
    /// without origins draws no empty column (spec §7.3).
    pub(crate) fn shown(&self) -> bool {
        self.column.shown() && self.origins.loaded()
    }

    /// Turn the column on or off.
    pub(crate) fn toggle(&mut self) {
        self.column = self.column.toggled();
    }

    /// Show `annotation` as `source`'s origins. An input the window lacks is a defect, logged.
    pub(crate) fn set(&mut self, source: Source, annotation: Annotation) {
        self.colour(&annotation);
        if let Err(error) = self.origins.set(source, annotation) {
            tracing::error!(%error, ?source, "an annotation for an input the window lacks");
        }
    }

    /// Give each change of `annotation` without a colour the next one. A change keeps its colour
    /// for the life of the window, so an edit or a reload recolours nothing.
    fn colour(&mut self, annotation: &Annotation) {
        for origin in &annotation.origins {
            let id = full_id(&origin.change, self.kind);
            if !self.slots.contains_key(id) {
                let next = self.slots.len();
                Arc::make_mut(&mut self.slots).insert(id.to_owned(), next);
            }
        }
    }

    /// The cell of a line from `origin`, whose run starts there with `label`.
    pub(crate) fn origin_cell(&self, origin: &LineOrigin, label: Option<&str>) -> OriginCell {
        OriginCell {
            label: label.map(SharedString::new),
            unique: origin.change.unique(self.kind),
            slot: slot_of(&self.slots, &origin.change, self.kind),
            hover: hover_text(origin, local_offset()).into(),
        }
    }

    /// Show each input's annotation, in the order of `sources`. An input that cannot be
    /// annotated shows no origins, and says why in the log.
    pub(crate) fn annotated(
        &mut self,
        sources: impl IntoIterator<Item = Source>,
        annotations: Annotated,
    ) {
        for (source, annotation) in sources.into_iter().zip(annotations) {
            match annotation {
                Ok(Some(annotation)) => self.set(source, annotation),
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%error, ?source, "cannot annotate an input; it shows no origins");
                }
            }
        }
    }

    /// Take the commit each input shows, in the order of `sources`, for the headings.
    pub(crate) fn described(
        &mut self,
        sources: impl IntoIterator<Item = Source>,
        described: Described,
    ) {
        self.revisions = revisions(sources, described).collect();
    }

    /// The cell of `source`'s line `line`; none for a filler row or a line without an
    /// origin.
    pub(crate) fn cell(&self, source: Source, line: Option<usize>) -> Option<OriginCell> {
        let origin = self.origins.cell(source, line)?;
        let label = self.origins.cell_label(source, line, self.kind);
        Some(self.origin_cell(origin, label))
    }

    /// The heading of `source`'s pane, titled `title`.
    pub(crate) fn heading(&self, source: Source, title: &SharedString) -> HeadingText {
        let revision = self.revisions.iter().find(|(s, _)| *s == source).map(|(_, origin)| origin);
        heading_text(revision, title, self.kind)
    }

    /// An editor gutter's labels for `runs`, from [`Origins::result_runs`] or
    /// [`Origins::runs`], while the column shows. A run whose origin is gone gets no label. A
    /// short ID fits inside its `SharedString`, so a label allocates nothing; the hover card
    /// shares the annotation and builds its text when it shows.
    pub(crate) fn run_labels(
        &self,
        runs: impl IntoIterator<Item = (Range<usize>, OriginKey)>,
        size: ColumnSize,
    ) -> Option<LineLabels> {
        self.shown().then(|| {
            let labels = runs
                .into_iter()
                .filter_map(|(lines, key)| {
                    let annotation = self.origins.annotation(key.source)?;
                    let origin = annotation.origins.get(key.index)?;
                    let label = SharedString::new(short_id(origin, self.kind));
                    let id = ShortId {
                        text: label.clone(),
                        unique: origin.change.unique(self.kind),
                        full: None,
                    };
                    let (source, first) = (key.source, lines.start);
                    let (slots, kind) = (Arc::clone(&self.slots), self.kind);
                    let (of, at) = (Arc::clone(annotation), key.index);
                    let chip = move |row_height, _: &mut gpui_kit::Window, cx: &mut App| {
                        let slot = of
                            .origins
                            .get(at)
                            .map_or_default(|origin| slot_of(&slots, &origin.change, kind));
                        origin_chip(label_chip_id(source, first), &id, slot, size, row_height, cx)
                    };
                    let (annotation, index) = (Arc::clone(annotation), key.index);
                    let hover = move |window: &mut gpui_kit::Window, cx: &mut App| {
                        let text = annotation
                            .origins
                            .get(index)
                            .map_or_default(|origin| hover_text(origin, local_offset()));
                        crate::tooltip::tooltip(text).build(window, cx)
                    };
                    Some(LineLabel::new(lines, label).with_content(chip).with_tooltip(hover))
                })
                .collect();
            LineLabels::new(size.width, labels)
        })
    }
}

/// The commits `described` names, each with its input from `inputs`; an input whose commit
/// cannot be read shows none.
fn revisions(
    inputs: impl IntoIterator<Item = Source>,
    described: Described,
) -> impl Iterator<Item = (Source, LineOrigin)> {
    inputs.into_iter().zip(described).filter_map(|(input, described)| {
        described
            .inspect_err(|error| {
                tracing::warn!(%error, ?input, "cannot read an input's commit; its heading names none");
            })
            .ok()
            .flatten()
            .map(|origin| (input, origin))
    })
}

/// The heading of a pane titled `title` whose input shows the commit `revision`, its chip
/// naming the ID of `kind`.
fn heading_text(revision: Option<&LineOrigin>, title: &SharedString, kind: IdKind) -> HeadingText {
    let Some(origin) = revision else {
        return HeadingText::plain(title);
    };
    let heading = revision_heading(origin, title, kind);
    let shown = if heading.title.len() == title.len() {
        title.clone()
    } else {
        SharedString::new(heading.title)
    };
    HeadingText {
        title: shown,
        chip: Some(RevisionChip {
            id: ShortId {
                text: SharedString::new(heading.id),
                unique: origin.change.unique(kind),
                full: Some(FullId::of(&origin.change)),
            },
            kind: shown_kind(&origin.change, kind),
            hover: hover_text(origin, local_offset()).into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use vcs::{ChangeInfo, OriginRun, Timestamp};

    use super::*;

    const LEFT: Source = Source::Side(0);
    const RIGHT: Source = Source::Side(1);

    fn origin(change: &str) -> LineOrigin {
        LineOrigin {
            change: ChangeInfo {
                commit: "c0ffee".to_owned(),
                change_id: Some(change.to_owned()),
                full: vcs::FullIds {
                    commit: "c0ffee0123".to_owned(),
                    change: Some(format!("{change}wxyz")),
                },
                summary: Some("fix".to_owned()),
                unique: vcs::UniquePrefixes::default(),
            },
            author: "A".to_owned(),
            time: Timestamp { seconds: 0, offset_seconds: 0 },
        }
    }

    /// Two lines from one change.
    fn annotation() -> Annotation {
        Annotation {
            origins: vec![origin("kxyz")],
            runs: vec![OriginRun { lines: 0..2, origin: 0 }],
        }
    }

    const SIZE: ColumnSize = ColumnSize { width: px(60.), text: px(9.) };

    fn column(shown: Visibility) -> OriginColumn {
        OriginColumn::new(2, 1, shown, IdKind::Change)
    }

    #[test]
    fn the_column_shows_once_turned_on_and_loaded() {
        let mut c = column(Visibility::Shown);
        assert!(!c.shown(), "nothing loaded");
        c.annotated([LEFT], vec![Ok(Some(annotation()))]);
        assert!(c.shown());
        c.toggle();
        assert!(!c.shown(), "turned off");
        let mut hidden = column(Visibility::Hidden);
        hidden.set(LEFT, annotation());
        assert!(!hidden.shown(), "loaded but off");
    }

    #[test]
    fn a_cell_labels_the_first_line_of_a_run_and_every_line_hovers() {
        let mut c = column(Visibility::Shown);
        assert_eq!(c.cell(LEFT, Some(0)), None, "nothing loaded");
        c.annotated([LEFT, RIGHT], vec![Ok(Some(annotation())), Ok(None)]);
        let first = c.cell(LEFT, Some(0)).expect("an origin");
        assert_eq!(first.label.as_deref(), Some("kxyz"));
        let second = c.cell(LEFT, Some(1)).expect("an origin");
        assert_eq!((second.label, second.hover), (None, first.hover));
        assert_eq!(c.cell(LEFT, None), None, "a filler row");
        assert_eq!(c.cell(RIGHT, Some(0)), None, "an input without an annotation");
    }

    #[test]
    fn a_heading_takes_its_inputs_commit_and_others_stay_plain() {
        let mut c = column(Visibility::Hidden);
        let title = SharedString::from("a.rs");
        let mut named = origin("kxyz");
        named.change.unique = vcs::UniquePrefixes { change: Some(2), commit: Some(3) };
        c.described([LEFT, RIGHT], vec![Ok(Some(named)), Ok(None)]);
        let left = c.heading(LEFT, &title);
        assert_eq!(
            left.chip.map(|chip| (chip.id, chip.kind)),
            Some((
                ShortId {
                    text: "kxyz".into(),
                    unique: Some(2),
                    full: Some(FullId::Revision {
                        change: Some("kxyzwxyz".into()),
                        commit: "c0ffee0123".into(),
                    }),
                },
                IdKind::Change
            ))
        );
        assert_eq!(c.heading(RIGHT, &title), HeadingText::plain(&title));
    }

    /// Lines 0 and 2 from change `kone`, line 1 from `ktwo`.
    fn split_annotation(one: &str, two: &str) -> Annotation {
        Annotation {
            origins: vec![origin(one), origin(two)],
            runs: vec![
                OriginRun { lines: 0..1, origin: 0 },
                OriginRun { lines: 1..2, origin: 1 },
                OriginRun { lines: 2..3, origin: 0 },
            ],
        }
    }

    const SPLIT_RUNS: [(Range<usize>, OriginKey); 3] = [
        (0..1, OriginKey { source: LEFT, index: 0 }),
        (1..2, OriginKey { source: LEFT, index: 1 }),
        (2..3, OriginKey { source: LEFT, index: 0 }),
    ];

    fn run_label_texts(c: &OriginColumn) -> Vec<(Range<usize>, String)> {
        let labels = c.run_labels(SPLIT_RUNS, SIZE).expect("the column shows");
        labels.labels().iter().map(|l| (l.lines().clone(), l.label().to_string())).collect()
    }

    #[test]
    fn a_new_annotation_relabels_its_runs_and_a_missing_origin_has_none() {
        let mut c = column(Visibility::Shown);
        c.set(LEFT, split_annotation("kone", "ktwo"));
        c.set(LEFT, split_annotation("knew", "kalt"));
        assert_eq!(
            run_label_texts(&c),
            [(0..1, "knew".to_owned()), (1..2, "kalt".to_owned()), (2..3, "knew".to_owned())]
        );
        let gone = [(0..1, OriginKey { source: LEFT, index: 2 }), (1..2, SPLIT_RUNS[1].1)];
        let labels = c.run_labels(gone, SIZE).expect("the column shows");
        assert_eq!(labels.labels().len(), 1);
        assert_eq!(labels.labels()[0].lines(), &(1..2));
    }

    #[test]
    fn a_change_has_one_colour_in_every_input_and_keeps_it_when_the_origins_change() {
        let mut c = column(Visibility::Shown);
        c.annotated(
            [LEFT, RIGHT],
            vec![
                Ok(Some(split_annotation("kone", "ktwo"))),
                Ok(Some(split_annotation("ktwo", "ksix"))),
            ],
        );
        let slot =
            |c: &OriginColumn, source, line| c.cell(source, Some(line)).expect("an origin").slot;
        let [one, two, six] = [(LEFT, 0), (LEFT, 1), (RIGHT, 1)].map(|(s, l)| slot(&c, s, l));
        assert_eq!([one, two, six], [0, 1, 2], "in order of appearance");
        assert_eq!(slot(&c, RIGHT, 0), two, "the same change in the other input");
        c.set(LEFT, split_annotation("knew", "ktwo"));
        assert_eq!([slot(&c, LEFT, 0), slot(&c, LEFT, 1)], [3, two]);
    }

    #[test]
    fn labels_follow_the_column() {
        let mut c = column(Visibility::Shown);
        c.set(LEFT, annotation());
        let runs = [(0..2, OriginKey { source: LEFT, index: 0 })];
        assert_eq!(c.origins().runs(LEFT).collect::<Vec<_>>(), runs);
        assert!(c.run_labels(runs.clone(), SIZE).is_some());
        c.toggle();
        assert!(c.run_labels(runs, SIZE).is_none());
    }
}
