//! The diff window's unified pane (spec §5, two-way mode): one read-only editor over the
//! unified text of `merge_view::unified`, each line numbered on both sides, with the left
//! tone over deleted lines and the right tone over inserted ones.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ScrollbarMode;
use gpui_kit::base::input::{InputHighlighterFactory, LineNumbers};
use gpui_kit::component::input::{
    EditorState, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt as _,
};
use gpui_kit::{App, AppContext as _, Context, Entity, Hsla, Subscription, Window};
use merge_core::diff2::{DiffDocument, Kind2, Side};
use merge_view::diff::tone;
use merge_view::unified::{LineKind, Unified};

use crate::blink::EdgeBar;
use crate::lookalike_frames::{EditorFrames, Finder, Found};
use crate::sideways::sticky_edge;
use crate::tones::Tones;
use crate::{Typography, scrollbars};

/// How the pane's editor looks when it is made; the window's View toggles change it after.
pub(crate) struct UnifiedLook<'a> {
    pub soft_wrap: bool,
    pub whitespace: bool,
    pub scrollbars: ScrollbarMode,
    pub typography: &'a Typography,
    pub tones: &'a Tones,
    /// The editor's language name, the panes'.
    pub language: &'static str,
    /// The chunked highlighter of the panes; none without a language.
    pub highlighter: Option<InputHighlighterFactory>,
    /// Finds the lookalike characters the pane frames; none while the setting is off.
    pub finder: Option<Finder>,
}

pub(crate) struct UnifiedPane {
    editor: Entity<EditorState>,
    bands: RangeDecorationCollection,
    /// The frames around the lookalike characters (spec §5).
    lookalikes: EditorFrames,
    /// The bar beside the current difference (spec §5).
    edge: EdgeBar,
    view: Arc<Unified>,
    /// The document version the pane shows.
    version: u64,
    /// Calls the owner back on each redraw of the editor, its caret's moves among them.
    _observed: Subscription,
}

impl UnifiedPane {
    /// A pane over `doc`'s current regions, which must be current. `observe` runs on each
    /// redraw of the pane's editor.
    pub(crate) fn new<V: 'static>(
        doc: &DiffDocument,
        look: &UnifiedLook<'_>,
        observe: fn(&mut V, &mut Context<V>),
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let (view, text) = build(doc);
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(look.language)
                .line_number(true)
                .edge_strips(true)
                .folding(false)
                .indent_guides(false)
                .soft_wrap(look.soft_wrap)
                .show_whitespaces(look.whitespace)
                .searchable(true)
                .replaceable(false)
                .tab_size(look.typography.tab_size())
                .default_value(text);
            state.set_sideways_filter(sticky_edge());
            if let Some(factory) = &look.highlighter {
                state.set_highlighter_factory(Rc::clone(factory), cx);
            }
            scrollbars::install(&mut state, look.scrollbars, None);
            state
        });
        let (bands, edge) = editor.update(cx, |state, cx| {
            let bands =
                state.create_range_decorations_collection(decorations(&view, look.tones), cx);
            let edge = state.create_range_decorations_collection(Vec::new(), cx);
            state.set_line_numbers(Some(numbers(&view)), cx);
            (bands, edge)
        });
        let mut lookalikes =
            EditorFrames::new(&editor, look.finder.clone(), look.tones.lookalike(), cx);
        refresh_lookalikes(&mut lookalikes, doc, &view, cx);
        let observed = cx.observe(&editor, move |this, _, cx| observe(this, cx));
        Self {
            editor,
            bands,
            lookalikes,
            edge: EdgeBar::new(edge),
            view,
            version: doc.version(),
            _observed: observed,
        }
    }

    /// Show `doc`'s current text and regions, unless the pane shows them already. The caret
    /// stays on its line number, cut to the new text.
    pub(crate) fn update<V: 'static>(
        &mut self,
        doc: &DiffDocument,
        tones: &Tones,
        window: &mut Window,
        cx: &mut Context<V>,
    ) {
        if doc.version() == self.version {
            return;
        }
        let (view, text) = build(doc);
        self.editor.update(cx, |state, cx| {
            let line = state.text().offset_to_position(state.cursor()).line;
            state.set_value(text, window, cx);
            let at = state.text().line_start_offset(line as usize);
            state.set_selected_range(at..at, cx);
            state.set_line_numbers(Some(numbers(&view)), cx);
        });
        self.bands.set(decorations(&view, tones), cx);
        refresh_lookalikes(&mut self.lookalikes, doc, &view, cx);
        self.view = view;
        self.version = doc.version();
    }

    pub(crate) fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    pub(crate) fn view(&self) -> &Unified {
        &self.view
    }

    /// The bytes the lookalike frames cover now.
    pub(crate) fn lookalike_frames(&self, cx: &App) -> Vec<Range<usize>> {
        self.lookalikes.ranges(cx)
    }

    /// The bands as the editor holds them.
    pub(crate) fn band_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.bands.get_ranges(cx)
    }

    /// Put the edge bar beside the difference holding the caret, in `colour`; none while the
    /// pane lags `doc` or the caret sits outside every difference.
    pub(crate) fn mark_current(&mut self, doc: &DiffDocument, colour: Hsla, cx: &mut App) {
        let bytes = (doc.version() == self.version)
            .then(|| self.view.region_at(self.caret_line(cx)))
            .flatten()
            .filter(|region| {
                doc.regions().get(region.get()).is_some_and(|r| r.kind == Kind2::Changed)
            })
            .and_then(|region| self.view.region_bytes(region));
        self.edge.show(bytes, colour, cx);
    }

    /// The byte ranges beside which the pane draws the edge bar.
    pub(crate) fn edge_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.edge.ranges(cx)
    }

    /// The unified line holding the caret.
    pub(crate) fn caret_line(&self, cx: &App) -> usize {
        let state = self.editor.read(cx);
        state.text().offset_to_position(state.cursor()).line as usize
    }

    /// Put the caret at the start of unified line `line`, which scrolls it into view.
    pub(crate) fn go_to_line(&self, line: usize, window: &mut Window, cx: &mut App) {
        self.editor.update(cx, |state, cx| {
            let at = state.text().line_start_offset(line);
            let position = state.text().offset_to_position(at);
            state.set_cursor_position(position, window, cx);
        });
    }
}

fn build(doc: &DiffDocument) -> (Arc<Unified>, String) {
    let (view, text) = Unified::build(doc.text(Side::Left), doc.text(Side::Right), doc.regions());
    (Arc::new(view), text)
}

/// Find the marks of each side of `doc` on its own text and frame them where `view` shows
/// them. A parse of the unified text would read the deleted and inserted lines as one text.
fn refresh_lookalikes<V: 'static>(
    frames: &mut EditorFrames,
    doc: &DiffDocument,
    view: &Arc<Unified>,
    cx: &mut Context<V>,
) {
    let [left, right] = [Side::Left, Side::Right].map(|side| doc.snapshot(side));
    let view = Arc::clone(view);
    frames.refresh_with(cx, move |finder| {
        let [left, right] = [&left, &right].map(|side| finder.find_in_side(side));
        Found {
            marks: view.marks(&left, &right),
            punctuation_unchecked: [&left, &right]
                .iter()
                .any(|side| side.punctuation_unchecked().is_some()),
        }
    });
}

fn numbers(view: &Arc<Unified>) -> LineNumbers {
    let view = Arc::clone(view);
    LineNumbers::new(view.label_width(), move |line| view.label(line).into())
}

/// A full-line band over each run of deleted lines in the left tone, and of inserted lines in
/// the right tone.
fn decorations(view: &Unified, tones: &Tones) -> Vec<RangeDecoration> {
    [(LineKind::Deleted, Side::Left), (LineKind::Inserted, Side::Right)]
        .into_iter()
        .flat_map(|(kind, side)| {
            let colour = tones.band(tone(side));
            view.bytes_of(kind).map(move |bytes| {
                RangeDecoration::new(bytes)
                    .with_style(RangeDecorationStyle::FullLine)
                    .with_color(colour)
            })
        })
        .collect()
}
