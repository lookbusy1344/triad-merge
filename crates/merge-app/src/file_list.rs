//! The list of changed files beside the panes of `edit` on two trees (spec §6.1), after Zed's
//! git panel: one row per file, with what the change does to it and how much of it is kept.
//! It holds what the rows show. Its host shows the files and changes what is kept.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::ObservedElement;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, Context, Div, ElementId, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Pixels, Render, Role,
    ScrollStrategy, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Toggled, UniformListScrollHandle, Window, actions, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use merge_core::document::Kept;
use merge_session::edit_tree::Tree;

use crate::pick_list::{self, Activate, Leave, SelectNext, SelectPrevious, State};
use crate::strings;
use crate::tool_window;
use crate::window::{KEPT_IN_PART, KEPT_WHOLE, NOT_KEPT};

actions!(file_list, [ToggleKept, ToggleAllKept]);

/// Element ids, also used by tests.
pub const LIST_ID: &str = "file-list";
pub const COUNT_ID: &str = "file-count";
pub const INSTRUCTIONS_ID: &str = "file-instructions";
pub const KEEP_ALL_ID: &str = "file-keep-all";

#[must_use]
pub fn file_id(ix: usize) -> ElementId {
    ElementId::NamedInteger("file".into(), ix as u64)
}

/// The mark at the right of row `ix` that keeps or drops its file.
#[must_use]
pub fn keep_id(ix: usize) -> ElementId {
    ElementId::NamedInteger("file-keep".into(), ix as u64)
}

/// The list's width (`docs/STYLE.md`).
const WIDTH: Pixels = px(260.);
/// The column of the marks that keep or drop a file.
const MARK_WIDTH: Pixels = px(16.);
/// Between a row's path and its mark, as between the parts of a row.
const MARK_GAP: Pixels = px(8.);
/// The most of jj's note that shows at once; the rest scrolls.
const INSTRUCTIONS_MAX_HEIGHT: Pixels = px(160.);

/// Bind the list's own keys beside those of every list.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("space", ToggleKept, Some(pick_list::CONTEXT)),
        KeyBinding::new("shift-space", ToggleAllKept, Some(pick_list::CONTEXT)),
    ]);
}

/// What the user asks of the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileEvent {
    /// Show the file in the panes.
    Show(usize),
    /// Go from the list to the panes.
    Enter,
    /// Keep the whole file, or drop it when it is kept whole.
    Toggle(usize),
    /// Keep every file, or drop them all when they are kept.
    ToggleAll,
}

pub(crate) struct FileList {
    tree: Arc<Tree>,
    /// How much of each file is kept, by entry.
    kept: Vec<Kept>,
    selected: usize,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// Whether the whole of jj's note shows, not its first paragraph alone.
    instructions_open: bool,
}

impl EventEmitter<FileEvent> for FileList {}

impl Focusable for FileList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FileList {
    pub(crate) fn new(tree: Arc<Tree>, cx: &mut Context<Self>) -> Self {
        Self {
            kept: vec![Kept::All; tree.entries().len()],
            tree,
            selected: 0,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            instructions_open: false,
        }
    }

    pub(crate) fn kept(&self, ix: usize) -> Kept {
        self.kept[ix]
    }

    /// How much of the whole change is kept.
    pub(crate) fn kept_of_all(&self) -> Kept {
        let all = |kept| self.kept.iter().all(|&of| of == kept);
        if all(Kept::All) {
            Kept::All
        } else if all(Kept::Nothing) {
            Kept::Nothing
        } else {
            Kept::Part
        }
    }

    pub(crate) fn set_kept(&mut self, ix: usize, kept: Kept, cx: &mut Context<Self>) {
        if self.kept[ix] != kept {
            self.kept[ix] = kept;
            cx.notify();
        }
    }

    /// Select row `ix` and bring it into view, as its file shows.
    pub(crate) fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        if let Some(ix) = step(Some(self.selected), self.kept.len())
            && ix != self.selected
        {
            cx.emit(FileEvent::Show(ix));
        }
    }

    fn render_file(&self, ix: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let entry = &self.tree.entries()[ix];
        let kept = self.kept[ix];
        let state = State { selected: ix == self.selected, ..State::default() };
        let name = strings::keep_file(entry.path());
        let row = pick_list::row(file_id(ix), &strings::tree_entry(entry, kept), state, cx)
            .w_full()
            .pr(pick_list::ROW_PADDING + MARK_WIDTH + MARK_GAP)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.focus.focus(window, cx);
                cx.emit(FileEvent::Show(ix));
            }));
        let mark = mark(keep_id(ix), kept, &name, cx).on_click(cx.listener(
            move |_, _: &ClickEvent, _, cx| {
                // The row under the mark would show the file.
                cx.stop_propagation();
                cx.emit(FileEvent::Toggle(ix));
            },
        ));
        // Over the row: a `ListItem`'s own suffix moves out of it when the path is long.
        let column =
            h_flex().absolute().top_0().right(pick_list::ROW_PADDING).h(pick_list::ROW_HEIGHT);
        div().relative().w_full().child(row).child(column.child(mark))
    }

    /// jj's note: its first paragraph, which names the command and the commits, or after a
    /// click the whole of it.
    fn render_instructions(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = cx.theme();
        let whole = self.tree.instructions()?;
        let first = whole.split("\n\n").next().unwrap_or(whole);
        let shown = strings::visible_lines(if self.instructions_open { whole } else { first });
        Some(
            div()
                .id(INSTRUCTIONS_ID)
                .test_support()
                .role(Role::Button)
                .aria_label(shown.clone())
                .flex_none()
                .max_h(INSTRUCTIONS_MAX_HEIGHT)
                .overflow_y_scroll()
                .px(tool_window::SIDE)
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .text_color(theme.muted_foreground)
                .whitespace_normal()
                .cursor_pointer()
                .child(shown)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.instructions_open = !this.instructions_open;
                    cx.notify();
                })),
        )
    }

    fn render_header(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let all = mark(KEEP_ALL_ID, self.kept_of_all(), &strings::keep_all_files(), cx)
            .tooltip(crate::tooltip::build(strings::keep_all_files()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(FileEvent::ToggleAll)));
        let count = strings::count_files(self.kept.len());
        tool_window::header(COUNT_ID, Some(count), [all], cx)
    }
}

/// The mark that says how much is kept, and keeps or drops the whole on a click. Its name
/// carries the state, because macOS reads a mixed toggle as on.
fn mark(
    id: impl Into<ElementId>,
    kept: Kept,
    name: &SharedString,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let muted = cx.theme().muted_foreground;
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_toggled(if kept == Kept::All { Toggled::True } else { Toggled::False })
        .aria_label(strings::kept_label(name, kept))
        .flex_none()
        .w(MARK_WIDTH)
        .text_center()
        .cursor_pointer()
        .when(kept == Kept::Nothing, |mark| mark.text_color(muted))
        .child(match kept {
            Kept::All => KEPT_WHOLE,
            Kept::Part => KEPT_IN_PART,
            Kept::Nothing => NOT_KEPT,
        })
}

impl Render for FileList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let rows = uniform_list(
            "files",
            self.kept.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|ix| this.render_file(ix, cx).into_any_element()).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        v_flex()
            .flex_none()
            .w(WIDTH)
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(theme.font_family.clone())
            .text_xs()
            .child(self.render_header(cx))
            .children(self.render_instructions(cx))
            .child(
                div()
                    .id(LIST_ID)
                    .test_support()
                    .role(Role::ListBox)
                    .aria_label(strings::files_list())
                    .key_context(pick_list::CONTEXT)
                    .track_focus(&self.focus)
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .p(pick_list::LIST_INSET)
                    .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                        this.step(pick_list::next, cx);
                    }))
                    .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                        this.step(pick_list::previous, cx);
                    }))
                    .on_action(cx.listener(|_, _: &Activate, _, cx| cx.emit(FileEvent::Enter)))
                    .on_action(cx.listener(|_, _: &Leave, _, cx| cx.emit(FileEvent::Enter)))
                    .on_action(cx.listener(|this, _: &ToggleKept, _, cx| {
                        cx.emit(FileEvent::Toggle(this.selected));
                    }))
                    .on_action(cx.listener(|_, _: &ToggleAllKept, _, cx| {
                        cx.emit(FileEvent::ToggleAll);
                    }))
                    .child(rows)
                    .child(Scrollbar::vertical(&self.scroll)),
            )
    }
}
