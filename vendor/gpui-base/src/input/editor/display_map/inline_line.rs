// Modified for Triad: x for offsets asked in rising order, for the whitespace symbols. See
// PATCHES.md.
//! A visual row whose offsets remain in source UTF-8 bytes.
use gpui::{App, Pixels, Point, ShapedLine, SharedString, TextAlign, Window, point, px};
use std::{ops::Range, rc::Rc};

use super::bidi_caret::BidiCaretMap;
use super::cell_index::CellIndex;

use crate::input::char_marks;

pub(crate) struct InlineFragment {
    pub(crate) range: Range<usize>,
    pub(crate) x: Pixels,
    pub(crate) width: Pixels,
    pub(crate) text: Option<ShapedLine>,
    /// An unshaped span of a windowed long line, measured cell by cell.
    pub(crate) cells: Option<Rc<CellIndex>>,
    /// For an inlay, whose `range` is empty: whether the caret at its offset is drawn
    /// before it rather than after.
    pub(crate) caret_before: bool,
}

impl InlineFragment {
    fn x_for_index(&self, ix: usize) -> Pixels {
        if let Some(cells) = &self.cells {
            // Measured span: relative to the fragment so it joins its neighbours.
            return self.x + cells.x_for_byte(ix.max(self.range.start))
                - cells.x_for_byte(self.range.start);
        }
        self.x
            + self.text.as_ref().map_or(
                if ix <= self.range.start {
                    px(0.)
                } else {
                    self.width
                },
                |line| line.x_for_index(ix.saturating_sub(self.range.start)),
            )
    }
}

pub(crate) struct InputLine {
    pub(crate) len: usize,
    pub(crate) width: Pixels,
    pub(crate) text: SharedString,
    content: Content,
    /// Visual caret map for a shaped row with bidi text. `None` when logical
    /// order and x agree, where GPUI's own lookups are exact.
    bidi: Option<BidiCaretMap>,
}
// A shaped row is boxed: `ShapedLine` keeps its decoration runs inline, kilobytes
// per row, and a long wrapped line lays out tens of thousands of unshaped rows
// that would otherwise each be that large. Only shaped rows near the viewport
// pay the allocation.
enum Content {
    Text(Box<ShapedLine>),
    Inline(Vec<InlineFragment>),
}
impl From<ShapedLine> for InputLine {
    fn from(line: ShapedLine) -> Self {
        let bidi = BidiCaretMap::new(&line, &line.text);
        Self {
            len: line.len,
            width: line.width,
            text: line.text.clone(),
            content: Content::Text(Box::new(line)),
            bidi,
        }
    }
}
impl InputLine {
    pub(crate) fn inline(text: SharedString, fragments: Vec<InlineFragment>) -> Self {
        let width = fragments.last().map_or(px(0.), |f| f.x + f.width);
        Self {
            len: text.len(),
            text,
            width,
            content: Content::Inline(fragments),
            bidi: None,
        }
    }
    /// A long monospace line of which only `shaped` (covering `window`) was
    /// shaped. The bytes before and after the window keep exact cell geometry from `cells`, so
    /// carets, selections, and hit testing work anywhere on the line without shaping all of it.
    pub(crate) fn windowed(cells: Rc<CellIndex>, window: Range<usize>, shaped: ShapedLine) -> Self {
        let len = cells.text().len();
        let start_x = cells.x_for_byte(window.start);
        let mut fragments = Vec::with_capacity(3);
        if window.start > 0 {
            fragments.push(InlineFragment {
                range: 0..window.start,
                x: px(0.),
                width: start_x,
                text: None,
                cells: Some(cells.clone()),
                caret_before: false,
            });
        }
        let shaped_width = shaped.width;
        let end = window.end;
        fragments.push(InlineFragment {
            range: window,
            x: start_x,
            width: shaped_width,
            text: Some(shaped),
            cells: None,
            caret_before: false,
        });
        if end < len {
            // Anchored on the cell grid (which the shaped window matches for a verified
            // monospace line), so every unshaped byte keeps its exact column position.
            let end_x = cells.x_for_byte(end);
            fragments.push(InlineFragment {
                range: end..len,
                x: end_x,
                width: (cells.width() - end_x).max(px(0.)),
                text: None,
                cells: Some(cells.clone()),
                caret_before: false,
            });
        }
        let width = fragments.last().map_or(px(0.), |f| f.x + f.width);
        Self {
            len,
            text: cells.text().clone(),
            width,
            content: Content::Inline(fragments),
            bidi: None,
        }
    }

    /// Whether this row is a windowed long line with unshaped, cell-measured spans.
    pub(crate) fn is_windowed(&self) -> bool {
        matches!(&self.content, Content::Inline(fragments) if fragments.iter().any(|f| f.cells.is_some()))
    }

    /// Byte ranges of this row that are painted with shaped glyphs.
    pub(crate) fn shaped_ranges(&self) -> Vec<Range<usize>> {
        match &self.content {
            Content::Text(_) => vec![0..self.len],
            Content::Inline(fragments) => fragments
                .iter()
                .filter(|f| f.text.is_some())
                .map(|f| f.range.clone())
                .collect(),
        }
    }

    /// A row away from the viewport, keeping its length without being shaped.
    ///
    /// It has no glyphs and no width: it is never painted where it can be seen, and only its
    /// length is needed to place the rows after it.
    pub(crate) fn unshaped(len: usize) -> Self {
        Self {
            len,
            width: px(0.),
            text: SharedString::default(),
            content: Content::Inline(Vec::new()),
            bidi: None,
        }
    }
    pub(crate) fn x_for_index(&self, ix: usize) -> Pixels {
        if let Some(bidi) = &self.bidi {
            return bidi.x_for_index(ix);
        }
        match &self.content {
            Content::Text(line) => line.x_for_index(ix),
            Content::Inline(fragments) => {
                for f in fragments {
                    if ix < f.range.end || (ix == f.range.start && f.caret_before) {
                        return f.x_for_index(ix);
                    }
                }
                self.width
            }
        }
    }
    /// Triad: [`Self::x_for_index`] for offsets asked in rising order, in one pass over the
    /// fragments and glyphs: the whitespace symbols of a long line cost one scan, not one per
    /// character.
    pub(crate) fn x_for_rising_index(&self) -> Box<dyn FnMut(usize) -> Pixels + '_> {
        match &self.content {
            Content::Text(line) => Box::new(char_marks::x_for_rising_index(line)),
            Content::Inline(fragments) => {
                let width = self.width;
                let mut current = 0;
                let mut shaped = None;
                Box::new(move |ix| {
                    // A fragment `x_for_index` passes over for one offset, it passes over
                    // for every later one.
                    while fragments.get(current).is_some_and(|f| {
                        ix >= f.range.end && !(ix == f.range.start && f.caret_before)
                    }) {
                        current += 1;
                        shaped = None;
                    }
                    let Some(f) = fragments.get(current) else {
                        return width;
                    };
                    f.x + match (&f.text, &f.cells) {
                        // A cell-measured span of a windowed line, as `x_for_index` reads it.
                        (_, Some(cells)) => {
                            cells.x_for_byte(ix.max(f.range.start))
                                - cells.x_for_byte(f.range.start)
                        }
                        (Some(line), None) => shaped
                            .get_or_insert_with(|| char_marks::x_for_rising_index(line))(
                            ix.saturating_sub(f.range.start),
                        ),
                        (None, None) if ix <= f.range.start => px(0.),
                        (None, None) => f.width,
                    }
                })
            }
        }
    }
    pub(crate) fn closest_index_for_x(&self, x: Pixels) -> usize {
        if let Some(bidi) = &self.bidi {
            return bidi.closest_index_for_x(x);
        }
        match &self.content {
            Content::Text(line) => line.closest_index_for_x(x),
            Content::Inline(fragments) => {
                for f in fragments {
                    if let Some(cells) = &f.cells
                        && x <= f.x + f.width
                    {
                        let local = x - f.x + cells.x_for_byte(f.range.start);
                        return cells
                            .closest_byte_for_x(local)
                            .clamp(f.range.start, f.range.end);
                    }
                    if x <= f.x + f.width {
                        // A click on an inlay lands on its offset.
                        return f.text.as_ref().filter(|_| !f.range.is_empty()).map_or(
                            if x - f.x < f.width / 2. {
                                f.range.start
                            } else {
                                f.range.end
                            },
                            |line| f.range.start + line.closest_index_for_x(x - f.x),
                        );
                    }
                }
                self.len
            }
        }
    }
    /// The left and right edges of the characters in `range`, which lie in one fragment.
    /// Unlike [`Self::x_for_index`], an inlay at either end is outside them.
    pub(crate) fn x_range_for_chars(&self, range: Range<usize>) -> (Pixels, Pixels) {
        match &self.content {
            Content::Text(_) => {
                let start = self.x_for_index(range.start);
                let end = self.x_for_index(range.end);
                (start.min(end), start.max(end))
            }
            Content::Inline(fragments) => fragments
                .iter()
                .find(|f| f.range.start <= range.start && range.start < f.range.end)
                .map_or((self.width, self.width), |f| {
                    (f.x_for_index(range.start), f.x_for_index(range.end))
                }),
        }
    }
    pub(crate) fn index_for_x(&self, x: Pixels) -> Option<usize> {
        if let Some(bidi) = &self.bidi {
            return (x < bidi.width()).then(|| bidi.closest_index_for_x(x));
        }
        match &self.content {
            Content::Text(line) => line.index_for_x(x),
            Content::Inline(_) => {
                (x >= px(0.) && x <= self.width).then(|| self.closest_index_for_x(x))
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_pass(pos, height, align, width, false, window, cx);
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_background(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_pass(pos, height, align, width, true, window, cx);
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_pass(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        background: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let paint = |line: &ShapedLine, pos, align, width, window: &mut Window, cx: &mut App| {
            if background {
                let _ = line.paint_background(pos, height, align, width, window, cx);
            } else {
                let _ = line.paint(pos, height, align, width, window, cx);
            }
        };
        match &self.content {
            Content::Text(line) => paint(line, pos, align, width, window, cx),
            Content::Inline(fragments) => {
                let remaining = (width.unwrap_or(self.width) - self.width).max(px(0.));
                let offset = match align {
                    TextAlign::Right => remaining,
                    TextAlign::Center => remaining / 2.,
                    _ => px(0.),
                };
                for f in fragments {
                    if let Some(line) = &f.text {
                        paint(
                            line,
                            pos + point(offset + f.x, px(0.)),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fragment(range: Range<usize>, x: f32, width: f32, text: Option<ShapedLine>) -> InlineFragment {
        InlineFragment {
            range,
            x: px(x),
            width: px(width),
            text,
            cells: None,
            caret_before: false,
        }
    }

    /// Token fragments without shaped text: 0..2 over 0..20 px, 2..5 over 20..50 px, then a
    /// 10 px gap, 5..6 over 60..70 px.
    fn tokens() -> InputLine {
        InputLine::inline(
            "abcdef".into(),
            vec![
                fragment(0..2, 0., 20., None),
                fragment(2..5, 20., 30., None),
                fragment(5..6, 60., 10., None),
            ],
        )
    }

    /// x per offset, by hand: a token's start at its left edge, any offset inside it at its
    /// right edge, and past the last token the line's width.
    const TOKEN_XS: [(usize, f32); 9] = [
        (0, 0.),
        (1, 20.),
        (1, 20.),
        (2, 20.),
        (3, 50.),
        (4, 50.),
        (5, 60.),
        (6, 70.),
        (7, 70.),
    ];

    #[test]
    fn rising_offsets_place_at_their_tokens_edges() {
        let line = tokens();
        let mut x_at = line.x_for_rising_index();
        let xs: Vec<_> = TOKEN_XS.iter().map(|&(ix, _)| f32::from(x_at(ix))).collect();
        assert_eq!(xs, TOKEN_XS.map(|(_, x)| x));
    }

    #[test]
    fn rising_offsets_may_skip_tokens() {
        let line = tokens();
        let mut x_at = line.x_for_rising_index();
        assert_eq!([0, 5, 7].map(|ix| f32::from(x_at(ix))), [0., 60., 70.]);
    }

    #[test]
    fn an_inlay_drawn_after_the_caret_lies_before_its_offset() {
        // "ab", an inlay at 1 over 10..25 px, the caret before it, then "b".
        let mut inlay = fragment(1..1, 10., 15., None);
        inlay.caret_before = true;
        let line = InputLine::inline(
            "ab".into(),
            vec![fragment(0..1, 0., 10., None), inlay, fragment(1..2, 25., 10., None)],
        );
        let single: Vec<_> = (0..=2).map(|ix| line.x_for_index(ix)).collect();
        let mut x_at = line.x_for_rising_index();
        let rising: Vec<_> = (0..=2).map(&mut x_at).collect();
        assert_eq!(rising, single);
        assert_eq!(rising, [px(0.), px(10.), px(35.)]);
    }

    #[gpui::test]
    fn shaped_fragments_place_rising_offsets_as_single_lookups_do(cx: &mut gpui::TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            let shape = |text: &'static str| {
                window.text_system().shape_line(
                    text.into(),
                    px(14.),
                    &[gpui::TextStyle::default().to_run(text.len())],
                    None,
                )
            };
            let (abc, def) = (shape("abc"), shape("def"));
            let (abc_width, def_width) = (abc.width, def.width);
            assert!(abc.x_for_index(1) < abc.x_for_index(2), "the test shapes real glyphs");
            // Two shaped fragments, so a cursor carried from the first would misplace the
            // second, then a token.
            let line = InputLine::inline(
                "abcdefg".into(),
                vec![
                    fragment(0..3, 0., f32::from(abc_width), Some(abc)),
                    fragment(3..6, f32::from(abc_width), f32::from(def_width), Some(def)),
                    fragment(6..7, f32::from(abc_width + def_width), 10., None),
                ],
            );
            let single: Vec<_> = (0..=8).map(|ix| line.x_for_index(ix)).collect();
            let mut x_at = line.x_for_rising_index();
            let rising: Vec<_> = (0..=8).map(&mut x_at).collect();
            assert_eq!(rising, single);
        });
    }

    // Triad: the whitespace symbols of a windowed line read its cell-measured spans.
    #[gpui::test]
    fn cell_spans_of_a_windowed_line_place_rising_offsets_on_the_cell_grid(
        cx: &mut gpui::TestAppContext,
    ) {
        const CELL: f32 = 10.;
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            let text: SharedString = "abcdefgh".into();
            let cells = CellIndex::build(text, px(CELL), |_| true).unwrap();
            // "cdef", bytes 2..6, is the shaped window, 20 px in.
            let shaped = window.text_system().shape_line(
                "cdef".into(),
                px(14.),
                &[gpui::TextStyle::default().to_run(4)],
                None,
            );
            let line = InputLine::windowed(Rc::new(cells), 2..6, shaped);
            let single: Vec<_> = (0..=8).map(|ix| line.x_for_index(ix)).collect();
            let mut x_at = line.x_for_rising_index();
            let rising: Vec<_> = (0..=8).map(&mut x_at).collect();
            assert_eq!(rising, single);
            // Each byte outside the window sits on its cell: byte n at n cells.
            let outside = [0, 1, 2, 6, 7, 8].map(|ix| (ix, rising[ix]));
            assert_eq!(outside, [0, 1, 2, 6, 7, 8].map(|ix| (ix, px(CELL * ix as f32))));
        });
    }
}
