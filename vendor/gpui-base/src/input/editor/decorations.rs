// Modified for Triad: adds `RangeDecorationStyle::FullLine`, gutter marks in two columns,
// full-line borders with their widths, edge strips, line labels, spacer notes,
// clickable gutter marks and line numbers by a function.
// See PATCHES.md.
use crate::input::{EditorMode, InputModeKind, TextareaExtras};
use std::{collections::BTreeMap, fmt, ops::Range, rc::Rc};

use gpui::{
    AnyView, App, Context, HighlightStyle, Hsla, Pixels, SharedString, WeakEntity, Window,
};
use ropey::Rope;
use sum_tree::Bias;

use super::{InputBaseState, RopeExt as _};

/// Geometric presentation for an editor range decoration.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RangeDecorationStyle {
    /// Fill the continuous visual range.
    Fill,
    /// Draw a continuous one-pixel frame around the visual range.
    #[default]
    Frame,
    /// Fill every visual row the range touches across the full text width,
    /// whatever the length of the text on the row.
    FullLine,
}

/// Triad: a line of italic text on a spacer row, set with
/// `EditorState::set_spacer_notes`. The notes for one buffer line fill the
/// spacer rows above it in order, one row each unless `with_rows` says more;
/// a line at or past the end means the rows after the last line. A note without
/// a row of its own does not show, and one with fewer rows left than it asks for
/// takes those. A note may also fill its rows, frame them, mark them in the
/// gutter and draw an edge strip beside them, as a full-line range decoration
/// does for lines; its text sits on its first row.
#[derive(Clone, Debug, PartialEq)]
pub struct SpacerNote {
    line: usize,
    text: SharedString,
    color: Hsla,
    fill: Option<Hsla>,
    border: Option<Hsla>,
    gutter_mark: Option<GutterMark>,
    rows: usize,
    edge: Option<Hsla>,
}

impl SpacerNote {
    pub fn new(line: usize, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            line,
            text: text.into(),
            color,
            fill: None,
            border: None,
            gutter_mark: None,
            rows: 1,
            edge: None,
        }
    }

    /// Take `rows` spacer rows, framed, filled and marked as one.
    pub fn with_rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    /// Draw an edge strip at the gutter's left beside the note's rows, as
    /// [`RangeDecoration::with_edge`] does beside lines.
    pub fn with_edge(mut self, color: Hsla) -> Self {
        self.edge = Some(color);
        self
    }

    /// The spacer rows the note asks for.
    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn edge(&self) -> Option<Hsla> {
        self.edge
    }

    /// Fill the note's row across the text width, below the hatching's
    /// neighbours' text, as a full-line decoration fills a line.
    pub fn with_fill(mut self, color: Hsla) -> Self {
        self.fill = Some(color);
        self
    }

    /// Frame the note's row with a one-pixel border.
    pub fn with_border(mut self, color: Hsla) -> Self {
        self.border = Some(color);
        self
    }

    /// Mark the note's row in the gutter mark column.
    pub fn with_gutter_mark(mut self, mark: GutterMark) -> Self {
        self.gutter_mark = Some(mark);
        self
    }

    pub fn fill(&self) -> Option<Hsla> {
        self.fill
    }

    pub fn border(&self) -> Option<Hsla> {
        self.border
    }

    pub fn gutter_mark(&self) -> Option<&GutterMark> {
        self.gutter_mark.as_ref()
    }

    /// The buffer line whose spacer rows hold the note.
    pub fn line(&self) -> usize {
        self.line
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    pub fn color(&self) -> Hsla {
        self.color
    }
}

/// Triad: the gutter column that holds a [`GutterMark`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GutterMarkColumn {
    /// Between the line numbers and the text, with `gutter_marks(true)`.
    #[default]
    Inner,
    /// Between the gutter's outer edge strip and the line numbers, with
    /// `outer_gutter_marks(true)`.
    Outer,
}

/// A label and color shown in the editor gutter beside a decorated range.
///
/// The editor draws a strip in `color` beside every visual row the range
/// touches, and `label` on the first visible one. Marks show only when the
/// editor reserves a gutter column for them with `gutter_marks(true)`.
#[derive(Clone, Debug, PartialEq)]
pub struct GutterMark {
    label: SharedString,
    color: Hsla,
    clickable: bool,
    badge: Option<Hsla>,
    strip: bool,
    column: GutterMarkColumn,
}

impl GutterMark {
    /// Create a mark with a short label, usually one character.
    pub fn new(label: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            label: label.into(),
            color,
            clickable: false,
            badge: None,
            strip: true,
            column: GutterMarkColumn::Inner,
        }
    }

    /// Triad: draw the label in `label_color` on a rounded fill of the mark's
    /// color, so it reads apart from the line numbers beside it.
    pub fn with_badge(mut self, label_color: Hsla) -> Self {
        self.badge = Some(label_color);
        self
    }

    /// The label's color on its badge, when the mark has one.
    pub fn badge(&self) -> Option<Hsla> {
        self.badge
    }

    /// Triad: draw no strip, and give the label the whole mark column. For a
    /// range whose band already shows its rows.
    pub fn without_strip(mut self) -> Self {
        self.strip = false;
        self
    }

    /// Triad: show the mark in the outer column, before the line numbers. The
    /// editor must reserve that column with `outer_gutter_marks(true)`.
    pub fn outer(mut self) -> Self {
        self.column = GutterMarkColumn::Outer;
        self
    }

    /// The column that holds the mark.
    pub fn column(&self) -> GutterMarkColumn {
        self.column
    }

    /// Whether the mark draws its strip beside its rows.
    pub fn has_strip(&self) -> bool {
        self.strip
    }

    /// Show a pointing hand over the mark on a range decoration's rows: a press
    /// there acts. A press anywhere in a mark column emits
    /// `InputEvent::GutterMarkClick` whatever this says.
    pub fn clickable(mut self) -> Self {
        self.clickable = true;
        self
    }

    /// Whether the mark shows a pointing hand.
    pub fn is_clickable(&self) -> bool {
        self.clickable
    }

    /// The text drawn on the first visible row.
    pub fn label(&self) -> &SharedString {
        &self.label
    }

    /// The color of the strip and the label.
    pub fn color(&self) -> Hsla {
        self.color
    }
}

/// Builds the hover card of a [`LineLabel`].
pub type LineLabelTooltip = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

/// Builds the element a [`LineLabel`] draws, given the height of a row.
pub type LineLabelContent = Rc<dyn Fn(Pixels, &mut Window, &mut App) -> gpui::AnyElement>;

/// A label in the editor gutter beside a run of buffer lines.
///
/// The editor draws `label`, or the element of `with_content` in its place, on
/// the first visible row of the lines, and shows the hover card anywhere over
/// them.
#[derive(Clone)]
pub struct LineLabel {
    lines: Range<usize>,
    label: SharedString,
    content: Option<LineLabelContent>,
    tooltip: Option<LineLabelTooltip>,
}

impl LineLabel {
    /// Label the buffer lines `lines`, a half-open range.
    pub fn new(lines: Range<usize>, label: impl Into<SharedString>) -> Self {
        Self {
            lines,
            label: label.into(),
            content: None,
            tooltip: None,
        }
    }

    /// Draw the element built by `content` in place of the plain text. The
    /// editor calls it in each frame, for the labels on screen only.
    pub fn with_content(
        mut self,
        content: impl Fn(Pixels, &mut Window, &mut App) -> gpui::AnyElement + 'static,
    ) -> Self {
        self.content = Some(Rc::new(content));
        self
    }

    /// Show a hover card built by `tooltip` over the lines.
    pub fn with_tooltip(
        mut self,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.tooltip = Some(Rc::new(tooltip));
        self
    }

    /// The buffer lines the label stands beside.
    pub fn lines(&self) -> &Range<usize> {
        &self.lines
    }

    /// The text drawn on the first visible row.
    pub fn label(&self) -> &SharedString {
        &self.label
    }

    /// The builder of the element drawn in place of the text, if any.
    pub fn content(&self) -> Option<&LineLabelContent> {
        self.content.as_ref()
    }

    /// The hover card's builder, if any.
    pub fn tooltip(&self) -> Option<&LineLabelTooltip> {
        self.tooltip.as_ref()
    }
}

impl fmt::Debug for LineLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LineLabel")
            .field("lines", &self.lines)
            .field("label", &self.label)
            .field("content", &self.content.is_some())
            .field("tooltip", &self.tooltip.is_some())
            .finish()
    }
}

/// Triad: the text of each buffer line's number, in place of its index from 1,
/// set with `EditorState::set_line_numbers`. `label` gives a buffer line's
/// text, `width` ASCII characters, of which the column is as wide. The editor
/// calls it only for the lines it draws.
#[derive(Clone)]
pub struct LineNumbers {
    width: usize,
    label: Rc<dyn Fn(usize) -> SharedString>,
}

impl LineNumbers {
    /// Numbers `width` characters wide, each from `label`.
    pub fn new(width: usize, label: impl Fn(usize) -> SharedString + 'static) -> Self {
        Self {
            width,
            label: Rc::new(label),
        }
    }

    /// The width of every number, in characters.
    pub fn width(&self) -> usize {
        self.width
    }

    /// The number of buffer line `line`.
    pub fn label(&self, line: usize) -> SharedString {
        (self.label)(line)
    }
}

impl fmt::Debug for LineNumbers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LineNumbers")
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

/// The labels of an editor's gutter label column, set with
/// `EditorState::set_line_labels`. The column sits between the line numbers
/// and the gutter marks.
#[derive(Clone, Debug)]
pub struct LineLabels {
    width: Pixels,
    labels: Vec<LineLabel>,
}

impl LineLabels {
    /// A column `width` wide. `labels` are in line order and do not overlap.
    pub fn new(width: Pixels, labels: Vec<LineLabel>) -> Self {
        Self { width, labels }
    }

    /// The width of the column.
    pub fn width(&self) -> Pixels {
        self.width
    }

    /// The labels, in line order.
    pub fn labels(&self) -> &[LineLabel] {
        &self.labels
    }
}

/// A geometric decoration over a UTF-8 byte range.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeDecoration {
    range: Range<usize>,
    style: RangeDecorationStyle,
    color: Option<Hsla>,
    gutter_mark: Option<GutterMark>,
    border: Option<Hsla>,
    border_width: Pixels,
    edge: Option<Hsla>,
    divider: Option<Hsla>,
}

/// The width of a full-line border unless [`RangeDecoration::with_border_width`] sets one.
const DEFAULT_BORDER_WIDTH: Pixels = gpui::px(1.);

impl RangeDecoration {
    /// Create a frame using the editor foreground color.
    pub fn new(range: Range<usize>) -> Self {
        Self {
            range,
            style: RangeDecorationStyle::default(),
            color: None,
            gutter_mark: None,
            border: None,
            border_width: DEFAULT_BORDER_WIDTH,
            edge: None,
            divider: None,
        }
    }

    /// The half-open UTF-8 byte range supplied to this decoration.
    pub fn range(&self) -> &Range<usize> {
        &self.range
    }

    /// The geometric paint style.
    pub fn style(&self) -> RangeDecorationStyle {
        self.style
    }

    /// An application-owned color override, or `None` for the editor fallback.
    pub fn color(&self) -> Option<Hsla> {
        self.color
    }

    /// Choose a fill or frame without changing text layout.
    pub fn with_style(mut self, style: RangeDecorationStyle) -> Self {
        self.style = style;
        self
    }

    /// Override the editor foreground fallback with an application-owned color.
    pub fn with_color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// The mark shown in the gutter beside the range, if any.
    pub fn gutter_mark(&self) -> Option<&GutterMark> {
        self.gutter_mark.as_ref()
    }

    /// Show a mark in the gutter beside the range.
    pub fn with_gutter_mark(mut self, mark: GutterMark) -> Self {
        self.gutter_mark = Some(mark);
        self
    }

    /// The color of the border around a full-line band, if any.
    pub fn border(&self) -> Option<Hsla> {
        self.border
    }

    /// Draw a border, one pixel wide unless [`Self::with_border_width`] says otherwise,
    /// inside the band of a [`RangeDecorationStyle::FullLine`] decoration. Other styles
    /// ignore it.
    pub fn with_border(mut self, color: Hsla) -> Self {
        self.border = Some(color);
        self
    }

    /// The width of the border, drawn inside the band.
    pub fn border_width(&self) -> Pixels {
        self.border_width
    }

    /// Set the border's width.
    pub fn with_border_width(mut self, width: Pixels) -> Self {
        self.border_width = width;
        self
    }

    /// Triad: the color of the line along the top of a full-line band, if any.
    pub fn divider(&self) -> Option<Hsla> {
        self.divider
    }

    /// Triad: draw a line one pixel tall along the top of the first row of a
    /// [`RangeDecorationStyle::FullLine`] decoration, apart from the band above it. The line
    /// scrolls with that row. Other styles ignore it.
    pub fn with_divider(mut self, color: Hsla) -> Self {
        self.divider = Some(color);
        self
    }

    /// Triad: the color of the strip at the gutter's left edge beside the range, if any.
    pub fn edge(&self) -> Option<Hsla> {
        self.edge
    }

    /// Triad: draw a strip at the gutter's left edge beside the rows the range touches,
    /// in any style. The editor reserves room for it with `edge_strips(true)`; without
    /// that the strip does not show.
    pub fn with_edge(mut self, color: Hsla) -> Self {
        self.edge = Some(color);
        self
    }
}

/// A mark that the editor draws in a strip of the gutter, before the line numbers.
///
/// A non-empty range marks every line it touches. This matches Monaco's
/// [`linesDecorationsClassName`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IModelDecorationOptions.html#linesDecorationsClassName)
/// with `isWholeLine`. An empty range marks a line boundary, such as where lines
/// were deleted. When the range is at the start of a line, the mark appears above
/// that line. Otherwise it appears below the line.
///
/// The default is an empty range at the start of the document, a boundary above
/// the first line, in the editor foreground color.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GutterDecoration {
    range: Range<usize>,
    color: Option<Hsla>,
    folded_color: Option<Hsla>,
}

impl GutterDecoration {
    /// Create a mark with the editor foreground color.
    pub fn new(range: Range<usize>) -> Self {
        Self {
            range,
            color: None,
            folded_color: None,
        }
    }

    /// The decoration's half-open range of UTF-8 byte offsets.
    pub fn range(&self) -> &Range<usize> {
        &self.range
    }

    /// The application color override, or `None` to use the editor fallback.
    pub fn color(&self) -> Option<Hsla> {
        self.color
    }

    /// The color for the bar when the range starts inside a fold, or `None` to
    /// use [`Self::color`].
    pub fn folded_color(&self) -> Option<Hsla> {
        self.folded_color
    }

    /// Set the color instead of the editor foreground fallback.
    pub fn with_color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Set the color for the bar on a fold's row when the range starts inside that fold.
    pub fn with_folded_color(mut self, color: Hsla) -> Self {
        self.folded_color = Some(color);
        self
    }
}

/// The lane that an [`OverviewRulerDecoration`] uses on the vertical scrollbar track.
///
/// This matches Monaco's
/// [`OverviewRulerLane`](https://microsoft.github.io/monaco-editor/typedoc/enums/editor_editor_api.editor.OverviewRulerLane.html).
/// Its convention uses `Left` for version control, `Center` for search results,
/// and `Right` for diagnostics.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverviewRulerLane {
    /// The left third of the track.
    Left,
    /// The middle third of the track.
    #[default]
    Center,
    /// The right third of the track.
    Right,
    /// The whole width of the track.
    Full,
}

/// A mark that the editor draws on the vertical scrollbar track for a UTF-8 byte range.
///
/// This is the counterpart of Monaco's
/// [`overviewRuler`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IModelDecorationOverviewRulerOptions.html)
/// decoration option. Like a [`GutterDecoration`], an empty range marks a line boundary.
///
/// The default is an empty range at the start of the document in the center lane,
/// in the editor foreground color.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverviewRulerDecoration {
    range: Range<usize>,
    lane: OverviewRulerLane,
    color: Option<Hsla>,
}

impl OverviewRulerDecoration {
    /// Create a mark in the center lane with the editor foreground color.
    pub fn new(range: Range<usize>) -> Self {
        Self {
            range,
            lane: OverviewRulerLane::default(),
            color: None,
        }
    }

    /// The decoration's half-open range of UTF-8 byte offsets.
    pub fn range(&self) -> &Range<usize> {
        &self.range
    }

    /// The lane that this mark uses on the track.
    pub fn lane(&self) -> OverviewRulerLane {
        self.lane
    }

    /// The application color override, or `None` to use the editor fallback.
    pub fn color(&self) -> Option<Hsla> {
        self.color
    }

    /// Set the lane that this mark uses.
    pub fn with_lane(mut self, lane: OverviewRulerLane) -> Self {
        self.lane = lane;
        self
    }

    /// Set the color instead of the editor foreground fallback.
    pub fn with_color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

/// A presentation style applied to a UTF-8 byte range in an input.
///
/// This is the GPUI [`HighlightStyle`] counterpart of Monaco's
/// [`IModelDeltaDecoration`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IModelDeltaDecoration.html).
#[derive(Clone, Debug, PartialEq)]
pub struct TextDecoration {
    pub range: Range<usize>,
    pub style: HighlightStyle,
}

impl TextDecoration {
    /// Create a text decoration from a UTF-8 byte range and a GPUI style.
    pub fn new(range: Range<usize>, style: HighlightStyle) -> Self {
        Self { range, style }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct DecorationCollectionId(usize);

/// An independently managed collection of [`TextDecoration`]s.
///
/// This is the GPUI Component counterpart of Monaco's
/// [`IEditorDecorationsCollection`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IEditorDecorationsCollection.html).
#[derive(Clone, Debug)]
pub struct TextDecorationCollection {
    state: WeakEntity<InputBaseState<EditorMode>>,
    id: DecorationCollectionId,
}

impl TextDecorationCollection {
    /// Replace all decorations in this collection.
    ///
    /// This corresponds to Monaco's
    /// [`IEditorDecorationsCollection.set`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IEditorDecorationsCollection.html#set).
    pub fn set(&self, decorations: Vec<TextDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state.extras.decorations.set(self.id, decorations) {
                cx.notify();
            }
        });
    }

    /// Add decorations to this collection.
    ///
    /// This corresponds to Monaco's
    /// [`IEditorDecorationsCollection.append`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IEditorDecorationsCollection.html#append).
    pub fn append(&self, decorations: Vec<TextDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state.extras.decorations.append(self.id, decorations) {
                cx.notify();
            }
        });
    }

    /// Remove all decorations from this collection.
    ///
    /// This corresponds to Monaco's
    /// [`IEditorDecorationsCollection.clear`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IEditorDecorationsCollection.html#clear).
    pub fn clear(&self, cx: &mut App) {
        self.set(Vec::new(), cx);
    }

    /// Return the UTF-8 byte ranges in this collection.
    ///
    /// This corresponds to Monaco's
    /// [`IEditorDecorationsCollection.getRanges`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.IEditorDecorationsCollection.html#getRanges).
    pub fn get_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.state
            .read_with(cx, |state, _| {
                state
                    .extras
                    .decorations
                    .get(self.id)
                    .unwrap_or_default()
                    .iter()
                    .map(|decoration| decoration.range.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// An independently managed collection of geometric range decorations.
///
/// Clones address the same collection. Dropping a handle does not clear it; use
/// [`Self::clear`] to empty it or [`Self::dispose`] to release it permanently.
/// Operations on a disposed collection or a dropped editor are harmless no-ops.
#[derive(Clone, Debug)]
pub struct RangeDecorationCollection {
    state: WeakEntity<InputBaseState<EditorMode>>,
    id: DecorationCollectionId,
}

impl RangeDecorationCollection {
    /// Replace only this owner's decorations, clipping ranges to UTF-8 boundaries.
    pub fn set(&self, decorations: Vec<RangeDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state.extras.range_decorations.set(self.id, decorations) {
                cx.notify();
            }
        });
    }

    /// Append decorations, preserving their paint order.
    pub fn append(&self, decorations: Vec<RangeDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state.extras.range_decorations.append(self.id, decorations) {
                cx.notify();
            }
        });
    }

    /// Triad: replace this collection's decorations with `decorations`, as
    /// [`Self::set`] does. Only the decorations between the longest shared start and
    /// the longest shared end of the two lists are clipped and stored, so a small
    /// change to a long list costs little. The others keep the ranges that edits gave them.
    pub fn reconcile(&self, decorations: Vec<RangeDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let text = &state.text;
            let collections = &mut state.extras.range_decorations;
            if collections.reconcile(self.id, decorations, |changed| normalize(text, changed)) {
                cx.notify();
            }
        });
    }

    /// Empty this collection without invalidating its handles.
    pub fn clear(&self, cx: &mut App) {
        self.set(Vec::new(), cx);
    }

    /// Release this collection, invalidating all of its cloned handles.
    pub fn dispose(&self, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            if state
                .extras
                .range_decorations
                .entries
                .remove(&self.id)
                .is_some()
            {
                cx.notify();
            }
        });
    }

    /// Triad: read the decorations, with their tracked ranges, in insertion order.
    pub fn get_decorations(&self, cx: &App) -> Vec<RangeDecoration> {
        self.state
            .read_with(cx, |state, _| {
                state
                    .extras
                    .range_decorations
                    .get(self.id)
                    .unwrap_or_default()
                    .to_vec()
            })
            .unwrap_or_default()
    }

    /// Read tracked UTF-8 byte ranges in insertion order.
    pub fn get_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.state
            .read_with(cx, |state, _| {
                state
                    .extras
                    .range_decorations
                    .get(self.id)
                    .unwrap_or_default()
                    .iter()
                    .map(|decoration| decoration.range.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// An independently managed collection of [`GutterDecoration`] values.
///
/// Each clone refers to the same collection. Dropping a handle does not clear it.
/// Call [`Self::clear`] to empty it or [`Self::dispose`] to release it. Calls after
/// disposal or after the editor is dropped do nothing.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct GutterDecorationCollection {
    state: WeakEntity<InputBaseState<EditorMode>>,
    id: DecorationCollectionId,
}

/// A handle that addresses no editor, so every operation on it does nothing. It
/// can stand in for a collection until the editor that owns one exists.
impl Default for GutterDecorationCollection {
    fn default() -> Self {
        Self {
            state: WeakEntity::new_invalid(),
            id: DecorationCollectionId(0),
        }
    }
}

impl GutterDecorationCollection {
    /// Replace this collection's decorations and clip ranges to UTF-8 boundaries.
    pub fn set(&self, decorations: Vec<GutterDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state.extras.gutter_decorations.set(self.id, decorations) {
                cx.notify();
            }
        });
    }

    /// Add decorations to this collection in paint order.
    pub fn append(&self, decorations: Vec<GutterDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state.extras.gutter_decorations.append(self.id, decorations) {
                cx.notify();
            }
        });
    }

    /// Empty this collection and keep its handles usable. The gutter keeps its strip.
    pub fn clear(&self, cx: &mut App) {
        self.set(Vec::new(), cx);
    }

    /// Release this collection. Its cloned handles stop working. The gutter drops
    /// its strip after the last gutter collection is released.
    pub fn dispose(&self, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            if state.extras.gutter_decorations.remove(self.id) {
                cx.notify();
            }
        });
    }

    /// Return tracked UTF-8 byte ranges in insertion order.
    pub fn get_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.state
            .read_with(cx, |state, _| {
                state
                    .extras
                    .gutter_decorations
                    .get(self.id)
                    .unwrap_or_default()
                    .iter()
                    .map(|decoration| decoration.range.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// An independently managed collection of [`OverviewRulerDecoration`] values.
///
/// Each clone refers to the same collection. Dropping a handle does not clear it.
/// Call [`Self::clear`] to empty it or [`Self::dispose`] to release it. Calls after
/// disposal or after the editor is dropped do nothing.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct OverviewRulerDecorationCollection {
    state: WeakEntity<InputBaseState<EditorMode>>,
    id: DecorationCollectionId,
}

/// A handle that addresses no editor, so every operation on it does nothing. It
/// can stand in for a collection until the editor that owns one exists.
impl Default for OverviewRulerDecorationCollection {
    fn default() -> Self {
        Self {
            state: WeakEntity::new_invalid(),
            id: DecorationCollectionId(0),
        }
    }
}

impl OverviewRulerDecorationCollection {
    /// Replace this collection's decorations and clip ranges to UTF-8 boundaries.
    pub fn set(&self, decorations: Vec<OverviewRulerDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state
                .extras
                .overview_ruler_decorations
                .set(self.id, decorations)
            {
                cx.notify();
            }
        });
    }

    /// Add decorations to this collection in paint order.
    pub fn append(&self, decorations: Vec<OverviewRulerDecoration>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            let decorations = normalize(&state.text, decorations);
            if state
                .extras
                .overview_ruler_decorations
                .append(self.id, decorations)
            {
                cx.notify();
            }
        });
    }

    /// Empty this collection and keep its handles usable.
    pub fn clear(&self, cx: &mut App) {
        self.set(Vec::new(), cx);
    }

    /// Release this collection. Its cloned handles stop working.
    pub fn dispose(&self, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            if state.extras.overview_ruler_decorations.remove(self.id) {
                cx.notify();
            }
        });
    }

    /// Return tracked UTF-8 byte ranges in insertion order.
    pub fn get_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.state
            .read_with(cx, |state, _| {
                state
                    .extras
                    .overview_ruler_decorations
                    .get(self.id)
                    .unwrap_or_default()
                    .iter()
                    .map(|decoration| decoration.range.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Both text styles and geometric decorations share normalization and edit affinity.
pub(crate) trait TrackedDecoration {
    /// Whether an empty range is a decoration of its own, a line boundary, rather
    /// than nothing. Such a range survives the edits that empty it and stays before
    /// text inserted at its offset.
    const KEEPS_EMPTY: bool = false;

    fn range(&self) -> &Range<usize>;
    fn range_mut(&mut self) -> &mut Range<usize>;
}

impl TrackedDecoration for TextDecoration {
    fn range(&self) -> &Range<usize> {
        &self.range
    }
    fn range_mut(&mut self) -> &mut Range<usize> {
        &mut self.range
    }
}

impl TrackedDecoration for RangeDecoration {
    fn range(&self) -> &Range<usize> {
        &self.range
    }
    fn range_mut(&mut self) -> &mut Range<usize> {
        &mut self.range
    }
}

impl TrackedDecoration for GutterDecoration {
    const KEEPS_EMPTY: bool = true;

    fn range(&self) -> &Range<usize> {
        &self.range
    }
    fn range_mut(&mut self) -> &mut Range<usize> {
        &mut self.range
    }
}

impl TrackedDecoration for OverviewRulerDecoration {
    const KEEPS_EMPTY: bool = true;

    fn range(&self) -> &Range<usize> {
        &self.range
    }
    fn range_mut(&mut self) -> &mut Range<usize> {
        &mut self.range
    }
}

/// A balanced interval index over stable insertion-order entries. Each midpoint
/// stores the maximum end of its subtree, so one document-spanning decoration
/// does not force a scan of every preceding decoration on each frame.
struct DecorationIndex {
    indices: Vec<usize>,
    max_ends: Vec<usize>,
}

impl DecorationIndex {
    fn new<T: TrackedDecoration>(decorations: &[T]) -> Self {
        let mut indices: Vec<_> = (0..decorations.len()).collect();
        indices.sort_unstable_by_key(|&ix| (decorations[ix].range().start, ix));
        let mut index = Self {
            max_ends: vec![0; indices.len()],
            indices,
        };
        index.build(decorations, 0..decorations.len());
        index
    }

    fn build<T: TrackedDecoration>(&mut self, decorations: &[T], span: Range<usize>) -> usize {
        if span.is_empty() {
            return 0;
        }
        let mid = span.start + span.len() / 2;
        let end = decorations[self.indices[mid]]
            .range()
            .end
            .max(self.build(decorations, span.start..mid))
            .max(self.build(decorations, mid + 1..span.end));
        self.max_ends[mid] = end;
        end
    }

    // Returns the number of visited nodes, allowing deterministic complexity tests.
    fn query<T: TrackedDecoration>(
        &self,
        decorations: &[T],
        span: Range<usize>,
        range: &Range<usize>,
        matches: &mut Vec<usize>,
    ) -> usize {
        if span.is_empty() || range.is_empty() {
            return 0;
        }
        // An empty decoration that is kept, a line boundary, touches the range
        // when it lies inside it, including at its start.
        let touches = |end: usize, empty: bool| {
            end > range.start || (T::KEEPS_EMPTY && empty && end == range.start)
        };
        let mid = span.start + span.len() / 2;
        if !touches(self.max_ends[mid], true) {
            return 1;
        }
        let mut visited = 1 + self.query(decorations, span.start..mid, range, matches);
        let ix = self.indices[mid];
        let candidate = decorations[ix].range();
        if candidate.start < range.end {
            if touches(candidate.end, candidate.is_empty()) {
                matches.push(ix);
            }
            visited += self.query(decorations, mid + 1..span.end, range, matches);
        }
        visited
    }
}

struct DecorationEntries<T> {
    decorations: Vec<T>,
    index: DecorationIndex,
}

impl<T: TrackedDecoration> DecorationEntries<T> {
    fn new(decorations: Vec<T>) -> Self {
        let index = DecorationIndex::new(&decorations);
        Self { decorations, index }
    }

    fn reindex(&mut self) {
        self.index = DecorationIndex::new(&self.decorations);
    }
}

pub(crate) struct DecorationCollections<T = TextDecoration> {
    entries: BTreeMap<DecorationCollectionId, DecorationEntries<T>>,
    next_id: usize,
    /// Changes whenever an owner creates, replaces, extends, clears or releases a
    /// collection, so painting can keep work derived from them until then.
    revision: u64,
}

impl<T> Default for DecorationCollections<T> {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            next_id: 0,
            revision: 0,
        }
    }
}

impl<T: TrackedDecoration> DecorationCollections<T> {
    fn create(&mut self, decorations: Vec<T>) -> DecorationCollectionId {
        let id = DecorationCollectionId(self.next_id);
        self.next_id += 1;
        self.entries.insert(id, DecorationEntries::new(decorations));
        self.revision += 1;
        id
    }

    fn set(&mut self, id: DecorationCollectionId, decorations: Vec<T>) -> bool {
        let Some(current) = self.entries.get_mut(&id) else {
            return false;
        };
        *current = DecorationEntries::new(decorations);
        self.revision += 1;
        true
    }

    fn append(&mut self, id: DecorationCollectionId, decorations: Vec<T>) -> bool {
        let Some(current) = self.entries.get_mut(&id) else {
            return false;
        };
        current.decorations.extend(decorations);
        current.reindex();
        self.revision += 1;
        true
    }

    /// Triad: give `id` the decorations `decorations`. Only the span that differs from
    /// the current ones goes through `normalize`. Returns whether anything changed.
    fn reconcile(
        &mut self,
        id: DecorationCollectionId,
        mut decorations: Vec<T>,
        normalize: impl FnOnce(Vec<T>) -> Vec<T>,
    ) -> bool
    where
        T: PartialEq,
    {
        let Some(current) = self.entries.get_mut(&id) else {
            return false;
        };
        let old = &current.decorations;
        let start = old
            .iter()
            .zip(&decorations)
            .take_while(|(old, new)| old == new)
            .count();
        let end = old[start..]
            .iter()
            .rev()
            .zip(decorations[start..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        if start + end == old.len() && old.len() == decorations.len() {
            return false;
        }
        let replaced = start..old.len() - end;
        decorations.truncate(decorations.len() - end);
        let changed = normalize(decorations.split_off(start));
        current.decorations.splice(replaced, changed);
        current.reindex();
        self.revision += 1;
        true
    }

    fn remove(&mut self, id: DecorationCollectionId) -> bool {
        let removed = self.entries.remove(&id).is_some();
        self.revision += u64::from(removed);
        removed
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    fn get(&self, id: DecorationCollectionId) -> Option<&[T]> {
        self.entries
            .get(&id)
            .map(|entry| entry.decorations.as_slice())
    }

    pub(super) fn adjust_for_edit(&mut self, edited_range: &Range<usize>, inserted_len: usize) {
        self.adjust_for_edits(&[(edited_range.clone(), inserted_len)]);
    }

    pub(super) fn adjust_for_edits(&mut self, edits: &[(Range<usize>, usize)]) {
        if edits.is_empty() {
            return;
        }
        let first_start = edits[0].0.start;
        let prefix = if edits.len() > 1 {
            Some(prefix_deltas(edits))
        } else {
            None
        };
        for entry in self.entries.values_mut() {
            let len = entry.decorations.len();
            if len == 0 || entry.index.max_ends[len / 2] <= first_start {
                continue;
            }
            let mut remap = Vec::with_capacity(len);
            let mut retained = 0;
            entry.decorations.retain_mut(|decoration| {
                let range = decoration.range();
                *decoration.range_mut() = if let Some(prefix) = &prefix {
                    if T::KEEPS_EMPTY && range.is_empty() {
                        let offset = adjust_point_for_edits(range.start, edits, prefix);
                        offset..offset
                    } else {
                        adjust_range_for_edits(range, edits, prefix)
                    }
                } else {
                    let (edited_range, inserted_len) = &edits[0];
                    if T::KEEPS_EMPTY && range.is_empty() {
                        let offset =
                            adjust_point_for_edit(range.start, edited_range, *inserted_len);
                        offset..offset
                    } else {
                        adjust_range_for_edit(range, edited_range, *inserted_len)
                    }
                };
                let keep = T::KEEPS_EMPTY || !decoration.range().is_empty();
                remap.push(if keep { retained } else { usize::MAX });
                retained += usize::from(keep);
                keep
            });
            // Remap removed entries and restore start ordering when empty and
            // non-empty ranges at the same offset move with different affinity.
            entry.index.indices.retain_mut(|ix| {
                *ix = remap[*ix];
                *ix != usize::MAX
            });
            if !entry
                .index
                .indices
                .is_sorted_by_key(|&ix| (entry.decorations[ix].range().start, ix))
            {
                entry
                    .index
                    .indices
                    .sort_unstable_by_key(|&ix| (entry.decorations[ix].range().start, ix));
            }
            entry.index.max_ends.resize(retained, 0);
            entry.index.build(&entry.decorations, 0..retained);
        }
    }

    pub(super) fn clear(&mut self) {
        for entry in self.entries.values_mut() {
            *entry = DecorationEntries::new(Vec::new());
        }
        self.revision += 1;
    }

    /// Whether any collection exists, even an empty one.
    pub(super) fn has_collections(&self) -> bool {
        !self.entries.is_empty()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &[T]> {
        self.entries
            .values()
            .map(|entry| entry.decorations.as_slice())
    }

    /// Query visible buffer spans (not the intervening folded-away text).
    /// Rebuilds happen on mutations, never in layout/paint. Preserve owner/item
    /// order after deduplicating ranges crossing multiple visible lines.
    pub(super) fn intersecting(&self, ranges: &[Range<usize>]) -> Vec<&T> {
        let mut result = Vec::new();
        for entry in self.entries.values() {
            let mut matches = Vec::new();
            for range in ranges {
                entry.index.query(
                    &entry.decorations,
                    0..entry.decorations.len(),
                    range,
                    &mut matches,
                );
            }
            matches.sort_unstable();
            matches.dedup();
            result.extend(matches.into_iter().map(|ix| &entry.decorations[ix]));
        }
        result
    }
}

pub(super) fn adjust_range_for_edit(
    range: &Range<usize>,
    edited_range: &Range<usize>,
    inserted_len: usize,
) -> Range<usize> {
    let removed_len = edited_range.end.saturating_sub(edited_range.start);
    let shift = |offset: usize| {
        if inserted_len >= removed_len {
            offset.saturating_add(inserted_len - removed_len)
        } else {
            offset.saturating_sub(removed_len - inserted_len)
        }
    };

    if edited_range.is_empty() {
        let start = if range.start < edited_range.start {
            range.start
        } else {
            shift(range.start)
        };
        let end = if range.end <= edited_range.start {
            range.end
        } else {
            shift(range.end)
        };
        return start..end;
    }

    let inserted_end = edited_range.start + inserted_len;
    let start = if range.start <= edited_range.start {
        range.start
    } else if range.start >= edited_range.end {
        shift(range.start)
    } else {
        edited_range.start
    };
    let end = if range.end <= edited_range.start {
        range.end
    } else if range.end >= edited_range.end {
        shift(range.end)
    } else {
        inserted_end
    };
    start..end
}

/// Prefix byte deltas for a sorted, disjoint sequence of `(pre_edit_range, inserted_len)` edits.
/// `deltas[i]` is the cumulative byte shift of all edits `0..i`.
pub(crate) fn prefix_deltas(edits: &[(Range<usize>, usize)]) -> Vec<isize> {
    let mut deltas = Vec::with_capacity(edits.len() + 1);
    let mut acc: isize = 0;
    deltas.push(0);
    for (range, inserted_len) in edits {
        acc += *inserted_len as isize - range.len() as isize;
        deltas.push(acc);
    }
    deltas
}

/// Adjust `range` across a sorted, disjoint batch of `(pre_edit_range, inserted_len)` edits
/// in `O(log K)` time, matching sequential application of [`adjust_range_for_edit`].
pub(crate) fn adjust_range_for_edits(
    range: &Range<usize>,
    edits: &[(Range<usize>, usize)],
    prefix_deltas: &[isize],
) -> Range<usize> {
    let mut start_ix = edits
        .partition_point(|(r, _)| r.end < range.start || (!r.is_empty() && r.end == range.start));
    while start_ix < edits.len()
        && edits[start_ix].0.is_empty()
        && edits[start_ix].0.start == range.start
    {
        start_ix += 1;
    }
    let start = if let Some((r, _)) = edits.get(start_ix)
        && r.start < range.start
    {
        r.start.saturating_add_signed(prefix_deltas[start_ix])
    } else {
        range.start.saturating_add_signed(prefix_deltas[start_ix])
    };

    let end_ix =
        edits.partition_point(|(r, _)| r.end < range.end || (!r.is_empty() && r.end == range.end));
    let end = if let Some((r, inserted_len)) = edits.get(end_ix)
        && r.start < range.end
    {
        (r.start + *inserted_len).saturating_add_signed(prefix_deltas[end_ix])
    } else {
        range.end.saturating_add_signed(prefix_deltas[end_ix])
    };

    start..end
}

/// Adjust a point offset across a sorted, disjoint batch of `(pre_edit_range, inserted_len)` edits
/// in `O(log K)` time, matching sequential application of [`adjust_point_for_edit`].
fn adjust_point_for_edits(
    offset: usize,
    edits: &[(Range<usize>, usize)],
    prefix_deltas: &[isize],
) -> usize {
    let ix = edits.partition_point(|(r, _)| r.end < offset || (!r.is_empty() && r.end == offset));
    if let Some((r, _)) = edits.get(ix)
        && r.start < offset
    {
        r.start.saturating_add_signed(prefix_deltas[ix])
    } else {
        offset.saturating_add_signed(prefix_deltas[ix])
    }
}

/// A point stays before text inserted at its offset, and a replacement that covers
/// it moves it to where the replacement starts.
fn adjust_point_for_edit(offset: usize, edited_range: &Range<usize>, inserted_len: usize) -> usize {
    if offset <= edited_range.start {
        offset
    } else if offset >= edited_range.end {
        (offset + inserted_len).saturating_sub(edited_range.len())
    } else {
        edited_range.start
    }
}

fn normalize<T: TrackedDecoration>(text: &Rope, decorations: Vec<T>) -> Vec<T> {
    decorations
        .into_iter()
        .filter_map(|mut decoration| {
            let range = decoration.range();
            // Reject reversed ranges before clipping, which could otherwise turn a
            // reversed pair within a multibyte character into a nonempty range, and
            // ranges past the end, which clipping would otherwise turn into a
            // boundary at the end of the document.
            if range.start > range.end
                || range.start > text.len()
                || (range.is_empty() && !T::KEEPS_EMPTY)
            {
                return None;
            }
            let start = text.clip_offset(range.start, Bias::Left);
            let range = if range.is_empty() {
                start..start
            } else {
                start..text.clip_offset(range.end, Bias::Right)
            };
            if range.is_empty() && !T::KEEPS_EMPTY {
                return None;
            }
            *decoration.range_mut() = range;
            Some(decoration)
        })
        .collect()
}

impl TextareaExtras {
    pub(crate) fn adjust_for_edit(&mut self, edited_range: &Range<usize>, inserted_len: usize) {
        self.decorations.retain_mut(|decoration| {
            decoration.range = adjust_range_for_edit(&decoration.range, edited_range, inserted_len);
            !decoration.range.is_empty()
        });
    }

    pub(crate) fn adjust_for_edits(&mut self, edits: &[(Range<usize>, usize)]) {
        if edits.is_empty() || self.decorations.is_empty() {
            return;
        }
        if edits.len() == 1 {
            self.adjust_for_edit(&edits[0].0, edits[0].1);
            return;
        }
        let prefix = prefix_deltas(edits);
        self.decorations.retain_mut(|decoration| {
            decoration.range = adjust_range_for_edits(&decoration.range, edits, &prefix);
            !decoration.range.is_empty()
        });
    }
}

/// The one layer of decorations a textarea and a single-line input share.
impl<M: InputModeKind<Extras = TextareaExtras>> InputBaseState<M> {
    /// Replace the input's text decorations, as UTF-8 byte ranges into
    /// [`Self::value`]. Ranges follow later edits like an editor's decoration
    /// collections, and one whose text is deleted is dropped. A masked input
    /// draws none.
    pub fn set_decorations(&mut self, decorations: Vec<TextDecoration>, cx: &mut Context<Self>) {
        let decorations = normalize(&self.text, decorations);
        if self.extras.decorations != decorations {
            self.extras.decorations = decorations;
            self.extras.revision = self.extras.revision.wrapping_add(1);
            cx.notify();
        }
    }
    /// The input's text decorations, as last set and moved by edits since.
    pub fn decorations(&self) -> &[TextDecoration] {
        &self.extras.decorations
    }
}

impl InputBaseState<EditorMode> {
    /// Create an independently owned collection of geometric range decorations.
    ///
    /// Ranges use UTF-8 byte offsets and the same tracking as text decorations:
    /// insertion at either edge does not expand the range, insertion inside does,
    /// replacement clips overlapping anchors, and deletion removes empty ranges.
    /// Undo, redo, whole-document replacement and formatting apply these same edit
    /// transforms; decorations themselves are not undo history, so deleted ranges
    /// are not resurrected by undo. Folding changes projection, not stored ranges.
    ///
    /// Fills paint behind frames; within each style, later collections/items paint
    /// over earlier ones. Neither affects text layout, hit testing or focus. The
    /// default color is the editor foreground (12% opacity for fills).
    /// Collections live until explicitly disposed or the editor is dropped.
    pub fn create_range_decorations_collection(
        &mut self,
        decorations: Vec<RangeDecoration>,
        cx: &mut Context<Self>,
    ) -> RangeDecorationCollection {
        let id = self
            .extras
            .range_decorations
            .create(normalize(&self.text, decorations));
        cx.notify();
        RangeDecorationCollection {
            state: cx.entity().downgrade(),
            id,
        }
    }

    /// Create an independently managed collection of text decorations.
    ///
    /// This follows Monaco's
    /// [`createDecorationsCollection`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.ICodeEditor.html#createDecorationsCollection)
    /// ownership model. Ranges use UTF-8 byte offsets into [`Self::value`].
    ///
    /// Decoration ranges follow text edits and do not need to be set again
    /// after each change. Insertions at a range boundary do not expand the
    /// range, matching Monaco's
    /// [`NeverGrowsWhenTypingAtEdges`](https://microsoft.github.io/monaco-editor/typedoc/enums/editor_editor_api.editor.TrackedRangeStickiness.html#NeverGrowsWhenTypingAtEdges)
    /// behavior. Decorations are not rendered while the input is masked.
    /// Collections live until their [`InputBaseState`] is dropped.
    ///
    /// Collections are layered in insertion order; the first collection wins
    /// when overlapping decorations set the same [`HighlightStyle`] property.
    /// Callers should avoid conflicting overlaps within one collection.
    pub fn create_decorations_collection(
        &mut self,
        decorations: Vec<TextDecoration>,
        cx: &mut Context<Self>,
    ) -> TextDecorationCollection {
        let decorations = normalize(&self.text, decorations);
        let id = self.extras.decorations.create(decorations);
        cx.notify();
        TextDecorationCollection {
            state: cx.entity().downgrade(),
            id,
        }
    }

    /// Create a collection of gutter marks, such as added, modified, and deleted
    /// lines in a version-control diff.
    ///
    /// Marks draw in a strip before the line numbers. The strip stays reserved while
    /// any gutter collection exists, including an empty collection, so the text does
    /// not shift when marks change. Release every collection to drop the strip. Its
    /// width is [`Self::gutter_decorations_width`].
    ///
    /// Ranges track edits as [range decorations](Self::create_range_decorations_collection)
    /// do, but empty ranges are kept. They stay before text inserted at their offset,
    /// and a range that an edit empties becomes a boundary. A mark whose range starts
    /// inside a fold draws a bar on the fold's row, using its
    /// [folded color](GutterDecoration::with_folded_color), and marks the lines of the
    /// range after the fold as usual. Later collections and
    /// items draw over earlier ones. After you recompute the decorations, call
    /// [`set`](GutterDecorationCollection::set) with the whole collection. Tracking
    /// keeps marks on their lines between updates.
    pub fn create_gutter_decorations_collection(
        &mut self,
        decorations: Vec<GutterDecoration>,
        cx: &mut Context<Self>,
    ) -> GutterDecorationCollection {
        let id = self
            .extras
            .gutter_decorations
            .create(normalize(&self.text, decorations));
        cx.notify();
        GutterDecorationCollection {
            state: cx.entity().downgrade(),
            id,
        }
    }

    /// Create a collection of marks on the vertical scrollbar track, Monaco's
    /// overview ruler.
    ///
    /// Each mark uses its [lane](OverviewRulerLane) at the rows' share of the content
    /// height. It is at least 6 px tall. Touching marks with the same color merge.
    /// Marks draw under Base's scrollbar or one supplied with
    /// [`Self::set_scrollbar_renderer`], so they remain visible while the thumb fades.
    /// Ranges track edits as [gutter decorations](Self::create_gutter_decorations_collection)
    /// do.
    pub fn create_overview_ruler_decorations_collection(
        &mut self,
        decorations: Vec<OverviewRulerDecoration>,
        cx: &mut Context<Self>,
    ) -> OverviewRulerDecorationCollection {
        let id = self
            .extras
            .overview_ruler_decorations
            .create(normalize(&self.text, decorations));
        cx.notify();
        OverviewRulerDecorationCollection {
            state: cx.entity().downgrade(),
            id,
        }
    }

    /// Set the width of the strip that [gutter decorations](Self::create_gutter_decorations_collection)
    /// draw in. The default is 3 px.
    pub fn gutter_decorations_width(mut self, width: Pixels) -> Self {
        self.extras.gutter_decorations_width = width;
        self
    }

    /// Set the width of the strip that gutter decorations draw in.
    pub fn set_gutter_decorations_width(&mut self, width: Pixels, cx: &mut Context<Self>) {
        if self.extras.gutter_decorations_width != width {
            self.extras.gutter_decorations_width = width;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn textarea_decorations_follow_edits_and_render(cx: &mut gpui::TestAppContext) {
        use crate::input::InputExtras as _;

        cx.update(crate::init);
        let (state, cx) = cx.add_window_view(|window, cx| {
            crate::input::TextareaState::new(window, cx).default_value("héllo world")
        });
        let bold = HighlightStyle {
            font_weight: Some(gpui::FontWeight::BOLD),
            ..Default::default()
        };
        let ranges = |cx: &mut gpui::VisualTestContext| {
            state.read_with(cx, |state, _| {
                state
                    .decorations()
                    .iter()
                    .map(|decoration| decoration.range.clone())
                    .collect::<Vec<_>>()
            })
        };
        state.update(cx, |state, cx| {
            state.set_decorations(
                vec![
                    TextDecoration::new(2..4, bold),
                    TextDecoration::new(7..12, bold),
                    TextDecoration::new(100..200, bold),
                ],
                cx,
            );
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(ranges(cx), vec![1..4, 7..12]);

        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.insert("ab", window, cx);
                state.set_selected_range(5..5, cx);
                state.insert("x", window, cx);
                state.set_selected_range(9..14, cx);
                state.replace("", window, cx);
            })
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(state.read_with(cx, |state, _| state.value()), "abhéxllod");
        assert_eq!(ranges(cx), vec![3..7, 9..10]);

        cx.update(|window, cx| {
            state.update(cx, |state, cx| state.set_value("", window, cx));
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(ranges(cx).is_empty());
        state.read_with(cx, |state, _| {
            assert!(state.extras.decoration_layers().is_empty())
        });
    }

    #[gpui::test]
    fn input_decorations_follow_edits_and_render(cx: &mut gpui::TestAppContext) {
        use crate::input::InputExtras as _;

        cx.update(crate::init);
        let (state, cx) = cx.add_window_view(|window, cx| {
            crate::input::InputState::new(window, cx).default_value("héllo world")
        });
        let red = HighlightStyle {
            color: Some(gpui::red()),
            ..Default::default()
        };
        let wavy = HighlightStyle {
            underline: Some(gpui::UnderlineStyle {
                thickness: gpui::px(1.),
                color: Some(gpui::red()),
                wavy: true,
            }),
            ..Default::default()
        };
        let ranges = |cx: &mut gpui::VisualTestContext| {
            state.read_with(cx, |state, _| {
                state
                    .decorations()
                    .iter()
                    .map(|decoration| decoration.range.clone())
                    .collect::<Vec<_>>()
            })
        };
        state.update(cx, |state, cx| {
            state.set_decorations(
                vec![
                    TextDecoration::new(2..4, red),
                    TextDecoration::new(7..12, wavy),
                    TextDecoration::new(100..200, red),
                ],
                cx,
            );
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(ranges(cx), vec![1..4, 7..12]);

        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.insert("ab", window, cx);
                state.set_selected_range(5..5, cx);
                state.insert("x", window, cx);
                state.set_selected_range(9..14, cx);
                state.replace("", window, cx);
            })
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(state.read_with(cx, |state, _| state.value()), "abhéxllod");
        assert_eq!(ranges(cx), vec![3..7, 9..10]);

        cx.update(|window, cx| {
            state.update(cx, |state, cx| state.set_value("", window, cx));
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(ranges(cx).is_empty());
        state.read_with(cx, |state, _| {
            assert!(state.extras.decoration_layers().is_empty())
        });
    }

    #[test]
    fn geometric_collections_share_utf8_normalization_and_edit_affinity() {
        let mut collections = DecorationCollections::<RangeDecoration>::default();
        let text = Rope::from("héllo world");
        let first = collections.create(normalize(
            &text,
            vec![
                RangeDecoration::new(2..4),
                RangeDecoration::new(2..1),
                RangeDecoration::new(100..200),
            ],
        ));
        let second = collections.create(normalize(&text, vec![RangeDecoration::new(7..12)]));
        assert_eq!(collections.get(first).unwrap()[0].range(), &(1..4));
        assert_eq!(collections.get(first).unwrap().len(), 1);
        collections.adjust_for_edit(&(1..1), 2);
        assert_eq!(collections.get(first).unwrap()[0].range(), &(3..6));
        collections.adjust_for_edit(&(6..6), 1);
        assert_eq!(collections.get(first).unwrap()[0].range(), &(3..6));
        collections.adjust_for_edit(&(4..4), 2);
        assert_eq!(collections.get(first).unwrap()[0].range(), &(3..8));
        collections.adjust_for_edit(&(3..8), 0);
        assert!(collections.get(first).unwrap().is_empty());
        assert!(!collections.get(second).unwrap().is_empty());
        collections.entries.remove(&first);
        let third = collections.create(vec![]);
        assert_ne!(third, first);
        assert!(!collections.set(first, vec![RangeDecoration::new(0..1)]));
        assert!(collections.get(second).is_some());
    }

    #[test]
    fn gutter_collections_keep_empty_ranges_as_line_boundaries() {
        let mut collections = DecorationCollections::<GutterDecoration>::default();
        let text = Rope::from("one\ntwo\nthree");
        let id = collections.create(normalize(
            &text,
            vec![
                GutterDecoration::new(4..4),
                GutterDecoration::new(8..13),
                GutterDecoration::new(9..8),
                GutterDecoration::new(100..100),
                GutterDecoration::new(100..200),
                GutterDecoration::new(13..13),
            ],
        ));
        let ranges = |collections: &DecorationCollections<GutterDecoration>| {
            collections
                .get(id)
                .unwrap()
                .iter()
                .map(|decoration| decoration.range().clone())
                .collect::<Vec<_>>()
        };
        // Reversed ranges and ranges past the end are dropped; a boundary at the
        // end of the document is kept.
        assert_eq!(ranges(&collections), vec![4..4, 8..13, 13..13]);
        // Text typed at a boundary goes after it.
        collections.adjust_for_edit(&(4..4), 2);
        assert_eq!(ranges(&collections), vec![4..4, 10..15, 15..15]);
        // Deleting the lines a bar covers leaves a boundary where they were.
        collections.adjust_for_edit(&(10..15), 0);
        assert_eq!(ranges(&collections), vec![4..4, 10..10, 10..10]);
        // A replacement covering a boundary moves it to the replacement's start.
        collections.adjust_for_edit(&(2..6), 1);
        assert_eq!(ranges(&collections), vec![2..2, 7..7, 7..7]);
    }

    #[test]
    fn gutter_queries_find_boundaries_inside_the_span() {
        let mut collections = DecorationCollections::<GutterDecoration>::default();
        collections.create(vec![
            GutterDecoration::new(4..4),
            GutterDecoration::new(8..13),
            GutterDecoration::new(13..13),
            GutterDecoration::new(20..20),
        ]);
        let ranges = |query: Range<usize>| {
            collections
                .intersecting(&[query])
                .iter()
                .map(|decoration| decoration.range().clone())
                .collect::<Vec<_>>()
        };
        // A boundary at the span's start is inside it; one at its end is not.
        assert_eq!(ranges(4..13), vec![4..4, 8..13]);
        assert_eq!(ranges(13..21), vec![13..13, 20..20]);
        assert_eq!(ranges(5..8), Vec::<Range<usize>>::new());
    }

    #[test]
    fn gutter_query_keeps_index_order_after_inserting_at_mixed_ranges() {
        let mut collections = DecorationCollections::<GutterDecoration>::default();
        collections.create(vec![
            GutterDecoration::new(4..8),
            GutterDecoration::new(4..8),
            GutterDecoration::new(4..4),
        ]);
        collections.adjust_for_edit(&(4..4), 1);
        let ranges: Vec<_> = collections
            .intersecting(&[4..5])
            .into_iter()
            .map(|decoration| decoration.range().clone())
            .collect();
        assert_eq!(ranges, vec![4..4]);
    }

    #[test]
    fn visible_query_preserves_layers_and_skips_folded_spans() {
        let mut collections = DecorationCollections::<RangeDecoration>::default();
        let first = collections.create(vec![
            RangeDecoration::new(90..100),
            RangeDecoration::new(0..100),
            RangeDecoration::new(40..50), // hidden in a fold
            RangeDecoration::new(0..5),
        ]);
        collections.create(vec![RangeDecoration::new(2..4)]);
        let ranges = |collections: &DecorationCollections<RangeDecoration>| {
            collections
                .intersecting(&[0..5, 90..100])
                .iter()
                .map(|d| d.range().clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ranges(&collections), vec![90..100, 0..100, 0..5, 2..4]);
        collections.adjust_for_edit(&(0..0), 1);
        assert_eq!(ranges(&collections), vec![91..101, 1..101, 1..6, 3..5]);
        collections.set(first, vec![RangeDecoration::new(50..60)]);
        assert_eq!(ranges(&collections), vec![3..5]);
    }

    #[test]
    fn interval_index_culls_large_collections_even_with_a_spanning_range() {
        let mut decorations: Vec<_> = (0..100_000)
            .map(|ix| RangeDecoration::new(ix * 10..ix * 10 + 5))
            .collect();
        decorations.push(RangeDecoration::new(0..1_000_000));
        let index = DecorationIndex::new(&decorations);
        for query in [
            0..1,
            500_000..500_020,
            999_990..1_000_001,
            1_000_000..1_000_010,
        ] {
            let mut matches = Vec::new();
            let visited = index.query(&decorations, 0..decorations.len(), &query, &mut matches);
            matches.sort_unstable();
            let expected: Vec<_> = decorations
                .iter()
                .enumerate()
                .filter_map(|(ix, d)| {
                    (d.range.start < query.end && d.range.end > query.start).then_some(ix)
                })
                .collect();
            assert_eq!(matches, expected);
            assert!(visited < 100, "visited {visited} nodes for {query:?}");
        }
    }

    #[test]
    fn interval_index_matches_linear_reference_for_overlaps_and_mutations() {
        let mut collections = DecorationCollections::<RangeDecoration>::default();
        let id = collections.create(
            (0..512)
                .map(|ix| {
                    let start = (ix * 37) % 997;
                    RangeDecoration::new(start..start + ix % 61 + 1)
                })
                .collect(),
        );
        for edit in [0..0, 300..450, 900..1100] {
            collections.adjust_for_edit(&edit, 3);
            for start in (0..1100).step_by(13) {
                let query = start..start + 17;
                let expected: Vec<_> = collections
                    .get(id)
                    .unwrap()
                    .iter()
                    .filter(|d| d.range.start < query.end && d.range.end > query.start)
                    .map(|d| d.range.clone())
                    .collect();
                let actual: Vec<_> = collections
                    .intersecting(&[query])
                    .iter()
                    .map(|d| d.range.clone())
                    .collect();
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn collections_are_independent_and_ranges_are_clipped() {
        let text = Rope::from("héllo");
        let first_style = HighlightStyle {
            font_weight: Some(gpui::FontWeight::BOLD),
            ..Default::default()
        };
        let second_style = HighlightStyle {
            background_color: Some(gpui::red()),
            ..Default::default()
        };
        let mut collections = DecorationCollections::default();

        let first = collections.create(normalize(
            &text,
            vec![TextDecoration::new(2..4, first_style)],
        ));
        let second = collections.create(normalize(
            &text,
            vec![TextDecoration::new(5..100, second_style)],
        ));

        assert_ne!(first, second);
        assert_eq!(
            collections.get(first),
            Some(&[TextDecoration::new(1..4, first_style)][..])
        );
        assert_eq!(
            collections.get(second),
            Some(&[TextDecoration::new(5..6, second_style)][..])
        );

        assert!(collections.append(first, vec![TextDecoration::new(4..5, second_style)]));
        assert_eq!(
            collections.get(first),
            Some(
                &[
                    TextDecoration::new(1..4, first_style),
                    TextDecoration::new(4..5, second_style),
                ][..]
            )
        );

        assert!(collections.set(first, Vec::new()));
        assert_eq!(collections.get(first), Some(&[][..]));
        assert_eq!(
            collections.get(second),
            Some(&[TextDecoration::new(5..6, second_style)][..])
        );
    }

    #[test]
    fn decoration_ranges_follow_text_edits() {
        let style = HighlightStyle::default();
        let mut collections = DecorationCollections::default();
        let collection = collections.create(vec![TextDecoration::new(2..6, style)]);

        collections.adjust_for_edit(&(0..0), 2);
        assert_eq!(
            collections.get(collection),
            Some(&[TextDecoration::new(4..8, style)][..])
        );

        collections.adjust_for_edit(&(6..6), 2);
        assert_eq!(
            collections.get(collection),
            Some(&[TextDecoration::new(4..10, style)][..])
        );

        collections.adjust_for_edit(&(4..10), 3);
        assert_eq!(
            collections.get(collection),
            Some(&[TextDecoration::new(4..7, style)][..])
        );

        assert_eq!(adjust_range_for_edit(&(2..6), &(2..2), 2), 4..8);
        assert_eq!(adjust_range_for_edit(&(2..6), &(6..6), 2), 2..6);
        assert_eq!(adjust_range_for_edit(&(2..6), &(2..6), 3), 2..5);
    }
}
