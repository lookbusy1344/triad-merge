// Modified for Triad: a row keeps no copy of its text; whitespace symbols come from the
// buffer. See PATCHES.md.
//! A visual row whose offsets remain in source UTF-8 bytes.
use gpui::{App, Pixels, Point, ShapedLine, SharedString, TextAlign, Window, point, px};
use std::ops::Range;

use crate::input::char_marks;

pub(crate) struct InlineFragment {
    pub(crate) range: Range<usize>,
    pub(crate) x: Pixels,
    pub(crate) width: Pixels,
    pub(crate) text: Option<ShapedLine>,
}

pub(crate) struct InputLine {
    pub(crate) len: usize,
    pub(crate) width: Pixels,
    content: Content,
}
// Keep the ordinary shaped row inline: boxing it would add an allocation to
// every existing plain-text row. Only token rows allocate fragment storage.
#[allow(clippy::large_enum_variant)]
enum Content {
    Text(ShapedLine),
    Inline(Vec<InlineFragment>),
}
impl From<ShapedLine> for InputLine {
    fn from(line: ShapedLine) -> Self {
        Self {
            len: line.len,
            width: line.width,
            content: Content::Text(line),
        }
    }
}
impl InputLine {
    pub(crate) fn inline(text: SharedString, fragments: Vec<InlineFragment>) -> Self {
        let width = fragments.last().map_or(px(0.), |f| f.x + f.width);
        Self {
            len: text.len(),
            width,
            content: Content::Inline(fragments),
        }
    }
    pub(crate) fn x_for_index(&self, ix: usize) -> Pixels {
        match &self.content {
            Content::Text(line) => line.x_for_index(ix),
            Content::Inline(fragments) => {
                for f in fragments {
                    if ix < f.range.end {
                        return f.x
                            + f.text.as_ref().map_or(
                                if ix <= f.range.start { px(0.) } else { f.width },
                                |line| line.x_for_index(ix.saturating_sub(f.range.start)),
                            );
                    }
                }
                self.width
            }
        }
    }
    /// `x_for_index` for offsets asked in rising order, in one pass over the fragments and
    /// glyphs: the whitespace symbols of a long line cost one scan, not one per character.
    pub(crate) fn x_for_rising_index(&self) -> Box<dyn FnMut(usize) -> Pixels + '_> {
        match &self.content {
            Content::Text(line) => Box::new(char_marks::x_for_rising_index(line)),
            Content::Inline(fragments) => {
                let width = self.width;
                let mut current = 0;
                let mut shaped = None;
                Box::new(move |ix| {
                    while fragments.get(current).is_some_and(|f| ix >= f.range.end) {
                        current += 1;
                        shaped = None;
                    }
                    let Some(f) = fragments.get(current) else {
                        return width;
                    };
                    f.x + match &f.text {
                        Some(line) => shaped
                            .get_or_insert_with(|| char_marks::x_for_rising_index(line))(
                            ix.saturating_sub(f.range.start),
                        ),
                        None if ix <= f.range.start => px(0.),
                        None => f.width,
                    }
                })
            }
        }
    }
    pub(crate) fn closest_index_for_x(&self, x: Pixels) -> usize {
        match &self.content {
            Content::Text(line) => line.closest_index_for_x(x),
            Content::Inline(fragments) => {
                for f in fragments {
                    if x <= f.x + f.width {
                        return f.text.as_ref().map_or(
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
    pub(crate) fn index_for_x(&self, x: Pixels) -> Option<usize> {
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

    /// Token fragments without shaped text: 0..2 over 0..20 px, 2..5 over 20..50 px, then a
    /// 10 px gap, 5..6 over 60..70 px.
    fn tokens() -> InputLine {
        let fragment = |range: Range<usize>, x: f32, width: f32| InlineFragment {
            range,
            x: px(x),
            width: px(width),
            text: None,
        };
        InputLine::inline(
            "abcdef".into(),
            vec![fragment(0..2, 0., 20.), fragment(2..5, 20., 30.), fragment(5..6, 60., 10.)],
        )
    }

    /// x per offset, by hand: a token's start at its left edge, any offset inside it at its
    /// right edge, and past the last token the line's width.
    const TOKEN_XS: [(usize, f32); 9] =
        [(0, 0.), (1, 20.), (1, 20.), (2, 20.), (3, 50.), (4, 50.), (5, 60.), (6, 70.), (7, 70.)];

    #[test]
    fn token_offsets_place_at_their_tokens_edges() {
        let line = tokens();
        let xs: Vec<_> = TOKEN_XS.iter().map(|&(ix, _)| f32::from(line.x_for_index(ix))).collect();
        assert_eq!(xs, TOKEN_XS.map(|(_, x)| x));
    }

    #[test]
    fn rising_offsets_place_as_single_lookups_do() {
        let line = tokens();
        let mut x_at = line.x_for_rising_index();
        let xs: Vec<_> = TOKEN_XS.iter().map(|&(ix, _)| f32::from(x_at(ix))).collect();
        assert_eq!(xs, TOKEN_XS.map(|(_, x)| x));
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
                    InlineFragment { range: 0..3, x: px(0.), width: abc_width, text: Some(abc) },
                    InlineFragment { range: 3..6, x: abc_width, width: def_width, text: Some(def) },
                    InlineFragment { range: 6..7, x: abc_width + def_width, width: px(10.), text: None },
                ],
            );
            let single: Vec<_> = (0..=8).map(|ix| line.x_for_index(ix)).collect();
            let mut x_at = line.x_for_rising_index();
            let rising: Vec<_> = (0..=8).map(&mut x_at).collect();
            assert_eq!(rising, single);
        });
    }

    #[test]
    fn rising_offsets_may_skip_tokens() {
        let line = tokens();
        let mut x_at = line.x_for_rising_index();
        assert_eq!([0, 5, 7].map(|ix| f32::from(x_at(ix))), [0., 60., 70.]);
    }
}
