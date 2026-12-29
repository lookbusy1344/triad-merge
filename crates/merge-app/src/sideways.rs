//! The top panes' sideways scroll (spec §5): one offset for every pane, held between the left
//! edge and the end of the widest line a pane shows. The panes' text widths it records also
//! set where their rows wrap.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::base::input::SidewaysFilter;
use gpui_kit::{
    Bounds, FontId, IntoElement, Pixels, Point, Styled as _, TextSystem, TouchPhase, Window,
    canvas, px,
};
use merge_core::merge3::Source;
use merge_core::text::Text;
use merge_view::left_edge::LeftEdge;
use merge_view::long_lines::{self, LONG_LINE_BYTES, LongLine, Measured, Part};
use merge_view::scroll::clamp_left;
use merge_view::tabs::{Drawing, SPACE_SYMBOL, TAB_SYMBOL};

/// The character whose advance sets a column's width. The panes draw in a monospace font.
const ADVANCE_CHAR: char = 'm';

/// The widest line of each input, in columns, as the top panes draw it.
pub(crate) type Widest = Vec<(Source, usize)>;

/// The columns of each input's lines, as the top panes draw them.
pub(crate) type Columns = Vec<(Source, Measured)>;

/// Measure the lines of each of `texts`. Runs off the UI thread: it reads every line.
pub(crate) fn measure(texts: &[(Source, Text)], drawing: Drawing) -> Columns {
    let measured = |text: &Text| long_lines::measure(text.lines(), drawing);
    texts.iter().map(|(source, text)| (*source, measured(text))).collect()
}

/// Advances closer than this share of the text size are equal.
const ADVANCE_EPSILON: f32 = 0.001;

/// Whether `font` draws each of a line's characters one column wide.
struct ColumnFont<'a> {
    text: &'a TextSystem,
    font: FontId,
    size: Pixels,
    /// The width of a column; `None` in a font whose printable ASCII has more than one width.
    column: Option<Pixels>,
}

impl<'a> ColumnFont<'a> {
    fn new(text: &'a TextSystem, font: &gpui_kit::Font, size: Pixels) -> Self {
        let font = text.resolve_font(font);
        let column = text.advance(font, size, ADVANCE_CHAR).ok().map(|advance| advance.width);
        let mut fonts = Self { text, font, size, column };
        if !(' '..='~').all(|c| fonts.fills_a_column(c)) {
            fonts.column = None;
        }
        fonts
    }

    /// A character that the font has no glyph for takes one from another font, so it does not
    /// count.
    fn fills_a_column(&self, c: char) -> bool {
        self.column.zip(self.text.advance(self.font, self.size, c).ok()).is_some_and(
            |(column, advance)| (advance.width - column).abs() <= self.size * ADVANCE_EPSILON,
        )
    }

    fn draws_in_columns(&self, line: &LongLine) -> bool {
        self.column.is_some() && line.others().iter().all(|&c| self.fills_a_column(c))
    }
}

/// Whether `font` draws the symbols of shown spaces and tabs one column wide at `size`.
pub(crate) fn whitespace_fills_columns(
    text: &TextSystem,
    font: &gpui_kit::Font,
    size: Pixels,
) -> bool {
    let font = ColumnFont::new(text, font, size);
    [SPACE_SYMBOL, TAB_SYMBOL].into_iter().all(|c| font.fills_a_column(c))
}

/// How far a wheel or trackpad packet of `delta` scrolls text standing `left` from its left
/// edge sideways, as a change to its scroll offset, after `edge`'s hold.
fn past_edge(edge: &mut LeftEdge, phase: TouchPhase, left: Pixels, delta: Point<Pixels>) -> Pixels {
    if phase == TouchPhase::Started {
        edge.begin();
    }
    -px(edge.travel(f32::from(left), -f32::from(delta.x), -f32::from(delta.y)))
}

/// The sticky left edge of one editor.
pub(crate) fn sticky_edge() -> SidewaysFilter {
    let edge = Cell::new(LeftEdge::default());
    Rc::new(move |phase, left, delta| {
        let mut held = edge.get();
        let moved = past_edge(&mut held, phase, left, delta);
        edge.set(held);
        moved
    })
}

/// The whole columns in `columns`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a non-negative count of columns"
)]
fn whole(columns: f32) -> usize {
    columns.max(0.) as usize
}

#[derive(Default)]
pub(crate) struct Sideways {
    /// How far the panes' text is scrolled right.
    left: Pixels,
    /// The left edge's hold on a wheel move.
    edge: LeftEdge,
    /// Each input's widest line; `None` until counted.
    widest: Option<Widest>,
    /// The long lines of each input that the panes' font draws in columns.
    long: Vec<(Source, Vec<LongLine>)>,
    /// Each pane's text width, as the first row on screen laid it out in the last frame.
    views: Rc<RefCell<Vec<Pixels>>>,
    /// The width of one column; `None` until measured.
    advance: Option<Pixels>,
}

impl Sideways {
    /// Panes measured as a frame would: `widest` columns per input, `advance` per column,
    /// and each pane's text width in `views`.
    #[cfg(test)]
    pub(crate) fn measured(widest: Widest, advance: Pixels, views: Vec<Pixels>) -> Self {
        Self {
            left: Pixels::ZERO,
            edge: LeftEdge::default(),
            widest: Some(widest),
            long: Vec::new(),
            views: Rc::new(RefCell::new(views)),
            advance: Some(advance),
        }
    }

    pub(crate) fn left(&self) -> Pixels {
        self.left
    }

    /// Where a wheel or trackpad packet takes the panes' left offset, before their range holds
    /// it. A packet no more sideways than vertical leaves it: the rows scroll by that.
    pub(crate) fn wheel(&mut self, phase: TouchPhase, delta: Point<Pixels>) -> Pixels {
        let moved = past_edge(&mut self.edge, phase, self.left, delta);
        if delta.x.abs() > delta.y.abs() { self.left - moved } else { self.left }
    }

    /// Each pane's text width, as the last frame laid it out.
    pub(crate) fn views(&self) -> std::cell::Ref<'_, Vec<Pixels>> {
        self.views.borrow()
    }

    /// Take the measured `columns`, for panes that draw in `font` at `size`.
    pub(crate) fn set_columns(
        &mut self,
        columns: Columns,
        text: &TextSystem,
        font: &gpui_kit::Font,
        size: Pixels,
    ) {
        let font = ColumnFont::new(text, font, size);
        self.widest = Some(columns.iter().map(|(source, m)| (*source, m.widest)).collect());
        self.long = columns
            .into_iter()
            .map(|(source, Measured { mut long, .. })| {
                long.retain(|line| font.draws_in_columns(line));
                (source, long)
            })
            .collect();
    }

    /// Whitespace shows or hides, and the lines are not measured again yet. A space and a tab
    /// keep their columns, so the known columns stay when the font draws the symbols
    /// `in_columns`.
    pub(crate) fn whitespace_toggled(&mut self, in_columns: bool) {
        if !in_columns {
            self.long.clear();
        }
    }

    /// The part of `source`'s line `line`, which reads `text`, that a pane at most `width`
    /// wide draws. It is the whole line when the line is short. It is also the whole line when
    /// its characters do not all fill whole columns, and it is scrolled or the rest of it can
    /// move its start.
    pub(crate) fn part(&self, source: Source, line: usize, text: &str, width: Pixels) -> Part {
        if text.len() < LONG_LINE_BYTES {
            return Part::whole(text);
        }
        // Before the first frame has measured a column, the part is as long as a long line.
        let columns = self.advance.map_or(LONG_LINE_BYTES, |advance| whole(width / advance) + 1);
        let known = self.long.iter().find(|(s, _)| *s == source).and_then(|(_, lines)| {
            lines.binary_search_by_key(&line, LongLine::line).ok().map(|at| &lines[at])
        });
        match (known, self.advance) {
            (Some(known), Some(advance)) => {
                let first = whole(self.left / advance);
                known.part(&(first..first + columns + 1), text.len())
            }
            _ if self.left == Pixels::ZERO => {
                let first = Part::first(text, columns);
                let enough = first.stands_alone(text);
                if enough { first } else { Part::whole(text) }
            }
            _ => Part::whole(text),
        }
    }

    /// How far left of a pane's text edge a part that starts at `column` draws.
    pub(crate) fn part_left(&self, column: usize) -> Pixels {
        #[expect(clippy::cast_precision_loss, reason = "a column count stays below 2^52")]
        let start = f64::from(self.advance.unwrap_or_default()) * column as f64;
        #[expect(clippy::cast_possible_truncation, reason = "the part starts near the edge")]
        px((f64::from(self.left) - start) as f32)
    }

    /// `left` held within the range of the panes that show `sources`, in order.
    pub(crate) fn clamp(&self, left: Pixels, sources: &[Source]) -> Pixels {
        let (Some(widest), Some(advance)) = (&self.widest, self.advance) else {
            return Pixels::ZERO;
        };
        let views = self.views.borrow();
        let columns = |source: &Source| {
            widest.iter().find(|(s, _)| s == source).map_or(0, |&(_, columns)| columns)
        };
        sources
            .iter()
            .zip(views.iter())
            .map(|(source, view)| {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "past 2^24 columns the end is off by less than a column"
                )]
                let content = f32::from(advance) * columns(source) as f32;
                px(clamp_left(f32::from(left), content, f32::from(*view)))
            })
            .max()
            .unwrap_or(Pixels::ZERO)
    }

    /// Move the panes to `left`, held within their range. Whether they moved.
    pub(crate) fn scroll_to(&mut self, left: Pixels, sources: &[Source]) -> bool {
        let held = self.clamp(left, sources);
        let moved = held != self.left;
        self.left = held;
        moved
    }

    /// Measure a column in the panes' font, once.
    pub(crate) fn measure(&mut self, font: &gpui_kit::Font, size: Pixels, window: &Window) {
        if self.advance.is_some() {
            return;
        }
        let text = window.text_system();
        match text.advance(text.resolve_font(font), size, ADVANCE_CHAR) {
            Ok(advance) => self.advance = Some(advance.width),
            Err(error) => {
                // Without a column width the panes stay at the left edge.
                tracing::warn!(%error, "cannot measure the panes' font; no sideways scroll");
            }
        }
    }

    /// An invisible element over pane `pane`'s text that records its width as it lays out.
    pub(crate) fn probe(&self, pane: usize) -> impl IntoElement + use<> {
        let views = Rc::clone(&self.views);
        canvas(
            move |bounds: Bounds<Pixels>, _, _| {
                let mut views = views.borrow_mut();
                if views.len() <= pane {
                    views.resize(pane + 1, Pixels::ZERO);
                }
                views[pane] = bounds.size.width;
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    const LINE: Source = Source::Side(0);
    const ADVANCE: Pixels = px(8.);
    const WIDTH: Pixels = px(800.);
    /// A pane 100 columns wide takes 101 columns of at most 4 bytes, up to the next KiB.
    const START: Range<usize> = 0..1024;
    const DRAWING: Drawing = Drawing { tab_width: 4, whitespace: false };

    /// Panes that measured `text` as their only line, none of whose columns are known.
    fn off_the_columns(text: &str) -> Sideways {
        let widest = merge_view::tabs::columns(text, DRAWING);
        Sideways::measured(vec![(LINE, widest)], ADVANCE, vec![WIDTH])
    }

    #[test]
    fn a_line_off_the_columns_draws_its_start_only_from_left_to_right() {
        let part = |text: &str| off_the_columns(text).part(LINE, 0, text, WIDTH).bytes;
        let latin = format!("{}😀", "word ".repeat(1000));
        assert_eq!(part(&latin), START);
        let hebrew = "שלום ".repeat(1000);
        assert_eq!(part(&hebrew), 0..hebrew.len());
        // The letters after the start give the digits their order.
        let digits = format!("{}שלום", "12, ".repeat(1000));
        assert_eq!(part(&digits), 0..digits.len());
    }

    #[test]
    fn a_line_draws_the_same_part_at_the_left_edge_before_it_is_measured() {
        let sideways = Sideways { advance: Some(ADVANCE), ..Sideways::default() };
        let part = |text: &str| sideways.part(LINE, 0, text, WIDTH).bytes;
        assert_eq!(part(&"12, ".repeat(1000)), START);
        let hebrew_end = format!("{}שלום", "12, ".repeat(1000));
        assert_eq!(part(&hebrew_end), 0..hebrew_end.len());
    }

    /// Panes that know the columns of `text`, scrolled 2000 columns.
    fn scrolled(text: &str) -> Sideways {
        let Measured { widest, long } = long_lines::measure([text].into_iter(), DRAWING);
        let mut sideways = Sideways::measured(vec![(LINE, widest)], ADVANCE, vec![WIDTH]);
        sideways.long = vec![(LINE, long)];
        sideways.left = ADVANCE * 2000.;
        sideways
    }

    #[test]
    fn whitespace_symbols_off_the_columns_drop_the_known_columns() {
        let text = "word ".repeat(1000);
        let mut sideways = scrolled(&text);
        sideways.whitespace_toggled(true);
        assert_eq!(sideways.part(LINE, 0, &text, WIDTH).bytes, 1024..3072);
        sideways.whitespace_toggled(false);
        assert_eq!(sideways.part(LINE, 0, &text, WIDTH).bytes, 0..text.len());
    }
}
