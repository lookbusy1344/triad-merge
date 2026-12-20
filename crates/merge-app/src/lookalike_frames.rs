//! The marks on lookalike characters (spec §5): a 1 px frame in the `color-lookalike`
//! colour, as VS Code frames its ambiguous characters, over a translucent fill of it. The fill
//! keeps the mark visible on the diff tints. A line's marks depend on that line alone
//! ([`Marking`]), so each pane finds the marks of the lines it shows. [`EditorFrames`] keeps
//! an editor's frames for the lines near its viewport. A mark names its character and the
//! ASCII it looks like in a tooltip in the top panes, and in the hover of the editors.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{Viewport, ViewportObserver};
use gpui_kit::component::input::{
    EditorState, HoverProvider, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
    Rope, RopeExt as _,
};
use gpui_kit::{
    App, BorderStyle, Bounds, ElementId, Entity, Hsla, InteractiveText, IntoElement, Pixels, Point,
    SharedString, Styled as _, StyledText, Task, TextLayout, WeakEntity, Window, canvas, outline,
    point, px,
};
use merge_core::lookalike;
use merge_view::lookalikes::Marking;

use crate::{strings, tooltip};

/// How far a frame stands out from its character on each side, as the editors' frames do.
const FRAME_PAD: Pixels = px(1.);

/// The opacity of the fill inside a frame. The text shows through a fill that lies over it.
const FILL_OPACITY: f32 = 0.5;

/// The marking of a window whose file names give `language`; none while the
/// `mark-lookalikes` setting is off.
pub(crate) fn marking(
    on: bool,
    language: Option<merge_syntax::language::Language>,
) -> Option<Marking> {
    on.then(|| Marking::of(language))
}

/// The marks of line `line` of `text`, in bytes of the text. A line of
/// [`Viewport::LONG_LINE_BYTES`] or more gives the marks of the parts that `bytes` touches,
/// in bytes of the line, and reads only those parts. A shorter line gives all its marks.
fn line_marks(
    marking: Marking,
    text: &Rope,
    line: usize,
    bytes: &Range<usize>,
) -> Vec<Range<usize>> {
    let start = text.line_start_offset(line);
    let line_len = text.line_end_offset(line) - start;
    let bytes = if line_len < Viewport::LONG_LINE_BYTES { 0..line_len } else { bytes.clone() };
    let held = lookalike::window(line_len, bytes.clone());
    let from = text.floor_char_boundary(start + held.start);
    let to = text.ceil_char_boundary(start + held.end);
    let content = text.slice(from..to);
    if content.chunks().all(str::is_ascii) {
        return Vec::new();
    }
    marking
        .in_window(&Cow::from(content), from - start, line_len, bytes)
        .map(|marked| start + marked.start..start + marked.end)
        .collect()
}

/// `bytes` of a long line, and as many bytes again on each side, at least a part of the
/// lookalike rule: a scroll sideways of less than a screen stays inside them.
fn widened(bytes: &Range<usize>) -> Range<usize> {
    let margin = bytes.len().max(lookalike::PART_BYTES);
    bytes.start.saturating_sub(margin)..bytes.end + margin
}

/// The bytes the editor holds marks for, around the viewport.
struct Loaded {
    /// The runs of lines, in order and apart.
    lines: Vec<Range<usize>>,
    /// The bytes of each long line among them, in line order.
    long_lines: Vec<(usize, Range<usize>)>,
}

impl Loaded {
    /// Whether the marks of `viewport` are all held.
    fn covers(&self, viewport: &Viewport) -> bool {
        let lines = viewport.lines.iter().all(|run| {
            self.lines.iter().any(|held| held.start <= run.start && run.end <= held.end)
        });
        lines
            && viewport.long_lines.iter().all(|(line, shown)| {
                let at = self.long_lines.partition_point(|(held, _)| held < line);
                self.long_lines.get(at).is_some_and(|(held, bytes)| {
                    held == line && bytes.start <= shown.start && shown.end <= bytes.end
                })
            })
    }
}

/// What an editor's frames know, shared with its viewport observer.
#[derive(Default)]
struct Marks {
    /// What the editor showed at its last layout.
    viewport: Option<Viewport>,
    /// What the editor holds marks for.
    loaded: Option<Loaded>,
}

type Shared = Rc<RefCell<Marks>>;

/// The frames and fills of one editor, in one colour.
#[derive(Clone)]
struct Painter {
    editor: WeakEntity<EditorState>,
    marking: Marking,
    /// Made before `frames`, so that the editor paints the fills under them.
    fills: RangeDecorationCollection,
    frames: RangeDecorationCollection,
    colour: Hsla,
}

impl Painter {
    /// Give the editor the marks of the lines [`near`] the runs of `viewport`. A long line
    /// gets the marks [`widened`] around its shown bytes. A long line near the viewport that
    /// it does not show takes the shown bytes of the first long line, as the text scrolls
    /// sideways as one, or the start of the line.
    fn load(&self, marks: &mut Marks, viewport: &Viewport, cx: &mut App) {
        let marking = self.marking;
        let Ok((loaded, shown)) = self.editor.read_with(cx, |state, _| {
            let text = state.text();
            let lines = near(&viewport.lines, text.lines_len());
            let other = viewport
                .long_lines
                .first()
                .map_or(0..Viewport::LONG_LINE_BYTES, |(_, bytes)| bytes.clone());
            let mut long_lines = Vec::new();
            let mut shown = Vec::new();
            for line in lines.iter().flat_map(Clone::clone) {
                let length = text.line_end_offset(line) - text.line_start_offset(line);
                let bytes = if length < Viewport::LONG_LINE_BYTES {
                    0..length
                } else {
                    let at = viewport.long_lines.partition_point(|(held, _)| *held < line);
                    let bytes = match viewport.long_lines.get(at) {
                        Some((held, bytes)) if *held == line => widened(bytes),
                        _ => widened(&other),
                    };
                    long_lines.push((line, bytes.clone()));
                    bytes
                };
                shown.extend(line_marks(marking, text, line, &bytes));
            }
            (Loaded { lines, long_lines }, shown)
        }) else {
            return;
        };
        let fill = self.colour.opacity(FILL_OPACITY);
        self.fills.set(decorations(&shown, RangeDecorationStyle::Fill, fill), cx);
        self.frames.set(decorations(&shown, RangeDecorationStyle::Frame, self.colour), cx);
        marks.loaded = Some(loaded);
    }

    /// The observer that loads the marks near each new viewport.
    fn observer(self, shared: Shared) -> ViewportObserver {
        Rc::new(move |viewport, cx| {
            let mut marks = shared.borrow_mut();
            if !marks.loaded.as_ref().is_some_and(|loaded| loaded.covers(viewport)) {
                self.load(&mut marks, viewport, cx);
            }
            marks.viewport = Some(viewport.clone());
        })
    }
}

/// The lines whose marks an editor holds while it shows the runs `viewport`, in a text of
/// `count` lines: each run and as many lines again above and below it, joined where they
/// meet. A scroll of less than a screen stays inside them, and an edit finds the marks of
/// these lines alone. Hidden lines between runs hold none, so a folded text holds no more
/// than three times the lines it shows.
fn near(viewport: &[Range<usize>], count: usize) -> Vec<Range<usize>> {
    let mut lines: Vec<Range<usize>> = Vec::with_capacity(viewport.len());
    for run in viewport {
        let margin = run.len();
        let wide = run.start.saturating_sub(margin).min(count)..(run.end + margin).min(count);
        match lines.last_mut() {
            Some(last) if wide.start <= last.end => last.end = last.end.max(wide.end),
            _ => lines.push(wide),
        }
    }
    lines
}

/// The lookalike frames of one editor. The editor holds only the frames [`near`] the lines
/// it shows, so the cost of each layout and each edit follows the size of the window, not
/// the size of the text or the count of its marks.
pub(crate) struct EditorFrames {
    /// None while the setting is off.
    painter: Option<Painter>,
    shared: Shared,
}

impl EditorFrames {
    /// The frames of `editor` in `colour`, marked by `marking`; none while it is none. The
    /// editor's hover names the marked characters.
    pub(crate) fn new(
        editor: &Entity<EditorState>,
        marking: Option<Marking>,
        colour: Hsla,
        cx: &mut App,
    ) -> Self {
        let shared = Shared::default();
        let painter = marking.map(|marking| {
            editor.update(cx, |state, cx| {
                let painter = Painter {
                    editor: editor.downgrade(),
                    marking,
                    fills: state.create_range_decorations_collection(vec![], cx),
                    frames: state.create_range_decorations_collection(vec![], cx),
                    colour,
                };
                state.lsp_mut().hover_provider = Some(Rc::new(Hover(marking)));
                state.set_viewport_observer(painter.clone().observer(Rc::clone(&shared)));
                painter
            })
        });
        Self { painter, shared }
    }

    /// Find the frames of the lines near the viewport again. Call it after each change to
    /// the editor's text.
    pub(crate) fn refresh(&self, cx: &mut App) {
        let Some(painter) = &self.painter else {
            return;
        };
        let mut marks = self.shared.borrow_mut();
        if let Some(viewport) = marks.viewport.clone() {
            painter.load(&mut marks, &viewport, cx);
        }
    }

    /// The marking of the frames; none while the setting is off.
    pub(crate) fn marking(&self) -> Option<Marking> {
        self.painter.as_ref().map(|painter| painter.marking)
    }

    /// The bytes the frames that the editor holds cover now.
    pub(crate) fn ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.painter.as_ref().map_or_default(|painter| painter.frames.get_ranges(cx))
    }
}

/// The hover of an editor: the name of the marked character under the pointer.
struct Hover(Marking);

impl HoverProvider for Hover {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<Option<lsp_types::Hover>>> {
        let line = text.offset_to_position(offset).line as usize;
        let at = offset - text.line_start_offset(line);
        let marks = line_marks(self.0, text, line, &(at..at + 1));
        let mark = marks.into_iter().find(|mark| mark.contains(&offset));
        let hover = mark.and_then(|mark| {
            let named = strings::lookalike_character(text.char_at(mark.start)?)?;
            Some(lsp_types::Hover {
                contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                    kind: lsp_types::MarkupKind::Markdown,
                    value: markdown_escaped(&named),
                }),
                range: Some(lsp_types::Range::new(
                    text.offset_to_position(mark.start),
                    text.offset_to_position(mark.end),
                )),
            })
        });
        Task::ready(Ok(hover))
    }
}

/// `text` with each ASCII punctuation mark escaped, so that Markdown shows it as it is.
fn markdown_escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// The tooltip of the mark under byte `index` of `text`, a line that `marks` mark; none
/// between marks.
fn tooltip_at(text: &str, marks: &[Range<usize>], index: usize) -> Option<SharedString> {
    let mark = marks.iter().find(|mark| mark.contains(&index))?;
    strings::lookalike_character(text.get(mark.clone())?.chars().next()?)
}

/// `styled`, the line `text` of a top pane, with a tooltip over each of its `marks`.
pub(crate) fn with_tooltips(
    id: impl Into<ElementId>,
    text: SharedString,
    styled: StyledText,
    marks: Vec<Range<usize>>,
) -> InteractiveText {
    InteractiveText::new(id, styled).tooltip(move |index, window, cx| {
        tooltip_at(&text, &marks, index).map(|named| tooltip::tooltip(named).build(window, cx))
    })
}

/// One decoration in `style` and `colour` on each of `marks`.
fn decorations(
    marks: &[Range<usize>],
    style: RangeDecorationStyle,
    colour: Hsla,
) -> Vec<RangeDecoration> {
    marks
        .iter()
        .map(|bytes| RangeDecoration::new(bytes.clone()).with_style(style).with_color(colour))
        .collect()
}

/// The marks on `characters`, in bytes of the text `layout` lays out on one line. It paints
/// over the text and its tints, so it must come after the text in the element tree.
pub(crate) fn text_frames(
    layout: TextLayout,
    characters: Vec<Range<usize>>,
    colour: Hsla,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            let height = layout.line_height();
            for (start, end) in frame_corners(&layout, &characters) {
                let corners = Bounds::from_corners(
                    point(start.x - FRAME_PAD, start.y),
                    point(end.x + FRAME_PAD, start.y + height),
                );
                let mark = outline(corners, colour, BorderStyle::Solid)
                    .background(colour.opacity(FILL_OPACITY));
                window.paint_quad(mark);
            }
        },
    )
    .absolute()
    .size_full()
}

/// The top left of the start and of the end of each of `characters` in `layout`. A line
/// without wraps and with its glyphs and `characters` in byte order takes one pass over its
/// glyphs. Any other text looks up each end from the start of its line.
fn frame_corners(
    layout: &TextLayout,
    characters: &[Range<usize>],
) -> Vec<(Point<Pixels>, Point<Pixels>)> {
    let lines = layout.line_layouts();
    if let [line] = lines.as_slice()
        && line.wrap_boundaries.is_empty()
    {
        let unwrapped = &line.unwrapped_layout;
        let glyphs = || unwrapped.runs.iter().flat_map(|run| run.glyphs.iter());
        let in_order = glyphs().is_sorted_by_key(|glyph| glyph.index)
            && characters.is_sorted_by_key(|bytes| bytes.start);
        if in_order {
            let origin = layout.bounds().origin;
            let first = glyphs().next().map_or(unwrapped.width, |glyph| glyph.position.x);
            let at = |x: Pixels| point(origin.x + x - first, origin.y);
            let glyphs = glyphs().map(|glyph| (glyph.index, glyph.position.x));
            return frame_xs(glyphs, unwrapped.width, characters)
                .into_iter()
                .map(|(start, end)| (at(start), at(end)))
                .collect();
        }
    }
    characters
        .iter()
        .filter_map(|bytes| {
            Some((layout.position_for_index(bytes.start)?, layout.position_for_index(bytes.end)?))
        })
        .collect()
}

/// The x of the start and of the end of each of `characters`, in byte order, on a line of
/// `width` whose `glyphs`, `(byte, x)`, come in byte order. A byte lies at the first glyph at
/// or after it, and at `width` past the last one.
fn frame_xs(
    glyphs: impl IntoIterator<Item = (usize, Pixels)>,
    width: Pixels,
    characters: &[Range<usize>],
) -> Vec<(Pixels, Pixels)> {
    let mut glyphs = glyphs.into_iter().peekable();
    let mut x_at = |byte: usize| {
        while glyphs.next_if(|&(index, _)| index < byte).is_some() {}
        glyphs.peek().map_or(width, |&(_, x)| x)
    };
    characters.iter().map(|bytes| (x_at(bytes.start), x_at(bytes.end))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(clippy::single_range_in_vec_init, reason = "a line can hold one mark")]
    fn each_end_lies_at_the_first_glyph_at_or_after_it() {
        // `aа-b`: a at 0 (x 0), Cyrillic а at 1..3 (x 7), - at 3 (x 14), b at 4 (x 21).
        let glyphs = [(0, px(0.)), (1, px(7.)), (3, px(14.)), (4, px(21.))];
        let width = px(28.);
        assert_eq!(frame_xs(glyphs, width, &[1..3]), [(px(7.), px(14.))]);
        assert_eq!(frame_xs(glyphs, width, &[0..1, 1..3]), [(px(0.), px(7.)), (px(7.), px(14.))]);
        // A mark that ends the line ends at its width. A byte past the text lies there too.
        assert_eq!(frame_xs(glyphs, width, &[4..5]), [(px(21.), width)]);
        assert_eq!(frame_xs(glyphs, width, &[9..10]), [(width, width)]);
        assert_eq!(frame_xs([], width, &[0..1]), [(width, width)]);
    }

    #[gpui_kit::test]
    fn one_pass_corners_match_a_lookup_of_each_end(cx: &mut gpui_kit::TestAppContext) {
        // `xаy a – b о`: Cyrillic а at 1..3, the en dash at 7..10, Cyrillic о at 13..15.
        let styled = StyledText::new("x\u{0430}y a \u{2013} b \u{043E}");
        let layout = styled.layout().clone();
        let cx = cx.add_empty_window();
        let space = gpui_kit::size(px(800.), px(100.));
        cx.draw(point(px(10.), px(20.)), space, |_, _| styled);
        let marks = [1..3, 7..10, 13..15];
        let lookups: Vec<_> = marks
            .iter()
            .map(|bytes| {
                let at = |byte| layout.position_for_index(byte).expect("the byte is laid out");
                (at(bytes.start), at(bytes.end))
            })
            .collect();
        assert_eq!(lookups[0].0.y, px(20.), "the text lies at the origin it is drawn at");
        assert_eq!(frame_corners(&layout, &marks), lookups);
    }

    #[test]
    fn markdown_escapes_each_ascii_punctuation_mark() {
        assert_eq!(
            markdown_escaped("\u{0430} (U+0430) *_`a"),
            "\u{0430} \\(U\\+0430\\) \\*\\_\\`a"
        );
    }

    #[test]
    fn a_tooltip_names_the_mark_under_the_pointer() {
        // `is_\u{0430}d\u{043E}`: \u{0430} at bytes 3..5, \u{043E} at 6..8.
        let text = "is_\u{0430}d\u{043E}";
        let marks = [3..5, 6..8];
        let a = "U+0430 CYRILLIC SMALL LETTER A, not ASCII a";
        let o = "U+043E CYRILLIC SMALL LETTER O, not ASCII o";
        assert_eq!(tooltip_at(text, &marks, 3).as_deref(), Some(a));
        assert_eq!(tooltip_at(text, &marks, 4).as_deref(), Some(a));
        assert_eq!(tooltip_at(text, &marks, 6).as_deref(), Some(o));
        assert_eq!([2, 5, 8].map(|index| tooltip_at(text, &marks, index)), [None, None, None]);
    }
}
