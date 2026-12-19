//! The marks on lookalike characters (spec §5): a 1 px frame in the `color-lookalike`
//! colour, as VS Code frames its ambiguous characters, over a translucent fill of it. The fill
//! keeps the mark visible on the diff tints. [`Finder`] finds the marks
//! of a text off the UI thread. [`EditorFrames`] keeps an editor's frames: it finds them
//! again a short time after each change to the text, and until they land the editor moves
//! the old frames with its edits. A mark names its character and the ASCII it looks like in
//! a tooltip in the top panes, and in the hover of the editors. The status bar counts the
//! marks.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui_kit::base::input::ViewportObserver;
use gpui_kit::component::input::{
    EditorState, HoverProvider, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
    Rope, RopeExt as _,
};
use gpui_kit::{
    App, AppContext as _, BorderStyle, Bounds, Context, ElementId, Entity, Hsla,
    InteractiveElement as _, InteractiveText, IntoElement, ParentElement as _, Pixels, Point, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, Task,
    TestSupportExt as _, TextLayout, WeakEntity, Window, canvas, div, outline, point, px,
};
use merge_core::text::Text;
use merge_syntax::language::Language;
use merge_syntax::syntax::{Grammar, SharedCheck};
use merge_view::lookalikes::Lookalikes;

use crate::window::{LOOKALIKE_COUNT_ID, LOOKALIKE_UNCHECKED_ID};
use crate::{strings, syntax, tooltip};

/// How far a frame stands out from its character on each side, as the editors' frames do.
const FRAME_PAD: Pixels = px(1.);

/// The opacity of the fill inside a frame. The text shows through a fill that lies over it.
const FILL_OPACITY: f32 = 0.5;

/// How long an editor's text rests before its marks are found again.
const SETTLE: Duration = Duration::from_millis(100);

/// Finds a window's lookalike characters. Clones share the grammar, which loads on first use.
#[derive(Clone)]
pub(crate) struct Finder {
    /// The language of code whose comments and strings keep punctuation unmarked; none for
    /// prose and plain text, which mark no punctuation.
    code: Option<Language>,
    grammar: Arc<OnceLock<Option<Arc<Grammar>>>>,
}

impl Finder {
    /// The finder of a window whose file names give `language`; none while the
    /// `mark-lookalikes` setting is off.
    pub(crate) fn new(on: bool, language: Option<Language>) -> Option<Self> {
        on.then(|| Self {
            code: language.filter(|language| !language.is_prose()),
            grammar: Arc::default(),
        })
    }

    /// The marks of `text`. Slow: run it off the UI thread.
    pub(crate) fn find(&self, text: &Text) -> Lookalikes {
        if text.content().is_ascii() {
            return Lookalikes::default();
        }
        Lookalikes::find(text, self.grammar().as_deref())
    }

    /// The grammar of the language of code, built at its first use. None for prose and
    /// plain text, and when it does not build.
    fn grammar(&self) -> Option<Arc<Grammar>> {
        self.code.and_then(|language| {
            self.grammar
                .get_or_init(|| {
                    syntax::grammar(language)
                        .inspect_err(|error| {
                            tracing::warn!(%error, "lookalike punctuation is not marked");
                        })
                        .ok()
                })
                .clone()
        })
    }

    /// The marks of the text of `check`, whose chunks the colours of the text share. Slow:
    /// run it off the UI thread.
    pub(crate) fn find_shared(&self, check: &SharedCheck) -> Lookalikes {
        if check.text().content().is_ascii() {
            return Lookalikes::default();
        }
        Lookalikes::find_shared(check, self.grammar().as_deref())
    }

    /// The marks of `text`. Slow: run it off the UI thread.
    pub(crate) fn find_in_side(&self, text: &merge_core::diff2::Rope) -> Lookalikes {
        if text.chunks().all(str::is_ascii) {
            return Lookalikes::default();
        }
        self.find(&Text::from_utf8(text.to_string()))
    }

    /// The marks of `text`, in bytes of the text. Slow: run it off the UI thread.
    fn find_in_rope(&self, text: &Rope) -> Found {
        if text.chunks().all(str::is_ascii) {
            return Found::default();
        }
        let found = self.find(&Text::from_utf8(text.to_string()));
        Found {
            marks: found.bytes().collect(),
            punctuation_unchecked: found.punctuation_unchecked().is_some(),
        }
    }
}

/// What a search of an editor's text finds.
#[derive(Default)]
pub(crate) struct Found {
    /// Each mark, in bytes of the text, in byte order.
    pub(crate) marks: Vec<Range<usize>>,
    /// Whether the search leaves punctuation unchecked in text that does not parse.
    pub(crate) punctuation_unchecked: bool,
}

/// What an editor's frames know, shared with its hover and its viewport observer.
#[derive(Default)]
struct Marks {
    /// Each mark as the last search found it, in byte order.
    found: Vec<Range<usize>>,
    /// The runs of buffer lines the editor showed at its last layout, in order.
    viewport: Option<Vec<Range<usize>>>,
    /// The runs of lines whose marks the editor holds, in order and apart.
    loaded: Option<Vec<Range<usize>>>,
    /// Whether the text changed after the last search. Until the next search lands, `found`
    /// and `loaded` are old, and the editor moves the frames it holds with each edit.
    stale: bool,
    /// Whether the last search left punctuation unchecked.
    punctuation_unchecked: bool,
}

type Shared = Rc<RefCell<Marks>>;

/// The frames and fills of one editor, in one colour.
#[derive(Clone)]
struct Painter {
    editor: WeakEntity<EditorState>,
    /// Made before `frames`, so that the editor paints the fills under them.
    fills: RangeDecorationCollection,
    frames: RangeDecorationCollection,
    colour: Hsla,
}

impl Painter {
    /// Give the editor the marks of the lines [`near`] the runs of `viewport`.
    fn load(&self, marks: &mut Marks, viewport: &[Range<usize>], cx: &mut App) {
        let Ok(text) = self.editor.read_with(cx, |state, _| state.text().clone()) else {
            return;
        };
        let count = text.lines_len();
        let lines = near(viewport, count);
        let byte =
            |line: usize| if line < count { text.line_start_offset(line) } else { text.len() };
        let shown: Vec<_> = lines
            .iter()
            .flat_map(|lines| {
                let bytes = byte(lines.start)..byte(lines.end);
                let first = marks.found.partition_point(|mark| mark.start < bytes.start);
                let end = marks.found.partition_point(|mark| mark.start < bytes.end);
                marks.found[first..end.max(first)].iter().cloned()
            })
            .collect();
        self.show(&shown, cx);
        marks.loaded = Some(lines);
    }

    fn show(&self, marks: &[Range<usize>], cx: &mut App) {
        let fill = self.colour.opacity(FILL_OPACITY);
        self.fills.set(decorations(marks, RangeDecorationStyle::Fill, fill), cx);
        self.frames.set(decorations(marks, RangeDecorationStyle::Frame, self.colour), cx);
    }

    /// The observer that loads the marks near each new viewport. It waits while the marks
    /// are stale: the search that lands next loads them.
    fn observer(self, shared: Shared) -> ViewportObserver {
        Rc::new(move |viewport, cx| {
            let mut marks = shared.borrow_mut();
            let covered = marks.loaded.as_deref().is_some_and(|loaded| {
                viewport.iter().all(|run| {
                    loaded.iter().any(|held| held.start <= run.start && run.end <= held.end)
                })
            });
            if !marks.stale && !covered {
                self.load(&mut marks, viewport, cx);
            }
            marks.viewport = Some(viewport.to_vec());
        })
    }
}

/// The lines whose marks an editor holds while it shows the runs `viewport`, in a text of
/// `count` lines: each run and as many lines again above and below it, joined where they
/// meet. A scroll of less than a screen stays inside them, and an edit moves only the
/// frames that they hold. Hidden lines between runs hold none, so a folded text holds no
/// more than three times the lines it shows.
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
/// it shows, so that a text with very many marks costs the editor no more than a few
/// screens of them, at each search and at each edit.
pub(crate) struct EditorFrames {
    finder: Option<Finder>,
    shared: Shared,
    painter: Painter,
    /// The search under way; a new one drops it.
    job: Option<Task<()>>,
}

impl EditorFrames {
    /// No frames in `editor` yet; [`Self::refresh`] finds them and draws them in `colour`.
    /// While `finder` is some, the editor's hover names the marked characters.
    pub(crate) fn new(
        editor: &Entity<EditorState>,
        finder: Option<Finder>,
        colour: Hsla,
        cx: &mut App,
    ) -> Self {
        let shared = Shared::default();
        let painter = editor.update(cx, |state, cx| Painter {
            editor: editor.downgrade(),
            fills: state.create_range_decorations_collection(vec![], cx),
            frames: state.create_range_decorations_collection(vec![], cx),
            colour,
        });
        if finder.is_some() {
            editor.update(cx, |state, _| {
                state.lsp_mut().hover_provider = Some(Rc::new(Hover(Rc::clone(&shared))));
                state.set_viewport_observer(painter.clone().observer(Rc::clone(&shared)));
            });
        }
        Self { finder, shared, painter, job: None }
    }

    /// Find the frames of `editor`'s text as it is now, once it rests for [`SETTLE`]. Call
    /// it after each change to the text. The owner redraws when they land, for its count.
    pub(crate) fn refresh<V: 'static>(
        &mut self,
        editor: &Entity<EditorState>,
        cx: &mut Context<V>,
    ) {
        let text = editor.read(cx).text().clone();
        self.refresh_with(cx, move |finder| finder.find_in_rope(&text));
    }

    /// Show the marks that `find` gives, in bytes of the editor's text, once the text rests
    /// for [`SETTLE`]. `find` runs off the UI thread.
    pub(crate) fn refresh_with<V: 'static>(
        &mut self,
        cx: &mut Context<V>,
        find: impl FnOnce(&Finder) -> Found + Send + 'static,
    ) {
        let Some(finder) = self.finder.clone() else {
            return;
        };
        self.shared.borrow_mut().stale = true;
        let (shared, painter) = (Rc::clone(&self.shared), self.painter.clone());
        self.job = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(SETTLE).await;
            let found = cx.background_spawn(async move { find(&finder) }).await;
            cx.update(|cx| {
                let mut marks = shared.borrow_mut();
                *marks = Marks {
                    found: found.marks,
                    viewport: marks.viewport.take(),
                    loaded: None,
                    stale: false,
                    punctuation_unchecked: found.punctuation_unchecked,
                };
                match marks.viewport.clone() {
                    Some(viewport) => painter.load(&mut marks, &viewport, cx),
                    None => painter.show(&[], cx),
                }
            });
            crate::ignore_closed_view(owner.update(cx, |_, cx| cx.notify()));
        }));
    }

    /// Whether the last search has landed and the text has not changed since: always while
    /// the setting is off.
    pub(crate) fn current(&self) -> bool {
        self.finder.is_none() || !self.shared.borrow().stale
    }

    /// How many characters the last search marked.
    pub(crate) fn count(&self) -> usize {
        self.shared.borrow().found.len()
    }

    /// Whether the last search left the punctuation of a text that does not parse
    /// unchecked.
    pub(crate) fn punctuation_unchecked(&self) -> bool {
        self.shared.borrow().punctuation_unchecked
    }

    /// What finds the frames; none while the setting is off.
    pub(crate) fn finder(&self) -> Option<Finder> {
        self.finder.clone()
    }

    /// The bytes the frames that the editor holds cover now.
    pub(crate) fn ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.painter.frames.get_ranges(cx)
    }
}

/// The hover of an editor: the name of the marked character under the pointer. It reads the
/// marks of the last search, and checks the character in the current text, since an edit can
/// move the text before the next search lands.
struct Hover(Shared);

impl HoverProvider for Hover {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<Option<lsp_types::Hover>>> {
        let marks = self.0.borrow();
        let at = marks.found.partition_point(|mark| mark.end <= offset);
        let mark = marks.found.get(at).filter(|mark| mark.contains(&offset));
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

/// The status bar's count of `count` lookalike characters in `colour`, with a tooltip that
/// tells what they are; none for none.
pub(crate) fn count_item(count: usize, colour: Hsla) -> Option<impl IntoElement> {
    (count > 0).then(|| {
        let text = strings::lookalike_count(count);
        div()
            .id(LOOKALIKE_COUNT_ID)
            .test_support()
            .role(Role::Status)
            .aria_label(text.clone())
            .whitespace_nowrap()
            .text_color(colour)
            .child(text)
            .tooltip(tooltip::build(strings::lookalike_count_tooltip()))
    })
}

/// The status bar's note that punctuation is not checked, in `colour`, while `shown`.
pub(crate) fn unchecked_item(
    panes: &[Cow<'static, str>],
    colour: Hsla,
) -> Option<impl IntoElement> {
    (!panes.is_empty()).then(|| {
        let text = strings::lookalike_unchecked(panes.iter().map(AsRef::as_ref));
        div()
            .id(LOOKALIKE_UNCHECKED_ID)
            .test_support()
            .role(Role::Status)
            .aria_label(text.clone())
            .whitespace_nowrap()
            .text_color(colour)
            .child(text)
            .tooltip(tooltip::build(strings::lookalike_unchecked_tooltip()))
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
