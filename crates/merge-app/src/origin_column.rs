//! The origin column both windows show (spec §6.4, §7.3): each input's line origins, whether
//! the column is turned on, the ID it names a commit by, and the commit each input shows in
//! its heading.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::scale::{self, at_base};
use gpui_kit::Rems;
use gpui_kit::base::ObservedElement;
use gpui_kit::base::input::{LineLabel, LineLabels};
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, Div, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, SharedString, Stateful, Styled as _, TestSupportExt as _, Window,
    div, px,
};
use merge_core::merge3::Source;
use merge_view::origin::{OriginKey, Origins, gutter_id, revision_heading, shown_kind};
use vcs::{Annotation, ChangeInfo, IdKind, LineOrigin, VcsError};

use crate::error_text::describe;
use crate::id_chip::{CopyIds, FullId, ShortId, chip_width, copyable, series_chip, series_line};
use crate::pick_list::marked;
use crate::strings;

/// The space between the line numbers and the chips (`docs/STYLE.md` § Gutter order).
const CHIP_GAP: Rems = at_base(8.);
/// The space between the chips and the marks after them.
const CHIP_END_GAP: Rems = at_base(4.);
/// The characters of a short ID (spec §6.5).
const ID_CHARACTERS: usize = 8;
/// A chip's height, relative to its text size.
const CHIP_LINE_SCALE: f32 = 1.5;
/// The least space over and under a chip, so the chips of two adjacent rows stay apart.
const CHIP_ROW_INSET: Pixels = px(1.);
/// The width of the line that joins the lines of a run, and of its foot (`docs/STYLE.md`
/// § Controls).
const LINE_WIDTH: Pixels = px(1.);
const FOOT_WIDTH: Rems = at_base(7.);

/// The sizes of the origin column in a window's text size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ColumnSize {
    pub(crate) width: Pixels,
    /// The text size of the chips, as in a pane heading.
    text: Pixels,
}

impl ColumnSize {
    /// The column beside panes whose text is `pane_text` in size: as wide as the chip of an ID
    /// of `characters` and the gaps around it.
    fn new(characters: usize, pane_text: Pixels, cx: &App) -> Self {
        let text = pane_text * crate::window::CHIP_TEXT_SCALE;
        Self {
            width: scale::pixels(CHIP_GAP + CHIP_END_GAP, cx) + chip_width(characters, text, cx),
            text,
        }
    }
}

/// The line that joins the lines of a run, under its chip, as the stem of an `I`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stem {
    /// The length of the ID that sets the axis of the chip and the line.
    pub(crate) characters: usize,
    /// The place of the run's change in the series of colours; none for jj's `@`.
    pub(crate) slot: Option<usize>,
    /// Whether the run ends here, where the line has a foot.
    pub(crate) ends: bool,
}

/// The chip of the first line of a run, and the menu that copies its IDs.
pub(crate) struct OriginChip {
    element: ObservedElement<Stateful<Div>>,
    menu: SharedString,
    full: Option<FullId>,
}

/// The chip of the first line of a run, `id`. It has the colour of `slot`. Without one it is
/// jj's `@`, on the band the lists mark it with.
pub(crate) fn origin_chip(
    element: ElementId,
    id: &ShortId,
    slot: Option<usize>,
    cx: &App,
) -> OriginChip {
    let theme = cx.theme();
    let chip = match slot {
        Some(slot) => series_chip(id, slot, cx),
        None => marked(&id.text, theme)
            .font_family(theme.mono_font_family.clone())
            .text_color(theme.foreground),
    };
    OriginChip {
        menu: format!("{element}-menu").into(),
        element: chip.id(element).test_support(),
        full: id.full.clone(),
    }
}

/// The origin column beside a run or a part of it, as tall as its parent: past the gap after
/// the line numbers, `chip` at the middle of the first row, `row_height` tall, and `stem`,
/// named `line`, down the rest. The last line of the run leaves the space under the line that
/// the first leaves over the chip, so a run of one line shows its chip alone.
pub(crate) fn origin_run(
    chip: Option<OriginChip>,
    line: ElementId,
    stem: Stem,
    size: ColumnSize,
    row_height: Pixels,
    cx: &App,
) -> AnyElement {
    let height = (size.text * CHIP_LINE_SCALE).min(row_height - CHIP_ROW_INSET * 2.);
    let inset = (row_height - height) / 2.;
    let colour = series_line(stem.slot, cx.theme().is_dark());
    let foot = stem.ends.then(|| div().flex_none().w(FOOT_WIDTH).h(LINE_WIDTH).bg(colour));
    v_flex()
        .ml(CHIP_GAP)
        .w(chip_width(stem.characters, size.text, cx))
        .h_full()
        .children(chip.map(|OriginChip { element, menu, full }| {
            let chip = element.h(height).text_size(size.text).line_height(height);
            div().flex_none().mt(inset).self_center().child(copyable(menu, chip, full.as_ref()))
        }))
        .child(
            v_flex()
                .id(line)
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .items_center()
                .when(stem.ends, |stem| stem.mb(inset))
                .child(div().flex_1().w(LINE_WIDTH).bg(colour))
                .children(foot),
        )
        .into_any_element()
}

/// The chip on line `line` of an editor whose lines come from input `source`.
#[must_use]
pub fn label_chip_id(source: Source, line: usize) -> ElementId {
    ElementId::Name(format!("origin-label-{source:?}-{line}").into())
}

/// The line under the chip of [`label_chip_id`], down the rest of its run.
#[must_use]
pub fn label_line_id(source: Source, line: usize) -> ElementId {
    ElementId::Name(format!("origin-line-{source:?}-{line}").into())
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

/// The place of `origin`'s change in `slots`, which hold every change of the annotations shown;
/// none for jj's working-copy commit, which has a colour of its own.
fn slot_of(slots: &Slots, origin: &LineOrigin, kind: IdKind) -> Option<usize> {
    (!origin.working_copy)
        .then(|| slots.get(full_id(&origin.change, kind)).copied().unwrap_or_default())
}

/// The length of the ID in whose width the chip of `origin` is centred: its own, or for jj's
/// `@` that of a short ID, so the chips of a column share one axis.
fn axis_characters(origin: &LineOrigin, kind: IdKind) -> usize {
    if origin.working_copy { ID_CHARACTERS } else { gutter_id(origin, kind).len() }
}

/// How many leading characters of `origin`'s [`gutter_id`] name the commit alone; none for
/// jj's `@`.
fn unique_of(origin: &LineOrigin, kind: IdKind) -> Option<usize> {
    origin.change.unique(shown_kind(origin, kind)).filter(|_| !origin.working_copy)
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
    /// every pane. None for jj's `@`, which has the lime of a mark.
    pub slot: Option<usize>,
    pub hover: SharedString,
    /// What the menu of the chip copies; none without a label.
    pub full: Option<FullId>,
}

/// One origin of an annotation, which it shares. A copy costs a reference count.
#[derive(Debug, Clone)]
pub(crate) struct SharedOrigin {
    annotation: Arc<Annotation>,
    index: usize,
}

impl SharedOrigin {
    fn get(&self) -> Option<&LineOrigin> {
        self.annotation.origins.get(self.index)
    }

    /// The text of the hover card, with the whole description.
    fn hover_text(&self) -> SharedString {
        self.get().map_or_default(strings::origin_hover).into()
    }

    /// The builder of the hover card, which makes its text when it shows.
    pub(crate) fn hover_card(self) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| crate::tooltip::tooltip(self.hover_text()).build(window, cx)
    }
}

/// What a row of a top pane draws in the origin column. Each redraw makes one for each visible
/// row, so it holds the origin and not the text of the hover card.
pub(crate) struct RowOrigin {
    /// The ID on the first line of a run.
    pub(crate) label: Option<ShortId>,
    /// As [`OriginCell::slot`].
    pub(crate) slot: Option<usize>,
    pub(crate) origin: SharedOrigin,
}

/// The chip that names the commit a pane's input shows (spec §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionChip {
    pub id: ShortId,
    /// Which ID `id` is: a commit's where the VCS has no change IDs.
    pub kind: IdKind,
    /// Whether the commit is jj's `@`, whose mark the heading shows before the chip.
    pub working_copy: bool,
    /// The hover card's text.
    pub hover: SharedString,
}

/// A pane heading as drawn (spec §5): its title, and the chip of the commit its input shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingText {
    /// The title, without a leading ID the chip shows.
    pub title: SharedString,
    pub chip: Option<RevisionChip>,
    /// Whether the chip is before the title, in place of the change ID there.
    pub chip_leads: bool,
    /// The copy of a divergent change that the input is, before the title.
    pub copy: Option<CopyTitle>,
}

/// The IDs of a copy in its pane's heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyTitle {
    /// The text before the IDs, such as `tree of` for a copy that jj rebased.
    pub before: SharedString,
    pub ids: CopyIds,
}

impl HeadingText {
    /// `title` alone, with no chip.
    #[must_use]
    pub fn plain(title: &SharedString) -> Self {
        Self { title: title.clone(), chip: None, chip_leads: false, copy: None }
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
    /// The length of the longest ID in the column, at least [`ID_CHARACTERS`].
    characters: usize,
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
            characters: ID_CHARACTERS,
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

    /// The sizes of the column beside panes whose text is `pane_text` in size.
    pub(crate) fn size(&self, pane_text: Pixels, cx: &App) -> ColumnSize {
        ColumnSize::new(self.characters, pane_text, cx)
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
        let longest = annotation.origins.iter().map(|origin| gutter_id(origin, self.kind).len());
        self.characters = longest.fold(self.characters, usize::max);
        if let Err(error) = self.origins.set(source, annotation) {
            tracing::error!(%error, ?source, "an annotation for an input the window lacks");
        }
    }

    /// Give each change of `annotation` without a colour the next one, `@` left out. A change keeps its colour
    /// for the life of the window, so an edit or a reload recolours nothing.
    fn colour(&mut self, annotation: &Annotation) {
        for origin in annotation.origins.iter().filter(|origin| !origin.working_copy) {
            let id = full_id(&origin.change, self.kind);
            if !self.slots.contains_key(id) {
                let next = self.slots.len();
                Arc::make_mut(&mut self.slots).insert(id.to_owned(), next);
            }
        }
    }

    /// The cell of a line from `origin`, whose run starts there with `label`.
    pub(crate) fn origin_cell(
        &self,
        origin: &LineOrigin,
        label: Option<Cow<'_, str>>,
    ) -> OriginCell {
        OriginCell {
            full: label.is_some().then(|| FullId::of_origin(origin)),
            label: label.map(SharedString::new),
            unique: unique_of(origin, self.kind),
            slot: slot_of(&self.slots, origin, self.kind),
            hover: strings::origin_hover(origin).into(),
        }
    }

    /// Show each input's annotation, in the order of `sources`, and give the reason of each
    /// input that cannot be annotated. It shows no origins.
    pub(crate) fn annotated(
        &mut self,
        sources: impl IntoIterator<Item = Source>,
        annotations: Annotated,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        for (source, annotation) in sources.into_iter().zip(annotations) {
            match annotation {
                Ok(Some(annotation)) => self.set(source, annotation),
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%error, ?source, "cannot annotate an input; it shows no origins");
                    problems.push(describe(&error));
                }
            }
        }
        problems
    }

    /// Take the commit each input shows, in the order of `sources`, for the headings, and give
    /// the reason of each one that cannot be read.
    pub(crate) fn described(
        &mut self,
        sources: impl IntoIterator<Item = Source>,
        described: Described,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        self.revisions = revisions(sources, described, &mut problems);
        problems
    }

    /// The cell of `source`'s line `line`; none for a filler row or a line without an
    /// origin.
    pub(crate) fn cell(&self, source: Source, line: Option<usize>) -> Option<OriginCell> {
        let RowOrigin { label, slot, origin } = self.row(source, line)?;
        let (label, full) = label.map_or((None, None), |id| (Some(id.text), id.full));
        let unique = origin.get().and_then(|origin| unique_of(origin, self.kind));
        Some(OriginCell { label, unique, slot, hover: origin.hover_text(), full })
    }

    /// What a row draws for `source`'s line `line`; none where [`OriginColumn::cell`] has none.
    pub(crate) fn row(&self, source: Source, line: Option<usize>) -> Option<RowOrigin> {
        let annotation = self.origins.annotation(source)?;
        let index = annotation.origin_index(line?)?;
        let origin = annotation.origins.get(index)?;
        let label = self.origins.cell_label(source, line, self.kind).map(|text| ShortId {
            text: SharedString::new(text),
            unique: unique_of(origin, self.kind),
            full: Some(FullId::of_origin(origin)),
        });
        Some(RowOrigin {
            label,
            slot: slot_of(&self.slots, origin, self.kind),
            origin: SharedOrigin { annotation: Arc::clone(annotation), index },
        })
    }

    /// The line of the run that holds `source`'s line `line`: none for a line without an
    /// origin. It ends there unless line `line + 1` comes from the same commit.
    pub(crate) fn stem(&self, source: Source, line: usize) -> Option<Stem> {
        let origin = self.origins.line(source, line)?;
        let goes_on = self
            .origins
            .line(source, line + 1)
            .is_some_and(|next| next.change.commit == origin.change.commit);
        Some(Stem {
            characters: axis_characters(origin, self.kind),
            slot: slot_of(&self.slots, origin, self.kind),
            ends: !goes_on,
        })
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
                    let label = SharedString::new(gutter_id(origin, self.kind));
                    let id = ShortId {
                        text: label.clone(),
                        unique: unique_of(origin, self.kind),
                        full: None,
                    };
                    let characters = axis_characters(origin, self.kind);
                    let (source, first) = (key.source, lines.start);
                    let (slots, kind) = (Arc::clone(&self.slots), self.kind);
                    let shared =
                        SharedOrigin { annotation: Arc::clone(annotation), index: key.index };
                    let hover = shared.clone().hover_card();
                    let chip = move |row_height, _: &mut Window, cx: &mut App| {
                        let origin = shared.get();
                        let slot = origin.and_then(|origin| slot_of(&slots, origin, kind));
                        let id = ShortId { full: origin.map(FullId::of_origin), ..id.clone() };
                        let chip = origin_chip(label_chip_id(source, first), &id, slot, cx);
                        let stem = Stem { characters, slot, ends: true };
                        let line = label_line_id(source, first);
                        origin_run(Some(chip), line, stem, size, row_height, cx)
                    };
                    Some(LineLabel::new(lines, label).with_content(chip).with_tooltip(hover))
                })
                .collect();
            LineLabels::new(size.width, labels)
        })
    }
}

/// Whether `error` tells that the files of the window are in no repository. Such files have no
/// origins, which is no failure.
pub(crate) fn is_outside_repository(error: &VcsError) -> bool {
    matches!(
        error,
        VcsError::NotARepository(_) | VcsError::OutsideRepository(_) | VcsError::NoWorkingCopy(_)
    )
}

/// The commits `described` names, each with its input from `inputs`. An input whose commit
/// cannot be read shows none and adds its reason to `problems`.
fn revisions<C: FromIterator<(Source, LineOrigin)>>(
    inputs: impl IntoIterator<Item = Source>,
    described: Described,
    problems: &mut Vec<String>,
) -> C {
    let named = |(input, described): (Source, Result<Option<LineOrigin>, _>)| match described {
        Ok(origin) => origin.map(|origin| (input, origin)),
        Err(error) => {
            tracing::warn!(%error, ?input, "cannot read an input's commit; its heading names none");
            problems.push(describe(&error));
            None
        }
    };
    inputs.into_iter().zip(described).filter_map(named).collect()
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
                unique: origin.change.unique(shown_kind(origin, kind)),
                full: Some(FullId::of_origin(origin)),
            },
            kind: shown_kind(origin, kind),
            working_copy: origin.working_copy,
            hover: strings::origin_hover(origin).into(),
        }),
        chip_leads: heading.leads,
        copy: None,
    }
}

#[cfg(test)]
mod tests {
    use vcs::{ChangeInfo, Divergence, OriginRun, Timestamp};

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
            description: "fix".to_owned(),
            author: "A".to_owned(),
            time: Timestamp { seconds: 0, offset_seconds: 0 },
            working_copy: false,
            divergence: None,
            hidden: false,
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
            |c: &OriginColumn, source, line| c.cell(source, Some(line)).and_then(|cell| cell.slot);
        let [one, two, six] = [(LEFT, 0), (LEFT, 1), (RIGHT, 1)].map(|(s, l)| slot(&c, s, l));
        assert_eq!([one, two, six], [Some(0), Some(1), Some(2)], "in order of appearance");
        assert_eq!(slot(&c, RIGHT, 0), two, "the same change in the other input");
        c.set(LEFT, split_annotation("knew", "ktwo"));
        assert_eq!([slot(&c, LEFT, 0), slot(&c, LEFT, 1)], [Some(3), two]);
    }

    #[test]
    fn the_working_copy_commit_shows_as_an_at_sign_and_takes_no_colour_of_the_series() {
        for kind in [IdKind::Change, IdKind::Commit] {
            let mut c = OriginColumn::new(2, 1, Visibility::Shown, kind);
            let mut annotation = split_annotation("kone", "ktwo");
            annotation.origins[0].working_copy = true;
            annotation.origins[0].change.unique =
                vcs::UniquePrefixes { change: Some(2), commit: Some(3) };
            let ids = strings::origin_hover(&annotation.origins[0]);
            c.set(LEFT, annotation);
            let at = c.cell(LEFT, Some(0)).expect("an origin");
            assert_eq!(
                at,
                OriginCell {
                    label: Some("@".into()),
                    unique: None,
                    slot: None,
                    hover: ids.into(),
                    full: Some(FullId::Revision {
                        change: Some("konewxyz".into()),
                        commit: "c0ffee0123".into(),
                    }),
                },
                "{kind:?}: the hover card keeps the IDs"
            );
            assert_eq!(c.cell(LEFT, Some(1)).expect("an origin").slot, Some(0), "{kind:?}");
            let labels: Vec<_> = run_label_texts(&c).into_iter().map(|(_, text)| text).collect();
            assert_eq!([&*labels[0], &*labels[2]], ["@", "@"], "{kind:?}");
            assert_ne!(labels[1], "@", "{kind:?}");
        }
    }

    /// Commit `c0ffee` of divergent change `kxqvmnop`, of which `unique` characters are unique.
    fn divergent(divergence: Divergence, unique: usize) -> LineOrigin {
        let mut origin = origin("kxqvmnop");
        origin.change.unique = vcs::UniquePrefixes { change: Some(unique), commit: Some(3) };
        let hidden = divergence == Divergence::Hidden;
        LineOrigin { divergence: Some(divergence), hidden, ..origin }
    }

    fn alone(origin: LineOrigin) -> Annotation {
        Annotation { origins: vec![origin], runs: vec![OriginRun { lines: 0..1, origin: 0 }] }
    }

    #[test]
    fn the_copies_of_a_divergent_change_share_a_colour_and_differ_in_their_number() {
        let mut c = column(Visibility::Shown);
        c.set(LEFT, alone(divergent(Divergence::Copy(0), 2)));
        c.set(RIGHT, alone(divergent(Divergence::Copy(1), 2)));
        let shown = |source| {
            let cell = c.cell(source, Some(0)).expect("an origin");
            (cell.label.expect("a label").to_string(), cell.unique, cell.slot)
        };
        assert_eq!(shown(LEFT), ("kxqvmn/0".to_owned(), Some(2), Some(0)));
        assert_eq!(shown(RIGHT), ("kxqvmn/1".to_owned(), Some(2), Some(0)));
    }

    #[test]
    fn a_hidden_commit_of_a_divergent_change_highlights_the_prefix_of_its_commit_id() {
        let mut c = column(Visibility::Shown);
        c.set(LEFT, alone(divergent(Divergence::Hidden, 2)));
        let cell = c.cell(LEFT, Some(0)).expect("an origin");
        assert_eq!((cell.label, cell.unique), (Some("c0ffee".into()), Some(3)));
        c.described([LEFT], vec![Ok(Some(divergent(Divergence::Hidden, 2)))]);
        let chip = c.heading(LEFT, &"a.rs".into()).chip.expect("a chip");
        assert_eq!(
            (chip.id.text, chip.id.unique, chip.kind),
            ("c0ffee".into(), Some(3), IdKind::Commit)
        );
    }

    #[test]
    fn the_hover_tells_that_a_change_is_divergent_or_that_a_commit_is_hidden() {
        let ids = |divergence| {
            let mut c = column(Visibility::Shown);
            c.set(LEFT, alone(divergent(divergence, 2)));
            let hover = c.cell(LEFT, Some(0)).expect("an origin").hover;
            hover.lines().next().expect("the IDs").to_owned()
        };
        assert_eq!(ids(Divergence::Copy(1)), "kxqvmnop/1 c0ffee (divergent)");
        assert_eq!(ids(Divergence::Hidden), "kxqvmnop c0ffee (hidden)");
        let old = strings::origin_hover(&LineOrigin { hidden: true, ..origin("kxyz") });
        assert_eq!(old.lines().next(), Some("kxyz c0ffee (hidden)"), "one visible commit");
    }

    /// What the menu of a chip copies for the commit of `divergent`.
    fn copied(divergence: Divergence) -> [Option<FullId>; 2] {
        let mut c = column(Visibility::Shown);
        c.set(LEFT, alone(divergent(divergence, 2)));
        c.described([LEFT], vec![Ok(Some(divergent(divergence, 2)))]);
        let chip = c.heading(LEFT, &"a.rs".into()).chip.expect("a chip");
        [chip.id.full, c.cell(LEFT, Some(0)).expect("an origin").full]
    }

    #[test]
    fn a_divergent_copy_copies_the_change_id_with_its_number() {
        let ids =
            FullId::Revision { change: Some("kxqvmnopwxyz/1".into()), commit: "c0ffee0123".into() };
        assert_eq!(copied(Divergence::Copy(1)), [Some(ids.clone()), Some(ids)]);
    }

    #[test]
    fn a_hidden_commit_of_a_divergent_change_copies_its_commit_id_alone() {
        let ids = FullId::Revision { change: None, commit: "c0ffee0123".into() };
        assert_eq!(copied(Divergence::Hidden), [Some(ids.clone()), Some(ids)]);
    }

    #[test]
    fn a_hidden_commit_of_a_change_with_one_visible_commit_copies_its_commit_id_alone() {
        let mut c = column(Visibility::Shown);
        let old = LineOrigin { hidden: true, ..origin("kxyz") };
        c.set(LEFT, alone(old.clone()));
        c.described([LEFT], vec![Ok(Some(old))]);
        let ids = Some(FullId::Revision { change: None, commit: "c0ffee0123".into() });
        let chip = c.heading(LEFT, &"a.rs".into()).chip.expect("a chip");
        assert_eq!(chip.id.full, ids);
        assert_eq!(c.cell(LEFT, Some(0)).expect("an origin").full, ids);
    }

    #[gpui_kit::test]
    fn the_column_grows_to_show_the_number_after_a_long_unique_prefix(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        const PANE_TEXT: Pixels = px(12.);
        cx.update(gpui_kit::component::init);
        let mut c = column(Visibility::Shown);
        c.set(LEFT, alone(divergent(Divergence::Copy(1), 6)));
        let width = |c: &OriginColumn, cx: &App| c.size(PANE_TEXT, cx).width;
        let fits = |characters, cx: &App| ColumnSize::new(characters, PANE_TEXT, cx).width;
        cx.update(|cx| assert_eq!(width(&c, cx), fits(8, cx), "kxqvmn/1"));
        c.set(LEFT, alone(divergent(Divergence::Copy(1), 7)));
        cx.update(|cx| assert_eq!(width(&c, cx), fits(9, cx), "kxqvmno/1"));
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
