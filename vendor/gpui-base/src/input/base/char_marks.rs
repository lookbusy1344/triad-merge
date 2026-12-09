// Triad: new file. Unusual characters as badges and shaded spaces, and where whitespace
// symbols sit. See PATCHES.md.
//! Characters an application marks: a badge character draws as a box showing its code point,
//! `U+202E`, and a shaded one draws on a grey background.
//!
//! A badge character is shaped as spaces of its byte length, so the shaper gives it a width
//! and no bidirectional control reorders the text around it. Its glyphs then become one,
//! as wide as the badge, by moving every glyph after it to the right, as tab stops do. The
//! caret, hit testing and selection read glyph positions, so they follow.

use std::borrow::Cow;
use std::sync::Arc;

use gpui::{
    App, Corners, Hsla, LineLayout, Pixels, Point, ShapedGlyph, ShapedLine, ShapedRun,
    TextAlign, Window, fill, point, px, size,
};

use crate::theme::ActiveTheme as _;

/// How an application marks a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharMark {
    /// Draw a box showing the code point in place of the character.
    Badge,
    /// Draw the character on a grey background.
    Shade,
}

/// Which characters an application marks, and how.
pub type CharMarker = fn(char) -> Option<CharMark>;

/// Space between a badge's edge and its label.
const BADGE_PADDING: Pixels = px(2.);
/// Space between a badge or shade and the top and bottom of its row.
const MARK_INSET: Pixels = px(1.);
/// Corner radius of a badge.
const BADGE_RADIUS: Pixels = px(3.);
/// The opacity of the muted text colour behind a marked character.
const MARK_FILL_OPACITY: f32 = 0.25;

/// The fill behind a marked character and the colour of a badge's label: the muted text
/// colour at 25 % opacity, and the muted text colour.
pub fn char_mark_colours(cx: &App) -> (Hsla, Hsla) {
    let text = cx.theme().tokens.colors.muted_foreground;
    (text.opacity(MARK_FILL_OPACITY), text)
}

/// The label of `c`'s badge: `U+` and at least four upper-case hex digits.
pub(crate) fn badge_label(c: char) -> String {
    format!("U+{:04X}", u32::from(c))
}

/// The width of `c`'s badge, with each label character `digit` wide.
fn badge_width(c: char, digit: Pixels) -> Pixels {
    digit * badge_label(c).len() as f32 + BADGE_PADDING * 2.
}

/// The part of `text` whose characters are marked: all of it, less the CR of a CRLF ending.
/// `ends_line` is true only when LF follows this segment.
fn marked_part(text: &str, ends_line: bool) -> &str {
    if ends_line {
        text.strip_suffix('\r').unwrap_or(text)
    } else {
        text
    }
}

/// Whether `text` has a badge character. `ends_line` says whether a newline follows it.
pub(crate) fn has_badge(text: &str, marker: CharMarker, ends_line: bool) -> bool {
    marked_part(text, ends_line)
        .chars()
        .any(|c| marker(c) == Some(CharMark::Badge))
}

/// `text` as it is shaped: each badge character as spaces of its byte length. `ends_line`
/// says whether `text` ends its line.
pub(crate) fn masked(text: &str, marker: Option<CharMarker>, ends_line: bool) -> Cow<'_, str> {
    let Some(marker) = marker else {
        return Cow::Borrowed(text);
    };
    let part = marked_part(text, ends_line);
    let is_badge = |c: char| marker(c) == Some(CharMark::Badge);
    if !part.chars().any(is_badge) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for c in part.chars() {
        if is_badge(c) {
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
        } else {
            out.push(c);
        }
    }
    out.push_str(&text[part.len()..]);
    Cow::Owned(out)
}

/// `layout.x_for_index` for byte offsets asked for in rising order, in one pass over the
/// glyphs: a glyph before one offset is before every later one, so the scan never restarts.
pub(crate) fn x_for_rising_index(layout: &LineLayout) -> impl FnMut(usize) -> Pixels + '_ {
    let mut glyphs = layout.runs.iter().flat_map(|run| &run.glyphs).peekable();
    move |index| {
        while glyphs.next_if(|glyph| glyph.index < index).is_some() {}
        glyphs.peek().map_or(layout.width, |glyph| glyph.position.x)
    }
}

/// Each badge character of `text`: its byte range and the extra width its badge takes in
/// `layout`, shaped from [`masked`] text, with label characters `digit` wide.
fn badge_shifts(
    layout: &LineLayout,
    text: &str,
    marker: CharMarker,
    digit: Pixels,
) -> Vec<(usize, usize, Pixels)> {
    let mut x_at = x_for_rising_index(layout);
    text.char_indices()
        .filter(|&(_, c)| marker(c) == Some(CharMark::Badge))
        .map(|(ix, c)| {
            let end = ix + c.len_utf8();
            let start = x_at(ix);
            (ix, end, badge_width(c, digit) - (x_at(end) - start))
        })
        .collect()
}

/// `layout`, shaped from [`masked`] `text`, with each badge character one glyph as wide as
/// its badge. None when `text` has no badge character.
fn widened_layout(
    layout: &LineLayout,
    text: &str,
    marker: CharMarker,
    digit: Pixels,
) -> Option<LineLayout> {
    // Each badge's range and the extra width of the badges up to and including it.
    let badges: Vec<_> = badge_shifts(layout, text, marker, digit)
        .into_iter()
        .scan(px(0.), |through, (start, end, extra)| {
            *through += extra;
            Some((start, end, *through))
        })
        .collect();
    let &(_, _, total) = badges.last()?;
    // The glyph at a badge's start moves by the badges before it; a glyph at or past its end
    // also by the badge itself. Glyphs inside a badge go. Glyphs need not come in index
    // order, so each finds its badge by binary search.
    let shift_at = |index: usize| -> Option<Pixels> {
        let before = badges.partition_point(|&(start, _, _)| start < index);
        let Some(&(_, end, through)) = before.checked_sub(1).map(|last| &badges[last]) else {
            return Some(px(0.));
        };
        (index >= end).then_some(through)
    };
    let runs = layout
        .runs
        .iter()
        .map(|run| ShapedRun {
            font_id: run.font_id,
            glyphs: run
                .glyphs
                .iter()
                .filter_map(|glyph| {
                    shift_at(glyph.index).map(|shift| ShapedGlyph {
                        position: point(glyph.position.x + shift, glyph.position.y),
                        ..glyph.clone()
                    })
                })
                .collect(),
        })
        .collect();
    Some(LineLayout {
        font_size: layout.font_size,
        width: layout.width + total,
        ascent: layout.ascent,
        descent: layout.descent,
        runs,
        len: layout.len,
    })
}

/// Widen each badge character of `line`, shaped from [`masked`] `text`, to its badge.
pub(crate) fn widen(
    line: &mut ShapedLine,
    text: &str,
    marker: Option<CharMarker>,
    digit: Pixels,
    ends_line: bool,
) {
    let text = marked_part(text, ends_line);
    if let Some(layout) = marker.and_then(|marker| widened_layout(line, text, marker, digit)) {
        **line = Arc::new(layout);
    }
}

/// The layout of `text`, shaped from its [`masked`] text, with its badges widened.
pub(crate) fn widened(
    layout: Arc<LineLayout>,
    text: &str,
    marker: Option<CharMarker>,
    digit: Pixels,
    ends_line: bool,
) -> Arc<LineLayout> {
    let text = marked_part(text, ends_line);
    marker
        .and_then(|marker| widened_layout(&layout, text, marker, digit))
        .map_or(layout, Arc::new)
}

/// What a space draws as with whitespace shown.
pub const SPACE_SYMBOL: &str = "·";
/// What a tab starts with, with whitespace shown.
pub const TAB_SYMBOL: &str = "→";
/// What a carriage return that ends a line draws as, with whitespace shown.
pub const CARRIAGE_RETURN_SYMBOL: &str = "␍";
/// What follows a last line without a newline, with whitespace shown.
pub const NO_NEWLINE_SYMBOL: &str = "∅";

/// A whitespace symbol an editor paints with whitespace shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Symbol {
    Space,
    Tab,
    /// A carriage return that ends the line.
    CarriageReturn,
    /// The end of a last line without a newline.
    NoNewline,
}

/// How a visual line's text ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineEnd {
    /// The line goes on on the next visual line.
    Wrapped,
    /// The line ends in a newline, or is an editor's only line.
    Newline,
    /// The line is the text's last and has no newline.
    NoNewline,
}

/// The whitespace symbols of `text`, laid out from its [`masked`] text with `x_for_index`
/// giving the x of each byte, asked in rising order so it can scan the glyphs once: each
/// symbol, the x of its left edge and, for a tab, the width of the tab's cell, which clips
/// its symbol. A space's symbol, `space_width` wide, sits in the
/// middle of the space; a tab's and a carriage return's at their start. The no-newline
/// symbol follows the text, and the carriage return's symbol, `return_width` wide, when one
/// ends it. A carriage return inside the line is a badge, not whitespace.
pub(crate) fn whitespace_symbols(
    mut x_for_index: impl FnMut(usize) -> Pixels,
    text: &str,
    end: LineEnd,
    space_width: Pixels,
    return_width: Pixels,
) -> Vec<(Symbol, Pixels, Option<Pixels>)> {
    let body = marked_part(text, end == LineEnd::Newline);
    let mut symbols: Vec<_> = body
        .char_indices()
        .filter_map(|(ix, c)| {
            let start = x_for_index(ix);
            match c {
                ' ' => {
                    let end = x_for_index(ix + c.len_utf8());
                    Some((Symbol::Space, (start + end - space_width) / 2., None))
                }
                '\t' => {
                    let end = x_for_index(ix + c.len_utf8());
                    Some((Symbol::Tab, start, Some(end - start)))
                }
                _ => None,
            }
        })
        .collect();
    let carriage_return = (body.len() < text.len()).then(|| x_for_index(body.len()));
    let mut after = x_for_index(text.len());
    if let Some(x) = carriage_return {
        symbols.push((Symbol::CarriageReturn, x, None));
        after = after.max(x + return_width);
    }
    if end == LineEnd::NoNewline {
        symbols.push((Symbol::NoNewline, after, None));
    }
    symbols
}

/// A marked character as it paints on one visual line.
#[derive(Clone)]
pub(crate) struct MarkPaint {
    /// The visual line of the logical line it sits on.
    pub(crate) line_index: usize,
    pub(crate) x: Pixels,
    pub(crate) width: Pixels,
    /// A badge's shaped label; none for a shaded character.
    pub(crate) label: Option<ShapedLine>,
}

/// The marked characters of visual line `line_index`, `text` laid out as `line`.
pub(crate) fn marks_of(
    line: &ShapedLine,
    text: &str,
    line_index: usize,
    marker: Option<CharMarker>,
    ends_line: bool,
    mut shape_label: impl FnMut(String) -> ShapedLine,
) -> Vec<MarkPaint> {
    let Some(marker) = marker else {
        return Vec::new();
    };
    let mut x_at = x_for_rising_index(line);
    marked_part(text, ends_line)
        .char_indices()
        .filter_map(|(ix, c)| {
            let mark = marker(c)?;
            let x = x_at(ix);
            let width = x_at(ix + c.len_utf8()) - x;
            let label = (mark == CharMark::Badge).then(|| shape_label(badge_label(c)));
            Some(MarkPaint { line_index, x, width, label })
        })
        .collect()
}

/// Paint the fills of `marks`, each visual line `line_height` high and offset by `indent`.
pub(crate) fn paint_fills(
    marks: &[MarkPaint],
    pos: Point<Pixels>,
    line_height: Pixels,
    indent: impl Fn(usize) -> Pixels,
    colour: Hsla,
    window: &mut Window,
) {
    for mark in marks {
        let origin = point(
            pos.x + indent(mark.line_index) + mark.x,
            pos.y + line_height * mark.line_index as f32 + MARK_INSET,
        );
        let radius = if mark.label.is_some() { BADGE_RADIUS } else { px(0.) };
        let bounds = gpui::Bounds::new(origin, size(mark.width, line_height - MARK_INSET * 2.));
        window.paint_quad(fill(bounds, colour).corner_radii(Corners::all(radius)));
    }
}

/// Paint the labels of `marks`' badges, as [`paint_fills`] places them.
pub(crate) fn paint_labels(
    marks: &[MarkPaint],
    pos: Point<Pixels>,
    line_height: Pixels,
    indent: impl Fn(usize) -> Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    for mark in marks {
        let Some(label) = &mark.label else {
            continue;
        };
        let origin = point(
            pos.x + indent(mark.line_index) + mark.x + BADGE_PADDING,
            pos.y + line_height * mark.line_index as f32,
        );
        _ = label.paint(origin, line_height, TextAlign::Left, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{FontId, GlyphId};

    const ADVANCE: f32 = 10.;
    const RLO: char = '\u{202E}';

    fn marker(c: char) -> Option<CharMark> {
        match c {
            '\u{202E}' | '\u{200B}' | '\u{E0041}' => Some(CharMark::Badge),
            '\u{A0}' => Some(CharMark::Shade),
            _ => None,
        }
    }

    /// A line shaped from `text`, every character one glyph `ADVANCE` wide.
    fn layout(text: &str) -> LineLayout {
        let glyphs: Vec<_> = text
            .char_indices()
            .enumerate()
            .map(|(n, (index, _))| ShapedGlyph {
                id: GlyphId(0),
                position: point(px(n as f32 * ADVANCE), px(0.)),
                index,
                is_emoji: false,
            })
            .collect();
        LineLayout {
            font_size: px(10.),
            width: px(glyphs.len() as f32 * ADVANCE),
            ascent: px(8.),
            descent: px(2.),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs: gpui::ShapedGlyphs::from_vec(glyphs),
            }],
            len: text.len(),
        }
    }

    fn glyphs(layout: &LineLayout) -> Vec<(usize, f32)> {
        layout.runs[0]
            .glyphs
            .iter()
            .map(|glyph| (glyph.index, f32::from(glyph.position.x)))
            .collect()
    }

    fn cr_marker(c: char) -> Option<CharMark> {
        (c == '\r').then_some(CharMark::Badge).or_else(|| marker(c))
    }

    #[test]
    fn a_badge_character_is_shaped_as_spaces_of_its_length() {
        let text = format!("a{RLO}b\u{A0}");
        assert_eq!(masked(&text, Some(marker), true), "a   b\u{A0}");
        assert!(matches!(masked("ab\u{A0}", Some(marker), true), Cow::Borrowed(_)));
        assert!(matches!(masked(&text, None, true), Cow::Borrowed(_)));
    }

    #[test]
    fn a_carriage_return_that_ends_the_line_is_not_marked() {
        assert_eq!(masked("a\rb\r", Some(cr_marker), true), "a b\r");
        assert_eq!(masked("a\rb\r", Some(cr_marker), false), "a b ");
        assert!(matches!(masked("ab\r", Some(cr_marker), true), Cow::Borrowed(_)));
    }

    #[test]
    fn a_badge_is_as_wide_as_its_label_and_padding() {
        // U+202E is six characters of 10 px, with 2 px each side.
        assert_eq!(badge_width(RLO, px(ADVANCE)), px(64.));
        assert_eq!(badge_width('\u{E0041}', px(ADVANCE)), px(74.));
    }

    #[test]
    fn a_badge_character_becomes_one_glyph_as_wide_as_its_badge() {
        // a at 0; RLO shaped as three spaces at 10, 20, 30; b at 40. The badge is 64 px, so
        // b moves to 10 + 64.
        let text = format!("a{RLO}b");
        let widened = widened_layout(&layout(&masked(&text, Some(marker), true)), &text, marker, px(ADVANCE))
            .unwrap();
        assert_eq!(glyphs(&widened), [(0, 0.), (1, 10.), (4, 74.)]);
        assert_eq!(widened.width, px(84.));
        assert_eq!(widened.x_for_index(4) - widened.x_for_index(1), px(64.));
    }

    #[test]
    fn badges_in_a_row_each_take_their_width() {
        // Two badges of 64 px from 0, then x at 128.
        let text = format!("{RLO}\u{200B}x");
        let widened = widened_layout(&layout(&masked(&text, Some(marker), true)), &text, marker, px(ADVANCE))
            .unwrap();
        assert_eq!(glyphs(&widened), [(0, 0.), (3, 64.), (6, 128.)]);
    }

    /// `layout(text)` with its glyphs split into two runs, the second from glyph `split`.
    fn layout_in_two_runs(text: &str, split: usize) -> LineLayout {
        let mut layout = layout(text);
        // Published GPUI has no `ShapedGlyphs::split_off`.
        let mut first = std::mem::take(&mut layout.runs[0].glyphs).into_vec();
        let second = first.split_off(split);
        layout.runs[0].glyphs = gpui::ShapedGlyphs::from_vec(first);
        layout.runs.push(ShapedRun {
            font_id: FontId(1),
            glyphs: gpui::ShapedGlyphs::from_vec(second),
        });
        layout
    }

    #[test]
    fn badges_across_runs_shift_each_glyph_by_the_badges_before_it() {
        // Bytes: RLO 0..3, x 3, U+E0041 4..8, y 8, U+200B 9..12, z 12; one glyph per byte
        // shaped. The badges are 64, 74 and 64 px for 30, 40 and 30 px shaped: 34 px more
        // each. Badge 1 spans 0..64, x 64, badge 2 74..148, y 148, badge 3 158..222, z 222.
        let text = format!("{RLO}x\u{E0041}y\u{200B}z");
        let shaped = layout_in_two_runs(&masked(&text, Some(marker), true), 5);
        let widened = widened_layout(&shaped, &text, marker, px(ADVANCE)).unwrap();
        let positions: Vec<Vec<(usize, f32)>> = widened
            .runs
            .iter()
            .map(|run| run.glyphs.iter().map(|g| (g.index, f32::from(g.position.x))).collect())
            .collect();
        assert_eq!(positions, [vec![(0, 0.), (3, 64.), (4, 74.)], vec![(8, 148.), (9, 158.), (12, 222.)]]);
        assert_eq!(widened.width, px(232.));
    }

    #[test]
    fn a_click_inside_a_badge_lands_at_one_of_its_ends() {
        let text = format!("a{RLO}b");
        let widened = widened_layout(&layout(&masked(&text, Some(marker), true)), &text, marker, px(ADVANCE))
            .unwrap();
        // The badge spans 10..74; 20 is nearer its start, 70 nearer its end.
        assert_eq!(widened.closest_index_for_x(px(20.)), 1);
        assert_eq!(widened.closest_index_for_x(px(70.)), 4);
    }

    // Triad: whitespace symbols.

    /// Symbols 4 px wide: a space's sits 3 px into its 10 px.
    const SYMBOL: f32 = 4.;

    fn symbols(text: &str, end: LineEnd) -> Vec<(Symbol, f32)> {
        let shaped = layout(&masked(text, Some(marker), end != LineEnd::Wrapped));
        whitespace_symbols(x_for_rising_index(&shaped), text, end, px(SYMBOL), px(SYMBOL))
            .into_iter()
            .map(|(symbol, x, _)| (symbol, f32::from(x)))
            .collect()
    }

    #[test]
    fn a_space_symbol_sits_in_the_middle_of_its_space_and_a_tab_symbol_at_its_start() {
        assert_eq!(
            symbols("a b\tc", LineEnd::Newline),
            [(Symbol::Space, 13.), (Symbol::Tab, 30.)]
        );
        // The tab's cell, one 10 px glyph here, clips its symbol.
        let shaped = layout("a b\tc");
        let cells: Vec<_> = whitespace_symbols(
            x_for_rising_index(&shaped),
            "a b\tc",
            LineEnd::Newline,
            px(SYMBOL),
            px(SYMBOL),
        )
        .into_iter()
        .map(|(_, _, cell)| cell)
        .collect();
        assert_eq!(cells, [None, Some(px(10.))]);
    }

    #[test]
    fn a_badge_shaped_as_spaces_shows_no_space_symbols() {
        assert_eq!(symbols(&format!("{RLO} "), LineEnd::Newline), [(Symbol::Space, 33.)]);
    }

    #[test]
    fn a_carriage_return_that_ends_the_line_shows_its_symbol() {
        assert_eq!(symbols("ab\r", LineEnd::Newline), [(Symbol::CarriageReturn, 20.)]);
        // On a visual line that wraps, the `\r` is not the line's end.
        assert!(symbols("ab\r", LineEnd::Wrapped).is_empty());
    }

    #[test]
    fn the_no_newline_symbol_follows_the_text_and_its_carriage_return() {
        assert_eq!(symbols("ab", LineEnd::NoNewline), [(Symbol::NoNewline, 20.)]);
        // A standalone CR is content, not a CRLF whitespace symbol. The fixture's
        // glyph occupies 20..30, so the missing-newline mark follows it.
        assert_eq!(
            symbols("ab\r", LineEnd::NoNewline),
            [(Symbol::NoNewline, 30.)]
        );
        assert!(symbols("ab", LineEnd::Newline).is_empty());
        // The CRLF symbol width does not move a standalone CR's final mark.
        let shaped = layout("ab\r");
        let wide = whitespace_symbols(x_for_rising_index(&shaped), "ab\r", LineEnd::NoNewline, px(SYMBOL), px(15.));
        assert_eq!(wide.last(), Some(&(Symbol::NoNewline, px(30.), None)));
    }

    #[test]
    fn a_line_without_badges_is_left_alone() {
        let text = "ab\u{A0}";
        assert!(widened_layout(&layout(text), text, marker, px(ADVANCE)).is_none());
    }
}
