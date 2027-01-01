// Triad: new file. The decorations that span the editor's width or sit in triad's
// gutter columns: full-line bands and their borders, hatching and notes on spacer
// rows, gutter marks in two columns, edge strips, line labels and the gutter's
// pointers. See PATCHES.md.
//
// Triad's columns sit between the fold icons and the next column out, and the
// edge strips and the outer mark column at the gutter's outer edge. `TextElement` reserves their widths,
// asks `layout` in prepaint and paints the result in two passes: under the text
// and over the gutter background.

use std::ops::Range;

use gpui::{
    AnyElement, App, Bounds, Corners, CursorStyle, ElementId, Half as _, Hitbox, HitboxBehavior, Hsla,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels, Point, SharedString,
    ShapedLine, Styled as _, TextAlign, TextRun, TextStyle, Window, fill, point, px, size,
};

use super::{
    InputBaseState, InputModeKind, RangeDecorationStyle, RopeExt as _, element::TextElement,
    layout::LastLayout,
};
use crate::input::{GutterMark, GutterMarkColumn, InputExtras as _, LineNumbers, SpacerNote};

/// The rem at which the columns have the widths below. In a window with a larger rem, the
/// columns grow in proportion.
const BASE_REM: Pixels = px(16.);

/// How many times wider than at [`BASE_REM`] the columns of an editor in `window` are.
pub(super) fn scale(window: &Window) -> f32 {
    window.rem_size() / BASE_REM
}

/// Opacity of the editor foreground for full-line bands without their own color.
pub(super) const DEFAULT_FILL_OPACITY: f32 = 0.12;
/// The hatching on spacer rows, in pixels.
const SPACER_STRIPE_WIDTH: f32 = 1.;
const SPACER_STRIPE_INTERVAL: f32 = 6.;
/// A spacer note's gap from the left of the text area.
pub(super) const SPACER_NOTE_INSET: Pixels = px(8.);
/// The height of the line along the top of a divided band.
const DIVIDER_HEIGHT: Pixels = px(1.);
/// The width of a spacer note's frame.
pub(super) const SPACER_NOTE_BORDER_WIDTH: Pixels = px(1.);
/// The gutter mark column: a label, then a strip beside the text.
pub(super) const GUTTER_MARK_LABEL_WIDTH: Pixels = px(12.);
pub(super) const GUTTER_MARK_STRIP_WIDTH: Pixels = px(3.);
pub(super) const GUTTER_MARK_WIDTH: Pixels = px(15.);
/// A badge's inset from the top and bottom of its row, and its corner radius,
/// as a char mark's badge takes them.
const GUTTER_BADGE_INSET: Pixels = px(1.);
const GUTTER_BADGE_RADIUS: Pixels = px(3.);
/// A badge's shift to the right, apart from the line numbers at its left.
const GUTTER_BADGE_SHIFT: Pixels = px(2.);
/// An edge strip at the gutter's outer edge, then a gap before the next column.
pub(super) const EDGE_STRIP_WIDTH: Pixels = px(3.);
pub(super) const EDGE_STRIP_RESERVE: Pixels = px(9.);
/// The outer mark column after the edge strip, in place of the strip's gap:
/// the mark 2 px in, so that it does not touch the strip. Triad's merge window
/// gives its pick targets the same width and inset.
const OUTER_MARK_RESERVE: Pixels = px(18.);
const OUTER_MARK_INSET: Pixels = px(2.);

/// Whether the gutter has the gutter mark column.
pub(super) fn gutter_marks_shown<M: InputModeKind>(state: &InputBaseState<M>) -> bool {
    state.gutter_marks && state.is_code_editor()
}

/// Whether the gutter has the outer mark column, before the line numbers.
pub(super) fn outer_marks_shown<M: InputModeKind>(state: &InputBaseState<M>) -> bool {
    state.outer_gutter_marks && state.is_code_editor() && state.mode.line_number()
}

/// Whether the gutter shows the marks of `column`.
fn column_shown<M: InputModeKind>(state: &InputBaseState<M>, column: GutterMarkColumn) -> bool {
    match column {
        GutterMarkColumn::Inner => gutter_marks_shown(state),
        GutterMarkColumn::Outer => outer_marks_shown(state),
    }
}

/// Whether the gutter reserves its outer edge for edge strips.
pub(super) fn edge_strips_shown<M: InputModeKind>(state: &InputBaseState<M>) -> bool {
    state.edge_strips && state.is_code_editor() && state.mode.line_number()
}

/// The width of the line label column.
fn line_labels_width<M: InputModeKind>(state: &InputBaseState<M>) -> Pixels {
    state
        .line_labels
        .as_ref()
        .filter(|_| state.is_code_editor())
        .map_or(px(0.), crate::input::LineLabels::width)
}

/// The width triad's columns take beside the fold icons: the line labels, then
/// the gutter marks.
pub(super) fn inner_width<M: InputModeKind>(state: &InputBaseState<M>, scale: f32) -> Pixels {
    let marks = if gutter_marks_shown(state) {
        GUTTER_MARK_WIDTH * scale
    } else {
        px(0.)
    };
    line_labels_width(state) + marks
}

/// The width the gutter keeps at its outer edge for edge strips and the outer
/// mark column.
pub(super) fn edge_width<M: InputModeKind>(state: &InputBaseState<M>, scale: f32) -> Pixels {
    let width = match (edge_strips_shown(state), outer_marks_shown(state)) {
        (false, false) => px(0.),
        (true, false) => EDGE_STRIP_RESERVE,
        (false, true) => OUTER_MARK_RESERVE,
        (true, true) => EDGE_STRIP_WIDTH + OUTER_MARK_RESERVE,
    };
    width * scale
}

/// The width of the line numbers in characters, when `numbers` sets it.
pub(super) fn line_number_len(numbers: Option<&LineNumbers>) -> Option<usize> {
    numbers.map(LineNumbers::width)
}

/// A line number's text from `numbers`, shaped as the default renderer shapes a number.
pub(super) fn shape_line_number(
    numbers: &LineNumbers,
    buffer_line: usize,
    style: &TextStyle,
    window: &Window,
) -> ShapedLine {
    let label = numbers.label(buffer_line);
    shape(label, style.font_size.to_pixels(window.rem_size()), style, style.color, window)
}

fn shape(
    text: SharedString,
    text_size: Pixels,
    style: &TextStyle,
    color: Hsla,
    window: &Window,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(text, text_size, &[run], None)
}

/// What triad lays out in prepaint and paints.
#[derive(Default)]
pub(super) struct TriadLayout {
    /// Full-line bands and filled spacer notes, over the active line.
    pub(super) fills: Vec<(Bounds<Pixels>, Hsla)>,
    /// Borders inside full-line bands and spacer notes, with their widths.
    pub(super) borders: Vec<(Bounds<Pixels>, Hsla, Pixels)>,
    /// One hatched band per run of spacer rows, across the text width.
    pub(super) spacers: Vec<Bounds<Pixels>>,
    pub(super) spacer_notes: Vec<NoteLayout>,
    pub(super) gutter_marks: Vec<MarkLayout>,
    pub(super) edges: Vec<(Bounds<Pixels>, Hsla)>,
    pub(super) line_labels: Vec<LabelLayout>,
    label_elements: Vec<AnyElement>,
    pub(super) cursor_hitboxes: Vec<(Hitbox, CursorStyle)>,
    /// The gutter mark column over the whole input, for presses.
    pub(super) mark_column: Option<Bounds<Pixels>>,
    /// The outer gutter mark column over the whole input, for presses.
    pub(super) outer_mark_column: Option<Bounds<Pixels>>,
}

pub(super) struct NoteLayout {
    pub(super) label: ShapedLine,
    pub(super) origin: Point<Pixels>,
}

pub(super) struct MarkLayout {
    /// The mark column over the mark's rows, when a press there acts.
    pub(super) click_area: Option<Bounds<Pixels>>,
    /// The strip beside the mark's rows, for a mark that draws one.
    pub(super) strip: Option<Bounds<Pixels>>,
    pub(super) color: Hsla,
    /// The rounded fill behind the label, in `color`, for a badge mark.
    pub(super) badge: Option<Bounds<Pixels>>,
    pub(super) label: ShapedLine,
    /// The label's colour, which the shaped label holds out of the tests' reach.
    #[cfg(test)]
    pub(super) label_color: Hsla,
    pub(super) label_origin: Point<Pixels>,
}

pub(super) struct LabelLayout {
    /// The label's place in [`LineLabels::labels`](crate::input::LineLabels::labels).
    pub(super) index: usize,
    pub(super) bounds: Bounds<Pixels>,
}

/// Where the parts of the editor triad paints in lie, relative to the window.
pub(super) struct Frame {
    /// The scrolled content's origin: a display row's top is its `y` plus
    /// [`LastLayout::display_row_y`].
    pub(super) origin_y: Pixels,
    /// The input, unscrolled.
    pub(super) input: Bounds<Pixels>,
    /// The part of the input that shows, for leaving out what lies past it.
    pub(super) viewport: Bounds<Pixels>,
    /// The left of triad's inner columns, relative to the input.
    pub(super) inner_x: Pixels,
    /// The rows below this display row move down by this height, for inline
    /// completion ghost lines.
    pub(super) ghost_rows: Option<(usize, Pixels)>,
    /// The editor's padding right of the input.
    pub(super) right_padding: Pixels,
    /// The [`scale`] of the window.
    pub(super) scale: f32,
}

impl Frame {
    fn row_top(&self, last_layout: &LastLayout, row: usize) -> Pixels {
        let ghost = self
            .ghost_rows
            .filter(|(after, _)| row > *after)
            .map_or(px(0.), |(_, height)| height);
        self.origin_y + last_layout.display_row_y(row) + ghost
    }

    /// The display rows that meet the viewport.
    fn visible_rows(&self, last_layout: &LastLayout) -> Range<usize> {
        let line_height = f32::from(last_layout.line_height);
        if line_height <= 0. {
            return 0..0;
        }
        let top = self.origin_y + last_layout.display_row_y(last_layout.anchor_display_row);
        let row = |y: Pixels| (f32::from(y - top) / line_height).floor();
        let anchor = last_layout.anchor_display_row as f32;
        let start = (anchor + row(self.viewport.top())).max(0.) as usize;
        let end = (anchor + row(self.viewport.bottom()) + 1.).max(0.) as usize;
        start..end
    }

    /// A band across the text area and the editor's right padding, where a long
    /// line still draws, from display row `rows.start` to `rows.end`.
    fn text_band(&self, last_layout: &LastLayout, rows: Range<usize>) -> Bounds<Pixels> {
        let left = self.input.left() + last_layout.text_origin_x;
        let right = if last_layout.gutter_side.is_left() {
            self.input.right() + self.right_padding
        } else {
            self.input.left() + last_layout.gutter_origin_x
        };
        let width = (right - left).max(px(0.));
        let top = self.row_top(last_layout, rows.start);
        let bottom = self.row_top(last_layout, rows.end.saturating_sub(1).max(rows.start))
            + last_layout.line_height;
        Bounds::from_corners(point(left, top), point(left + width, bottom))
    }

    fn mark_column_left<M: InputModeKind>(&self, state: &InputBaseState<M>) -> Pixels {
        self.input.left() + self.inner_x + line_labels_width(state)
    }

    /// The left of the outer mark column: inside the edge strip at the
    /// gutter's outer edge.
    fn outer_column_left<M: InputModeKind>(
        &self,
        state: &InputBaseState<M>,
        last_layout: &LastLayout,
    ) -> Pixels {
        let strip = if edge_strips_shown(state) {
            EDGE_STRIP_WIDTH
        } else {
            px(0.)
        };
        let gutter_left = self.input.left() + last_layout.gutter_origin_x;
        if last_layout.gutter_side.is_left() {
            gutter_left + (strip + OUTER_MARK_INSET) * self.scale
        } else {
            gutter_left + last_layout.line_number_width
                - (strip + OUTER_MARK_INSET + GUTTER_MARK_WIDTH) * self.scale
        }
    }

    fn column_left<M: InputModeKind>(
        &self,
        state: &InputBaseState<M>,
        last_layout: &LastLayout,
        column: GutterMarkColumn,
    ) -> Pixels {
        match column {
            GutterMarkColumn::Inner => self.mark_column_left(state),
            GutterMarkColumn::Outer => self.outer_column_left(state, last_layout),
        }
    }
}

/// Lay out what triad paints in the rows on screen.
pub(super) fn layout<M: InputModeKind>(
    state: &InputBaseState<M>,
    last_layout: &LastLayout,
    frame: &Frame,
    text_style: &TextStyle,
    window: &Window,
) -> TriadLayout {
    let mut layout = TriadLayout::default();
    let text_size = text_style.font_size.to_pixels(window.rem_size());
    let scale = frame.scale;
    let rows = frame.visible_rows(last_layout);
    let edges_shown = edge_strips_shown(state);
    let shown = |mark: &&GutterMark| column_shown(state, mark.column());
    let mark_layout = |mark: &GutterMark, rows: Bounds<Pixels>, clickable: bool| {
        let left = frame.column_left(state, last_layout, mark.column());
        let label_color = mark.badge().unwrap_or(mark.color());
        // A mark without a strip gives the label the strip's width too.
        let label_width = if mark.has_strip() {
            GUTTER_MARK_LABEL_WIDTH * scale
        } else {
            GUTTER_MARK_WIDTH * scale
        };
        let shaped = |size| shape(mark.label().clone(), size, text_style, label_color, window);
        let label = shaped(text_size);
        // A label wider than its space takes the text size that fits.
        let label = if label.width > label_width {
            shaped(text_size * (label_width / label.width))
        } else {
            label
        };
        // A badge in the inner column moves right, apart from the line numbers,
        // and its label with it.
        let shift = mark.badge().is_some() && mark.column() == GutterMarkColumn::Inner;
        let label_left = left + if shift { GUTTER_BADGE_SHIFT * scale } else { px(0.) };
        let badge = mark.badge().map(|_| {
            Bounds::new(
                point(label_left, rows.top() + GUTTER_BADGE_INSET),
                size(label_width, last_layout.line_height - GUTTER_BADGE_INSET * 2.),
            )
        });
        MarkLayout {
            click_area: (clickable && mark.is_clickable()).then(|| {
                Bounds::new(point(left, rows.top()), size(GUTTER_MARK_WIDTH * scale, rows.size.height))
            }),
            strip: mark.has_strip().then(|| {
                Bounds::new(
                    point(left + GUTTER_MARK_LABEL_WIDTH * scale, rows.top()),
                    size(GUTTER_MARK_STRIP_WIDTH * scale, rows.size.height),
                )
            }),
            color: mark.color(),
            badge,
            #[cfg(test)]
            label_color,
            label_origin: point(label_left + (label_width - label.width).half(), rows.top()),
            label,
        }
    };
    // The gutter's outer edge.
    let edge_left = frame.input.left()
        + last_layout.gutter_origin_x
        + if last_layout.gutter_side.is_left() {
            px(0.)
        } else {
            last_layout.line_number_width - EDGE_STRIP_WIDTH * scale
        };
    let edge = |rows: Bounds<Pixels>, color: Hsla| {
        (
            Bounds::new(
                point(edge_left, rows.top()),
                size(EDGE_STRIP_WIDTH * scale, rows.size.height),
            ),
            color,
        )
    };

    // Spacer rows: hatched, and the notes in their order on each run.
    let display_map = &state.display_map;
    let line_count = display_map.buffer_line_count();
    let mut note_font = text_style.clone();
    note_font.font_style = gpui::FontStyle::Italic;
    for (start, line, above, run_rows) in display_map.spacer_runs_meeting(rows.clone()) {
        layout
            .spacers
            .push(frame.text_band(last_layout, start..start + run_rows));
        // A run above a line holds that line's notes, the run below the last
        // line the notes past the end.
        let holds = |note: &&SpacerNote| {
            if above {
                note.line() == line
            } else {
                line + 1 == line_count && note.line() >= line_count
            }
        };
        let mut row = start;
        for note in state.spacer_notes.iter().filter(holds) {
            let end = start + run_rows;
            if row >= end {
                break;
            }
            let span = note.rows().min(end - row);
            if span == 0 {
                continue;
            }
            let band = frame.text_band(last_layout, row..row + span);
            row += span;
            if let Some(color) = note.fill() {
                layout.fills.push((band, color));
            }
            if let Some(color) = note.border() {
                layout.borders.push((band, color, SPACER_NOTE_BORDER_WIDTH));
            }
            if let Some(color) = note.edge().filter(|_| edges_shown) {
                layout.edges.push(edge(band, color));
            }
            if let Some(mark) = note.gutter_mark().filter(shown) {
                layout.gutter_marks.push(mark_layout(mark, band, false));
            }
            layout.spacer_notes.push(NoteLayout {
                label: shape(note.text().clone(), text_size, &note_font, note.color(), window),
                origin: point(band.left() + SPACER_NOTE_INSET * scale, band.top()),
            });
        }
    }

    // Range decorations: full-line bands, their marks and edge strips.
    for decoration in state
        .extras
        .range_decorations(std::slice::from_ref(&last_layout.visible_range_offset))
    {
        let full_line = decoration.style() == RangeDecorationStyle::FullLine;
        let mark = decoration.gutter_mark().filter(shown);
        let edge_color = decoration.edge().filter(|_| edges_shown);
        if !full_line && mark.is_none() && edge_color.is_none() {
            continue;
        }
        // The rows the range touches, wrapped rows apart, and the spacer
        // rows between them.
        let Some(band) = TextElement::<M>::layout_range_corners(decoration.range(), last_layout)
            .and_then(|corners| Some((*corners.first()?, *corners.last()?)))
            .map(|(first, last)| {
                let mut band = frame.text_band(last_layout, 0..1);
                band.origin.y = frame.origin_y + first.top_left.y;
                band.size.height = last.bottom_left.y - first.top_left.y;
                band
            })
        else {
            continue;
        };
        if let Some(color) = edge_color {
            layout.edges.push(edge(band, color));
        }
        if full_line {
            let color = decoration
                .color()
                .unwrap_or(state.editor_style.foreground.opacity(DEFAULT_FILL_OPACITY));
            layout.fills.push((band, color));
            // The band starts at the first line on screen, which can be past the start of the range.
            let starts_on_screen =
                decoration.range().start >= last_layout.visible_range_offset.start;
            if let Some(divider) = decoration.divider().filter(|_| starts_on_screen) {
                let line = Bounds::new(band.origin, size(band.size.width, DIVIDER_HEIGHT));
                layout.fills.push((line, divider));
            }
            if let Some(border) = decoration.border() {
                layout.borders.push((band, border, decoration.border_width()));
            }
        }
        if let Some(mark) = mark {
            layout.gutter_marks.push(mark_layout(mark, band, true));
        }
    }

    // Line labels, over the visible part of their lines.
    if let Some(labels) = state.line_labels.as_ref().filter(|_| state.is_code_editor()) {
        let left = frame.input.left() + frame.inner_x;
        layout.line_labels = labels
            .labels()
            .iter()
            .enumerate()
            .filter_map(|(index, label)| {
                let lines = label.lines();
                // A line past the last starts at the end of the text.
                let range = state.text.line_start_offset(lines.start)
                    ..state.text.line_start_offset(lines.end);
                let rows = decoration_rows(state, last_layout, &range)?;
                let band = frame.text_band(last_layout, rows);
                Some(LabelLayout {
                    index,
                    bounds: Bounds::new(
                        point(left, band.top()),
                        size(labels.width(), band.size.height),
                    ),
                })
            })
            .filter(|label| {
                label.bounds.bottom() >= frame.viewport.top()
                    && label.bounds.top() <= frame.viewport.bottom()
            })
            .collect();
    }
    let column = |left: Pixels| {
        Bounds::new(point(left, frame.input.top()), size(GUTTER_MARK_WIDTH * scale, frame.input.size.height))
    };
    layout.mark_column = gutter_marks_shown(state).then(|| column(frame.mark_column_left(state)));
    layout.outer_mark_column = outer_marks_shown(state)
        .then(|| column(frame.outer_column_left(state, last_layout)));
    layout
}

/// The display rows of the lines on screen a range of whole lines touches,
/// spacer rows between them included; `None` when it touches none. A range
/// ending at a line's start does not touch that line; an empty range touches
/// its line.
fn decoration_rows<M: InputModeKind>(
    state: &InputBaseState<M>,
    last_layout: &LastLayout,
    range: &Range<usize>,
) -> Option<Range<usize>> {
    let text = &state.text;
    let start_line = text.offset_to_point(range.start.min(text.len())).row;
    let mut end_line = text.offset_to_point(range.end.min(text.len())).row;
    if end_line > start_line && text.line_start_offset(end_line) == range.end {
        end_line -= 1;
    }
    let lines = &last_layout.visible_buffer_lines;
    let first = lines[lines.partition_point(|&line| line < start_line)..]
        .first()
        .filter(|&&line| line <= end_line)?;
    let last = lines[..lines.partition_point(|&line| line <= end_line)].last()?;
    let display_map = &state.display_map;
    let first = display_map.buffer_line_to_display_row_range(*first)?;
    let last = display_map.buffer_line_to_display_row_range(*last)?;
    Some(first.start..last.end)
}

/// Lay out the line labels' elements and the gutter's pointers. The gutter takes
/// no text, so it shows an arrow; a mark that takes presses shows a pointing hand.
pub(super) fn prepaint(
    labels: Option<&crate::input::LineLabels>,
    layout: &mut TriadLayout,
    gutter: Option<Bounds<Pixels>>,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(labels) = labels {
        layout.label_elements = layout
            .line_labels
            .iter()
            .map(|label_layout| {
                let label = &labels.labels()[label_layout.index];
                let tooltip = label.tooltip().cloned();
                let content = match label.content() {
                    Some(content) => content(line_height, window, cx),
                    None => label.label().clone().into_any_element(),
                };
                let element = gpui::div()
                    .id(ElementId::named_usize("line-label", label_layout.index))
                    .w(label_layout.bounds.size.width)
                    .h(label_layout.bounds.size.height)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .line_height(line_height)
                    .child(content);
                let mut element = match tooltip {
                    Some(tooltip) => {
                        gpui::StatefulInteractiveElement::tooltip(element, move |window, cx| {
                            tooltip(window, cx)
                        })
                        .into_any_element()
                    }
                    None => element.into_any_element(),
                };
                element.layout_as_root(label_layout.bounds.size.into(), window, cx);
                element.prepaint_at(label_layout.bounds.origin, window, cx);
                element
            })
            .collect();
    }
    layout.cursor_hitboxes = gutter_cursors(gutter, &layout.gutter_marks)
        .into_iter()
        .map(|(area, style)| (window.insert_hitbox(area, HitboxBehavior::Normal), style))
        .collect();
}

/// The gutter's pointers in the order they go down: an arrow over the gutter,
/// then a pointing hand over each mark that takes presses.
pub(super) fn gutter_cursors(
    gutter: Option<Bounds<Pixels>>,
    marks: &[MarkLayout],
) -> Vec<(Bounds<Pixels>, CursorStyle)> {
    gutter
        .filter(|gutter| gutter.size.width > px(0.))
        .map(|gutter| (gutter, CursorStyle::Arrow))
        .into_iter()
        .chain(
            marks
                .iter()
                .filter_map(|mark| mark.click_area)
                .map(|area| (area, CursorStyle::PointingHand)),
        )
        .collect()
}

/// Lay out as prepaint does, with the content's origin at `bounds` and no ghost
/// lines.
#[cfg(test)]
pub(super) fn layout_for_test<M: InputModeKind>(
    state: &InputBaseState<M>,
    last_layout: &LastLayout,
    bounds: &Bounds<Pixels>,
    input_bounds: &Bounds<Pixels>,
    window: &Window,
) -> TriadLayout {
    let frame = Frame {
        origin_y: bounds.origin.y,
        input: *input_bounds,
        viewport: *input_bounds,
        inner_x: super::element::triad_inner_x(last_layout, state.mode.is_folding()),
        ghost_rows: None,
        right_padding: state.editor_paddings.right,
        scale: scale(window),
    };
    layout(state, last_layout, &frame, &window.text_style(), window)
}

/// Paint the hatching, the notes, the bands and the borders: after the active
/// line, which shows through the translucent fills, and before the text.
pub(super) fn paint_under_text(
    layout: &TriadLayout,
    hatch_color: Hsla,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    for bounds in &layout.spacers {
        window.paint_quad(fill(
            *bounds,
            gpui::pattern_slash(hatch_color, SPACER_STRIPE_WIDTH, SPACER_STRIPE_INTERVAL),
        ));
    }
    for (bounds, color) in &layout.fills {
        window.paint_quad(fill(*bounds, *color));
    }
    for note in &layout.spacer_notes {
        _ = note
            .label
            .paint(note.origin, line_height, TextAlign::Left, None, window, cx);
    }
    // Borders go last, so a frame shows on every row.
    for &(bounds, color, width) in &layout.borders {
        window.paint_quad(gpui::quad(
            bounds,
            px(0.),
            gpui::transparent_black(),
            width,
            color,
            gpui::BorderStyle::Solid,
        ));
    }
}

/// Paint the gutter's pointers, edge strips, marks and line labels, over the
/// gutter background and before the fold icons, whose pointer wins.
pub(super) fn paint_gutter(
    layout: &mut TriadLayout,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    for (hitbox, style) in &layout.cursor_hitboxes {
        window.set_cursor_style(*style, hitbox);
    }
    for (strip, color) in &layout.edges {
        window.paint_quad(fill(*strip, *color));
    }
    for mark in &layout.gutter_marks {
        if let Some(strip) = mark.strip {
            window.paint_quad(fill(strip, mark.color));
        }
        if let Some(badge) = mark.badge {
            let radii = Corners::all(GUTTER_BADGE_RADIUS * scale(window));
            window.paint_quad(fill(badge, mark.color).corner_radii(radii));
        }
        _ = mark
            .label
            .paint(mark.label_origin, line_height, TextAlign::Left, None, window, cx);
    }
    for element in &mut layout.label_elements {
        element.paint(window, cx);
    }
}
