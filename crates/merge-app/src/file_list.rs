//! The list of changed files beside the panes, after Zed's git panel: one row per file, with
//! what the change does to it. Beside `edit` on two trees (spec §6.1) a mark tells how much of
//! the file is kept. Beside `split` and `absorb` (spec §7.5.6, §7.5.3) a dot for each change
//! of the file has the colour of the commit it goes to. A file with more changes than
//! [`MAX_DOTS`] shows a count for each commit in place of the dots, at most [`MAX_COUNTS`]
//! of them. The list holds what the rows show. Its host shows the files and changes what is kept or where a change goes.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ObservedElement;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, EventEmitter, FocusHandle, Focusable,
    Hsla, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Pixels, Render,
    Role, ScrollStrategy, SharedString, Stateful, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _, Toggled, UniformListScrollHandle, WeakEntity, Window, actions, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use merge_core::document::Kept;
use merge_session::edit_tree::Tree;

use crate::pick_list::{self, Activate, Leave, Row, SelectNext, SelectPrevious, State};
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

/// The dot of change `change` on row `ix`, both from 0.
#[must_use]
pub fn dot_id(ix: usize, change: usize) -> ElementId {
    ElementId::Name(format!("file-dot-{ix}-{change}").into())
}

/// The count of commit `to` on row `ix`, from 0, or of the source for none.
#[must_use]
pub fn count_id(ix: usize, to: Option<usize>) -> ElementId {
    let to = to.map_or_else(|| "source".to_owned(), |to| to.to_string());
    ElementId::Name(format!("file-count-{ix}-{to}").into())
}

/// The badge of row `ix`, from 0, that counts the changes of the commits past the other counts.
#[must_use]
pub fn rest_count_id(ix: usize) -> ElementId {
    ElementId::Name(format!("file-count-{ix}-rest").into())
}

/// The most counts a row shows, the badge of the other commits included. Five take 136 px,
/// less than the 144 px of [`MAX_DOTS`] dots.
pub(crate) const MAX_COUNTS: usize = 5;

/// The most dots a row shows. 12 dots take 144 px, which leaves the path at least half of
/// the route column. A file with more changes shows a count for each commit.
pub(crate) const MAX_DOTS: usize = 12;

/// The list's width (`docs/STYLE.md`).
const WIDTH: Pixels = px(260.);
/// The column of the marks that keep or drop a file.
const MARK_WIDTH: Pixels = px(16.);
/// Between a row's path and its mark, as between the parts of a row.
const MARK_GAP: Pixels = px(8.);
/// A change's dot, and the space between dots.
const DOT_SIZE: Pixels = px(8.);
const DOT_GAP: Pixels = px(4.);
/// A count's badge, which holds up to three digits.
const COUNT_WIDTH: Pixels = px(24.);
/// The label colour of a count's badge: the colours of commits are of middle lightness in
/// both themes, and white reads on each.
const COUNT_LABEL: Hsla = Hsla { h: 0., s: 0., l: 1., a: 1. };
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileEvent {
    /// Show the file in the panes.
    Show(usize),
    /// Go from the list to the panes.
    Enter,
    /// Keep the whole file, or drop it when it is kept whole.
    Toggle(usize),
    /// Keep every file, or drop them all when they are kept.
    ToggleAll,
    /// Send change `change` of row `file`, both from 0, to its next commit.
    Route { file: usize, change: usize },
    /// Send every change of row `file`, from 0, to target `to`, from 1; none keeps them in `@`.
    RouteFile { file: usize, to: Option<usize> },
    /// Make current the next change of row `file`, from 0, that `to` counts: the next after the
    /// current change, or the first.
    NextOf { file: usize, to: Counted },
}

/// One change of a routed file: the colour of its commit, and its accessible name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dot {
    pub colour: Hsla,
    pub name: SharedString,
}

/// What a count counts: the changes that go to one target, from 1, or stay in the source for
/// none, or the changes that go to the targets of `Rest`, which have no count of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Counted {
    Target(Option<usize>),
    Rest(Rc<[usize]>),
}

impl Counted {
    /// Whether a change that goes to `to` counts here.
    pub(crate) fn holds(&self, to: Option<usize>) -> bool {
        match self {
            Self::Target(target) => *target == to,
            Self::Rest(targets) => to.is_some_and(|to| targets.contains(&to)),
        }
    }
}

/// The changes of a routed file that one count counts: what it counts, its colour, how many
/// there are, and its accessible name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Count {
    pub to: Counted,
    pub colour: Hsla,
    pub changes: usize,
    pub name: SharedString,
}

/// Where the changes of a routed file go: a dot for each change, or a count for each target.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Marks {
    Dots(Vec<Dot>),
    Counts(Vec<Count>),
}

impl Marks {
    /// The width the marks take at the right of the row.
    fn width(&self) -> Pixels {
        #[expect(clippy::cast_precision_loss, reason = "a row shows few marks")]
        match self {
            Self::Dots(dots) => (DOT_SIZE + DOT_GAP) * dots.len() as f32,
            Self::Counts(counts) => (COUNT_WIDTH + DOT_GAP) * counts.len() as f32,
        }
    }
}

/// What the rows show.
enum Content {
    /// The files of a tree, each with how much of it is kept.
    Kept { tree: Arc<Tree>, kept: Vec<Kept> },
    /// Each file's row, the marks of its changes, and the items a file's menu offers.
    Routed { rows: Vec<Row>, marks: Vec<Marks>, menu: RouteMenu },
}

/// The items of the menu of a routed row: one for each target, then the item that keeps the
/// changes in the source.
#[derive(Clone)]
pub(crate) struct RouteMenu {
    pub send_to: Rc<[SharedString]>,
    pub keep: SharedString,
}

impl Content {
    fn len(&self) -> usize {
        match self {
            Self::Kept { kept, .. } => kept.len(),
            Self::Routed { rows, .. } => rows.len(),
        }
    }
}

pub(crate) struct FileList {
    content: Content,
    heading: Option<SharedString>,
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
    /// A list of `tree`'s files, every change kept, under `heading` and the file count.
    pub(crate) fn new(tree: Arc<Tree>, heading: SharedString, cx: &mut Context<Self>) -> Self {
        let kept = vec![Kept::All; tree.entries().len()];
        Self::with(Content::Kept { tree, kept }, Some(heading), cx)
    }

    /// A list of `rows`, each with the marks of its changes.
    pub(crate) fn routed(
        rows: Vec<Row>,
        marks: Vec<Marks>,
        menu: RouteMenu,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with(Content::Routed { rows, marks, menu }, None, cx)
    }

    fn with(content: Content, heading: Option<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            content,
            heading,
            selected: 0,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            instructions_open: false,
        }
    }

    /// How much of each file is kept; none in a routed list.
    fn kept_files(&self) -> &[Kept] {
        match &self.content {
            Content::Kept { kept, .. } => kept,
            Content::Routed { .. } => &[],
        }
    }

    pub(crate) fn kept(&self, ix: usize) -> Kept {
        self.kept_files()[ix]
    }

    /// How much of the whole change is kept.
    pub(crate) fn kept_of_all(&self) -> Kept {
        let all = |kept| self.kept_files().iter().all(|&of| of == kept);
        if all(Kept::All) {
            Kept::All
        } else if all(Kept::Nothing) {
            Kept::Nothing
        } else {
            Kept::Part
        }
    }

    pub(crate) fn set_kept(&mut self, ix: usize, kept: Kept, cx: &mut Context<Self>) {
        if let Content::Kept { kept: files, .. } = &mut self.content
            && files[ix] != kept
        {
            files[ix] = kept;
            cx.notify();
        }
    }

    /// Show `marks` for the changes of each row of a routed list, whose menus offer `menu`.
    pub(crate) fn set_marks(&mut self, marks: Vec<Marks>, menu: RouteMenu, cx: &mut Context<Self>) {
        if let Content::Routed { marks: shown, menu: offered, .. } = &mut self.content {
            *shown = marks;
            *offered = menu;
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
        if let Some(ix) = step(Some(self.selected), self.content.len())
            && ix != self.selected
        {
            cx.emit(FileEvent::Show(ix));
        }
    }

    fn render_file(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let state = State { selected: ix == self.selected, ..State::default() };
        let (content, marks, width) = match &self.content {
            Content::Kept { tree, kept } => {
                let entry = &tree.entries()[ix];
                let name = strings::keep_file(entry.path());
                let mark = mark(keep_id(ix), kept[ix], &name, cx).on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        // The row under the mark would show the file.
                        cx.stop_propagation();
                        cx.emit(FileEvent::Toggle(ix));
                    },
                ));
                (strings::tree_entry(entry, kept[ix]), vec![mark.into_any_element()], MARK_WIDTH)
            }
            Content::Routed { rows, marks, .. } => match marks.get(ix) {
                Some(Marks::Dots(dots)) => {
                    (rows[ix].clone(), render_dots(ix, dots, cx), Marks::width(&marks[ix]))
                }
                Some(Marks::Counts(counts)) => {
                    (rows[ix].clone(), render_counts(ix, counts, cx), Marks::width(&marks[ix]))
                }
                None => (rows[ix].clone(), Vec::new(), Pixels::ZERO),
            },
        };
        let row = pick_list::row(file_id(ix), &content, state, cx)
            .w_full()
            .pr(pick_list::ROW_PADDING + width + MARK_GAP)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.focus.focus(window, cx);
                cx.emit(FileEvent::Show(ix));
            }));
        // Over the row: a `ListItem`'s own suffix moves out of it when the path is long.
        let column = h_flex()
            .absolute()
            .top_0()
            .right(pick_list::ROW_PADDING)
            .h(pick_list::ROW_HEIGHT)
            .gap(DOT_GAP);
        let menu = match &self.content {
            Content::Routed { menu, .. } => Some(menu.clone()),
            Content::Kept { .. } => None,
        };
        let file = div()
            .id(ElementId::NamedInteger("file-row".into(), ix as u64))
            .relative()
            .w_full()
            .child(row)
            .child(column.children(marks));
        match menu {
            Some(items) => {
                let list = cx.entity().downgrade();
                file.context_menu(move |menu, _, _| route_menu(menu, &list, ix, &items))
                    .into_any_element()
            }
            None => file.into_any_element(),
        }
    }

    /// jj's note: its first paragraph, which names the command and the commits, or after a
    /// click the whole of it.
    fn render_instructions(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = cx.theme();
        let whole = self.instructions()?;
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
        let all = matches!(self.content, Content::Kept { .. }).then(|| {
            mark(KEEP_ALL_ID, self.kept_of_all(), &strings::keep_all_files(), cx)
                .tooltip(crate::tooltip::build(strings::keep_all_files()))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(FileEvent::ToggleAll)))
        });
        let summary = strings::file_summary(self.heading.as_deref(), self.content.len());
        tool_window::header(COUNT_ID, Some(summary), all, cx)
    }

    /// jj's note, which only a tree carries.
    fn instructions(&self) -> Option<&str> {
        match &self.content {
            Content::Kept { tree, .. } => tree.instructions(),
            Content::Routed { .. } => None,
        }
    }
}

/// The menu of routed row `file`: send all its changes to each target, by its item in
/// `items`, or keep them in the source.
fn route_menu(
    menu: PopupMenu,
    list: &WeakEntity<FileList>,
    file: usize,
    items: &RouteMenu,
) -> PopupMenu {
    let item = |label: SharedString, to: Option<usize>| {
        let list = list.clone();
        PopupMenuItem::new(label).on_click(move |_, _, cx| {
            if let Err(error) = list.update(cx, |_, cx| cx.emit(FileEvent::RouteFile { file, to })) {
                tracing::debug!(%error, "the file list closed with its menu open; nothing to route");
            }
        })
    };
    items
        .send_to
        .iter()
        .enumerate()
        .fold(menu, |menu, (ix, label)| menu.item(item(label.clone(), Some(ix + 1))))
        .separator()
        .item(item(items.keep.clone(), None))
}

/// The dots of row `ix`'s changes. The host decides what a click on one does.
fn render_dots(ix: usize, dots: &[Dot], cx: &Context<FileList>) -> Vec<AnyElement> {
    dots.iter()
        .enumerate()
        .map(|(change, dot)| {
            div()
                .id(dot_id(ix, change))
                .test_support()
                .role(Role::Button)
                .aria_label(dot.name.clone())
                .flex_none()
                .size(DOT_SIZE)
                .rounded_full()
                .bg(dot.colour)
                .cursor_pointer()
                .tooltip(crate::tooltip::build(dot.name.clone()))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    // The row under the dot would show the file.
                    cx.stop_propagation();
                    cx.emit(FileEvent::Route { file: ix, change });
                }))
                .into_any_element()
        })
        .collect()
}

/// The counts of row `ix`'s changes for each target. A click on one makes the next change it
/// counts current. The count of the other targets has an outline in its colour in place of a
/// fill.
fn render_counts(ix: usize, counts: &[Count], cx: &Context<FileList>) -> Vec<AnyElement> {
    counts
        .iter()
        .map(|count| {
            let to = count.to.clone();
            let (id, rest) = match &count.to {
                Counted::Target(to) => (count_id(ix, *to), false),
                Counted::Rest(_) => (rest_count_id(ix), true),
            };
            div()
                .id(id)
                .test_support()
                .role(Role::Button)
                .aria_label(count.name.clone())
                .flex_none()
                .w(COUNT_WIDTH)
                .h(DOT_SIZE + DOT_GAP + DOT_GAP)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_xs()
                .map(|badge| {
                    if rest {
                        badge.border_1().border_color(count.colour).text_color(count.colour)
                    } else {
                        badge.bg(count.colour).text_color(COUNT_LABEL)
                    }
                })
                .cursor_pointer()
                .tooltip(crate::tooltip::build(count.name.clone()))
                .child(count.changes.to_string())
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    // The row under the count would show the file on its first change.
                    cx.stop_propagation();
                    cx.emit(FileEvent::NextOf { file: ix, to: to.clone() });
                }))
                .into_any_element()
        })
        .collect()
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
            self.content.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|ix| this.render_file(ix, cx).into_any_element()).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        // A routed list fills the column of its window, which holds the border.
        let routed = matches!(self.content, Content::Routed { .. });
        v_flex()
            .flex_none()
            .when(routed, Styled::w_full)
            .when(!routed, |list| list.w(WIDTH).border_r_1().border_color(theme.border))
            .h_full()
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
