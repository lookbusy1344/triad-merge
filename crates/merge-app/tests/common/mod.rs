//! Helpers shared by the window tests.

#![allow(dead_code, reason = "each test binary uses a different subset")]

use gpui_kit::base::input::DisplayMap;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext};
use merge_app::{Finish, MergeWindow, Opening, Typography, WindowSettings};
use merge_core::document::MergeDocument;
pub use merge_core::testing::{doc, text, three};
use vcs_jj::testing::{Committed, Fixture};

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    merge_app::init(cx);
}

thread_local! {
    /// The base size of the windows that a test opens, in points; none for the default.
    static BASE_SIZE: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// Open the windows from here on at the base size `points`.
pub fn set_base_size(points: f32) {
    BASE_SIZE.set(Some(points));
}

/// The default settings, at the base size of [`set_base_size`].
pub fn settings() -> WindowSettings {
    let typography = BASE_SIZE.get().map_or_else(Typography::default, |points| Typography {
        size: gpui_kit::px(points),
        toolbar_size: gpui_kit::px(points * merge_config::settings::TOOLBAR_FONT_SCALE),
        ..Typography::default()
    });
    WindowSettings { typography, ..WindowSettings::default() }
}

pub fn open(cx: &mut TestAppContext, doc: MergeDocument) -> (AnyWindowHandle, Entity<MergeWindow>) {
    open_rendered(cx, |cx| merge_app::open(doc, WindowSettings::default(), unrecorded(), cx))
}

/// The window `opening` gives, once the platform has opened it.
pub fn opened<V: 'static>(
    cx: &mut TestAppContext,
    opening: Opening<V>,
) -> (AnyWindowHandle, Entity<V>) {
    cx.foreground_executor().block_test(opening).expect("the window opens")
}

/// Open the window `open` starts, after `init`, and render a frame.
pub fn open_rendered<V: 'static>(
    cx: &mut TestAppContext,
    open: impl FnOnce(&mut App) -> Opening<V>,
) -> (AnyWindowHandle, Entity<V>) {
    let opening = cx.update(|cx| {
        init(cx);
        open(cx)
    });
    let opened = opened(cx, opening);
    act(cx, opened.0, TestWindowExt::render_frame);
    opened
}

/// The spacer rows of `map`, as a buffer line and the rows above it; the line count for rows
/// below the last line.
pub fn spacer_rows(map: &DisplayMap) -> Vec<(usize, usize)> {
    let mut rows = Vec::new();
    let mut run = 0;
    for row in 0..map.display_row_count() {
        if map.is_spacer_row(row) {
            run += 1;
        } else if run > 0 {
            rows.push((map.display_row_to_buffer_line(row), run));
            run = 0;
        }
    }
    if run > 0 {
        rows.push((map.buffer_line_count(), run));
    }
    rows
}

pub fn act<R>(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    f: impl FnOnce(&mut gpui_kit::Window, &mut App) -> R,
) -> R {
    cx.update_window(window, |_, window, cx| f(window, cx)).expect("window open")
}

pub fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| window.press(key, cx));
}

pub fn press_and_wait(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    press(cx, window, key);
    cx.run_until_parked();
}

/// Press and release `key`, then wait. A button with the focus takes its click on the release.
pub fn type_key(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| gpui_kit::test::TestWindowExt::press(window, key, cx));
    cx.run_until_parked();
}

/// Move the focus with Tab until it is on the element `id`.
pub fn tab_to(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    const MOST_STOPS: usize = 20;
    let id = id.into();
    let reached = (0..MOST_STOPS).any(|_| {
        type_key(cx, window, "tab");
        act(cx, window, |window, _| window.find(id.clone()).focused()) == Some(true)
    });
    assert!(reached, "Tab reaches {id:?}");
}

pub fn click(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    act(cx, window, |window, cx| window.click(id, cx));
}

pub fn click_rendered(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    act(cx, window, TestWindowExt::render_frame);
    click(cx, window, id);
}

pub fn click_and_wait(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    click_rendered(cx, window, id);
    cx.run_until_parked();
}

pub fn type_text(cx: &mut TestAppContext, window: AnyWindowHandle, text: &str) {
    act(cx, window, |window, cx| window.input(text, cx));
}

/// Draw three frames so a scroll queued during layout reaches both panes.
pub fn settle_scroll(cx: &mut TestAppContext, window: AnyWindowHandle) {
    const FRAMES: usize = 3;
    for _ in 0..FRAMES {
        act(cx, window, TestWindowExt::render_frame);
    }
}

pub fn wait(cx: &mut TestAppContext, duration: std::time::Duration) {
    cx.executor().advance_clock(duration);
    cx.run_until_parked();
}

pub fn windows<V: 'static>(cx: &mut TestAppContext) -> Vec<(AnyWindowHandle, Entity<V>)> {
    cx.update(|cx| {
        cx.windows()
            .into_iter()
            .filter_map(|window| {
                let root = window.downcast::<gpui_kit::base::Root>()?.read(cx).ok()?;
                let view = root.view().clone().downcast::<V>().ok()?;
                Some((window, view))
            })
            .collect()
    })
}

#[track_caller]
pub fn only_window<V: 'static>(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<V>) {
    let mut open = windows(cx);
    assert_eq!(open.len(), 1, "open windows of type {}", std::any::type_name::<V>());
    open.pop().expect("one open window")
}

pub struct Started<V> {
    pub window: AnyWindowHandle,
    pub view: Entity<V>,
    pub finished: Finished,
}

pub fn start_tool<S, V: 'static>(
    cx: &mut TestAppContext,
    settings: S,
    start: impl FnOnce(S, Finish, &mut App) -> Opening<V>,
) -> Started<V> {
    let finished = Finished::default();
    let opening = cx.update(|cx| {
        init(cx);
        start(settings, finished.finish(), cx)
    });
    let (window, view) = opened(cx, opening);
    cx.run_until_parked();
    Started { window, view, finished }
}

/// End `window` as a crash does: the window and its session go, and nothing finishes.
pub fn crash(cx: &mut TestAppContext, window: AnyWindowHandle, view: Entity<MergeWindow>) {
    act(cx, window, |window, _| window.remove_window());
    drop(view);
    cx.run_until_parked();
}

/// The editor's text and the core's output.
pub fn texts(cx: &mut TestAppContext, view: &Entity<MergeWindow>) -> (String, String) {
    cx.read(|cx| {
        let view = view.read(cx);
        (view.result_editor().read(cx).text().to_string(), view.document().text())
    })
}

pub fn set_caret(cx: &mut TestAppContext, view: &Entity<MergeWindow>, offset: usize) {
    view.update(cx, |view, cx| {
        view.result_editor().update(cx, |state, cx| state.set_selected_range(offset..offset, cx));
    });
}

pub fn caret(cx: &mut TestAppContext, view: &Entity<MergeWindow>) -> usize {
    cx.read(|cx| view.read(cx).result_editor().read(cx).cursor())
}

/// Open a merge window that writes to `output`, recording the exit codes it finishes with
/// in place of exiting the process.
pub fn open_saving(
    cx: &mut TestAppContext,
    doc: MergeDocument,
    output: &std::path::Path,
) -> (AnyWindowHandle, Entity<MergeWindow>, Finished) {
    let settings = WindowSettings {
        destination: Some(merge_session::resolve::Destination::file_at(output.to_owned())),
        ..WindowSettings::default()
    };
    open_with(cx, doc, &settings)
}

/// Open a merge window with `settings`, recording the exit codes it finishes with.
pub fn open_with(
    cx: &mut TestAppContext,
    doc: MergeDocument,
    settings: &WindowSettings,
) -> (AnyWindowHandle, Entity<MergeWindow>, Finished) {
    let finished = Finished::default();
    let settings = settings.clone();
    let (window, view) =
        open_rendered(cx, |cx| merge_app::open(doc, settings, finished.finish(), cx));
    (window, view, finished)
}

/// The [`Finish`] of a window whose end no test reads.
pub fn unrecorded() -> Finish {
    Finished::default().finish()
}

/// The exit codes a window finished with and the problems it told, each in order.
#[derive(Clone, Default)]
pub struct Finished {
    codes: std::rc::Rc<std::cell::RefCell<Vec<merge_app::ExitCode>>>,
    problems: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl Finished {
    /// Records the end of a window in place of exiting the process.
    pub fn finish(&self) -> Finish {
        let (ended, told) = (self.clone(), self.clone());
        Finish::new(move |code, _| ended.codes.borrow_mut().push(code))
            .with_problems(move |text| told.problems.borrow_mut().push(text.to_owned()))
    }

    pub fn codes(&self) -> Vec<merge_app::ExitCode> {
        self.codes.borrow().clone()
    }

    pub fn problems(&self) -> Vec<String> {
        self.problems.borrow().clone()
    }
}

/// Whether a left press at `at` propagates past the window's handlers. On Windows the title
/// bar is the caption: a press nothing claims goes on to the system, which starts a window
/// move and swallows the release.
pub fn press_propagates(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    at: gpui_kit::Point<gpui_kit::Pixels>,
) -> bool {
    use gpui_kit::{InputEvent as _, Modifiers, MouseButton, MouseDownEvent};

    let mut propagates = None;
    act(cx, window, |window, cx| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        };
        propagates = Some(window.dispatch_event(down.to_platform_input(), cx).propagate);
    });
    propagates.expect("the window ran")
}

/// Sizes of a tool window, from `docs/STYLE.md`: a 34 px title bar with the title, the
/// summary and 22 px buttons, and the list under it, inset 4 px, with 24 px rows whose text
/// starts 8 px further in. A list in a window can have a header of its own, 32 px over a 1 px
/// border.
pub mod tool_window {
    use gpui_kit::{AnyWindowHandle, ElementId, Pixels, TestAppContext, px};
    use merge_app::decorations::TITLE_BAR_ID;

    use super::{bounds, label, viewport_width};

    /// The header of a list in a window, over its 1 px border.
    pub const HEADER_HEIGHT: Pixels = px(32.);
    /// STYLE.md § Title bar: 34 px with its 1 px border, where what follows it starts.
    pub const UNDER_TITLE_BAR: Pixels = px(34.);
    /// The middle of the title bar over its border.
    const TITLE_BAR_MIDDLE: Pixels = px(33. / 2.);
    /// STYLE.md § Title bar: where the title starts, past the traffic lights of macOS.
    pub const TITLE_LEFT: Pixels = if cfg!(target_os = "macos") { px(80.) } else { SIDE };
    /// The space from the last button of the title bar to the window's right. On Windows, the
    /// minimise, maximise and close buttons, 34 px each, follow it.
    pub const BUTTONS_RIGHT: Pixels =
        if cfg!(target_os = "windows") { px(12. + 3. * 34.) } else { SIDE };
    /// The space between the title and the summary.
    const TITLE_GAP: Pixels = px(8.);
    pub const SIDE: Pixels = px(12.);
    pub const LIST_INSET: Pixels = px(4.);
    /// A text button, as Zed's `ButtonSize::Default`.
    pub const BUTTON_HEIGHT: Pixels = px(22.);
    pub const ROW_HEIGHT: Pixels = px(24.);
    /// STYLE.md § Controls: an icon button is 24 px square.
    pub const ICON_BUTTON: Pixels = px(24.);
    /// STYLE.md § Tool windows: a row's side padding.
    pub const ROW_PADDING: Pixels = px(8.);
    /// Where a list starts under a header of its own: the header, its border and the inset.
    pub const LIST_TOP: Pixels = px(32. + 1. + 4.);
    /// Where a tool window's list starts: under the title bar and the list's inset.
    pub const FIRST_ROW: Pixels = px(34. + 4.);
    /// STYLE.md: chrome text and errors take 12 px on 16 px lines.
    pub const TEXT_LINE_HEIGHT: Pixels = px(16.);

    /// What a button shows, which sets its size (STYLE.md § Controls).
    #[derive(Debug, Clone, Copy)]
    pub enum Kind {
        /// A text button: 22 px tall.
        Text,
        /// An icon button: 24 px square.
        Icon,
    }

    /// Check the frame of a tool window: the title at the left of the title bar, `summary`
    /// after it, `last_button`, of `kind`, at its right, all centred in the bar, and
    /// `first_row` across the list at its top.
    pub fn assert_frame(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        summary: impl Into<Option<&'static str>>,
        (last_button, kind): (impl Into<ElementId>, Kind),
        first_row: impl Into<ElementId>,
    ) {
        let width = viewport_width(cx, window);
        assert_title(cx, window, summary);
        let button = bounds(cx, window, last_button);
        assert_eq!(button.right(), width - BUTTONS_RIGHT, "last button at the bar's right");
        match kind {
            Kind::Text => assert_eq!(button.size.height, BUTTON_HEIGHT),
            Kind::Icon => {
                assert_eq!((button.size.width, button.size.height), (ICON_BUTTON, ICON_BUTTON));
            }
        }
        assert_eq!(button.center().y, TITLE_BAR_MIDDLE, "button centred in the title bar");
        let row = bounds(cx, window, first_row);
        assert_eq!((row.left(), row.top()), (LIST_INSET, FIRST_ROW), "first row's corner");
        assert_eq!(
            (row.size.width, row.size.height),
            (width - LIST_INSET - LIST_INSET, ROW_HEIGHT)
        );
    }

    /// Check the text at the left of the title bar: the title past the traffic lights, then
    /// `summary`, if the window has one, 8 px after it.
    pub fn assert_title(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        summary: impl Into<Option<&'static str>>,
    ) {
        let title = bounds(cx, window, TITLE_BAR_ID);
        assert_eq!(title.left(), TITLE_LEFT, "title at the bar's left");
        assert_eq!(title.center().y, TITLE_BAR_MIDDLE, "title centred in the bar");
        if let Some(summary) = summary.into() {
            let summary = bounds(cx, window, summary);
            assert_eq!(summary.left(), title.right() + TITLE_GAP, "summary after the title");
            assert_eq!(summary.center().y, TITLE_BAR_MIDDLE, "summary centred in the bar");
        }
    }

    /// STYLE.md § Tool window: the note of the split and absorb windows takes one line of the
    /// title bar, centred, between the summary and the first button.
    pub fn assert_note_in_title_bar(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        (summary, note, first_button): (&'static str, &'static str, &'static str),
    ) {
        let note_at = bounds(cx, window, note);
        assert_eq!(note_at.center().y, TITLE_BAR_MIDDLE, "note centred in the title bar");
        assert_eq!(note_at.size.height, TEXT_LINE_HEIGHT, "note on one line");
        assert!(note_at.left() > bounds(cx, window, summary).right(), "note after the summary");
        assert!(
            note_at.right() < bounds(cx, window, first_button).left(),
            "note before the buttons"
        );
    }

    /// STYLE.md § File list: the column of the split and absorb windows, with its 1 px
    /// border at the right.
    pub const ROUTE_COLUMN: Pixels = px(320.);
    const BORDER: Pixels = px(1.);

    /// Check the left column of a window that routes changes: the files at its top, the
    /// commits under them with their heading `commits_count` and `keep`, their first row, and
    /// the panes from `current`, the row over them, to the window's right. Each row stands at
    /// the list inset. Each heading is a header: its text 12 px in, over a 1 px border.
    pub fn assert_route_column(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        first_file: impl Into<ElementId>,
        commits_count: impl Into<ElementId>,
        keep: impl Into<ElementId>,
        current: impl Into<ElementId>,
    ) {
        let width = viewport_width(cx, window);
        let row_right = ROUTE_COLUMN - BORDER - LIST_INSET;
        let file = bounds(cx, window, first_file);
        assert_eq!((file.left(), file.right()), (LIST_INSET, row_right), "file row");
        let keep = bounds(cx, window, keep);
        assert_eq!((keep.left(), keep.right()), (LIST_INSET, row_right), "commit row");
        assert_eq!(keep.size.height, ROW_HEIGHT);
        assert!(keep.top() > file.bottom(), "the commits stand under the files");
        let heading = bounds(cx, window, commits_count);
        assert_eq!(heading.left(), SIDE, "the commits' heading, as the files' heading");
        assert_eq!(heading.center().y + HEADER_HEIGHT / 2. + BORDER + LIST_INSET, keep.top());
        assert!(heading.top() > file.bottom(), "the heading stands under the files");
        let current = bounds(cx, window, current);
        let inset = (ROUTE_COLUMN + LIST_INSET, width - LIST_INSET);
        assert_eq!((current.left(), current.right()), inset, "panes' row, at the list inset");
    }

    /// Check a title bar's Refresh: an icon button centred in the bar, named `Refresh`.
    pub fn assert_refresh(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str) {
        let button = bounds(cx, window, id);
        assert_eq!((button.size.width, button.size.height), (ICON_BUTTON, ICON_BUTTON));
        assert_eq!(button.center().y, TITLE_BAR_MIDDLE, "Refresh centred in the title bar");
        assert_eq!(label(cx, window, id), "Refresh");
    }

    /// Check a row's own icon button: square, at the row's end inside its padding, centred
    /// in the row, and named `name`, its tooltip's text.
    pub fn assert_row_icon_button(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        row: impl Into<ElementId>,
        button: impl Into<ElementId> + Clone,
        name: &str,
    ) {
        let row = bounds(cx, window, row);
        let bounds = bounds(cx, window, button.clone());
        assert_eq!((bounds.size.width, bounds.size.height), (ICON_BUTTON, ICON_BUTTON));
        assert_eq!(bounds.right(), row.right() - ROW_PADDING, "inside the row's padding");
        assert_eq!(bounds.center().y, row.center().y, "centred in the row");
        assert_eq!(label(cx, window, button), name);
    }
}

fn rendered<R>(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    inspect: impl FnOnce(&gpui_kit::Window) -> R,
) -> R {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        inspect(window)
    })
}

/// The bounds of `id` in a fresh frame.
pub fn bounds(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    rendered(cx, window, |window| window.find(id).bounds())
}

/// The bounds of `id` inside `scope` in a fresh frame.
pub fn bounds_in(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    scope: impl Into<ElementId>,
    id: impl Into<ElementId>,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        window.within(scope).find(id).bounds()
    })
}

/// Whether `id` is in a fresh frame.
pub fn shown(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    rendered(cx, window, |window| window.try_find(id).is_some())
}

/// The accessible name of `id`; empty without one.
pub fn label(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) -> String {
    rendered(cx, window, |window| window.find(id).label().unwrap_or_default().to_owned())
}

/// For each of the `items` items of the right-click menu of `chip`, inside `scope` where
/// given: its label, and the clipboard's text after a click on it.
pub fn copied_from_menu(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    scope: Option<&ElementId>,
    chip: &ElementId,
    items: usize,
) -> Vec<(String, String)> {
    (0..items)
        .map(|ix| {
            act(cx, window, |window, cx| {
                window.render_frame(cx);
                match scope {
                    Some(scope) => window.within(scope.clone()).right_click(chip.clone(), cx),
                    None => window.right_click(chip.clone(), cx),
                }
            });
            cx.run_until_parked();
            let item = ElementId::Integer(ix as u64);
            let label = label(cx, window, item.clone());
            click_and_wait(cx, window, item);
            let copied = cx.read_from_clipboard().and_then(|item| item.text());
            (label, copied.expect("the item copies text"))
        })
        .collect()
}

/// The role and accessible name in the current frame.
pub fn named(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
) -> (Option<gpui_kit::Role>, Option<String>) {
    act(cx, window, |window, _| {
        let element = window.find(id);
        (element.role(), element.label().map(str::to_owned))
    })
}

pub fn role(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
) -> Option<gpui_kit::Role> {
    rendered(cx, window, |window| window.find(id).role())
}

pub fn viewport_width(cx: &mut TestAppContext, window: AnyWindowHandle) -> gpui_kit::Pixels {
    act(cx, window, |window, _| window.viewport_size().width)
}

/// Whether the control takes a click: it does not report itself off.
pub fn is_enabled(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
) -> bool {
    rendered(cx, window, |window| window.find(id).disabled() != Some(true))
}

pub fn is_toggled(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
) -> bool {
    rendered(cx, window, |window| window.find(id).checked() == Some(true))
}

/// Click where the foot of the vertical scrollbar of the list `id` is, or would be: in the
/// 6 px of its thumb, which starts 4 px from the right edge, over the inset of the list.
pub fn click_bar_foot(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str) {
    const FROM_RIGHT: gpui_kit::Pixels = gpui_kit::px(7.);
    const FROM_BOTTOM: gpui_kit::Pixels = gpui_kit::px(6.);
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        let size = window.find(id).bounds().size;
        let foot = gpui_kit::point(size.width - FROM_RIGHT, size.height - FROM_BOTTOM);
        window.click_at(id, foot, cx);
    });
    cx.run_until_parked();
    settle_scroll(cx, window);
}

pub fn right_click(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        window.right_click(id, cx);
    });
    cx.run_until_parked();
}

pub fn is_selected(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
) -> bool {
    rendered(cx, window, |window| window.find(id).selected() == Some(true))
}

/// Resolves without conflicts to `A b C`.
pub fn clean_merge() -> MergeDocument {
    doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n")
}

/// One conflict at line 2.
pub fn conflict_merge() -> MergeDocument {
    doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n")
}

/// `merge` of `left` and `right` conflicts in `a.txt`; `child` adds `b.txt`; the working
/// copy sits on `child`, on disk, and inherits the conflict with it.
pub fn stacked() -> (Fixture, Committed, Committed) {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n")]);
    let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
    let child = fixture.commit_merged(&[&merge], "child", &[("b.txt", b"b\n")]);
    fixture.check_out(&[&child]);
    fixture.check_out_to_disk();
    (fixture, merge, child)
}

/// Whether `window` shows the element `id`.
pub fn shows(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str) -> bool {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
}
