//! The frame of the tool windows (directory, stack, history, absorb), after the panels of
//! Zed's git panel and project panel and `docs/STYLE.md`: a title bar with the title and a
//! summary at the left and the window's buttons at the right, a status line under it, the
//! window's lists, and an optional footer. Escape in a list, Cancel (⌘W) and Save & Exit (⌘Q)
//! close the window as its close button does: a tool window has nothing to save.

use crate::closing::Written;
use crate::decorations::{self, Fit};
use crate::pick_list;
use crate::scale::at_base;
use crate::window::{OpenError, Opening};
use crate::{ExitCode, Finish, alert, ignore_closed_view, menu_bar};
use gpui_kit::AbsoluteLength;
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::base::ObservedElement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Div, ElementId, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Render, Role,
    SharedString, Size, Stateful, StatefulInteractiveElement as _, Styled as _, Task,
    TestSupportExt as _, WeakEntity, Window, WindowBounds, WindowOptions, canvas, div, px,
};

/// The key context of a tool window, in which Cancel and Save & Exit bind.
pub(crate) const CONTEXT: &str = "TriadToolWindow";
/// The header, as tall as Zed's panel headers (`docs/STYLE.md`).
const HEADER_HEIGHT: Rems = at_base(32.);
/// The height of the header's summary: a button's, so it lines up with the buttons.
const SUMMARY_HEIGHT: Rems = crate::button::HEIGHT;
/// The space between the header's or status line's text and the window's sides. With the
/// list's inset and a row's padding, a row's text lines up with it.
pub(crate) const SIDE: Rems = at_base(12.);
/// The space above and below the status line's text (`docs/STYLE.md`).
const STATUS_PADDING: Rems = at_base(4.);
/// The space at each side of a note in the header, inside the fill of a warning: the side
/// padding of a small button in Zed (`docs/STYLE.md`).
const NOTE_INSET: Rems = at_base(4.);

/// What a tool window looks like when it opens.
pub(crate) struct Look {
    pub theme: merge_config::settings::Theme,
    pub colours: merge_config::settings::Colours,
    /// The base size: the text of the panes.
    pub text: Pixels,
    pub size: Size<AbsoluteLength>,
    pub title: Option<SharedString>,
}

/// Open a tool window of `size` at the base size `text`, which holds the `theme` setting and
/// `colours`' ID chips. `close` says whether its close button may close it.
pub(crate) fn open<V: Render>(
    Look { theme, colours, text, size, title }: Look,
    close: fn(&mut V, &mut Window, &mut Context<V>) -> bool,
    finish: &Finish,
    cx: &mut App,
    build: impl FnOnce(FocusHandle, &mut Context<V>) -> V + 'static,
) -> Opening<V> {
    if let Err(over) = crate::window::apply_look(theme, &colours, text, finish, cx) {
        return Task::ready(Err(over));
    }
    let size = size.map(|side| side.to_pixels(cx.theme().font_size));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(None, size, cx))),
        ..menu_bar::window_options(cx)
    };
    crate::window::open_window(options, finish, cx, move |window, cx| {
        if let Some(title) = title {
            window.set_window_title(&title);
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let view = cx.new(|cx| build(focus, cx));
        let weak = view.downgrade();
        crate::closing::on_close(window, cx, move |window, cx| {
            weak.update(cx, |view, cx| close(view, window, cx)).unwrap_or(true)
        });
        view
    })
}

/// A close waits for the tool's jobs to land. An open child takes focus first.
pub(crate) struct Close {
    finish: Finish,
    requested: bool,
}

impl Close {
    pub(crate) fn new(finish: Finish) -> Self {
        Self { finish, requested: false }
    }

    pub(crate) const fn finish(&self) -> &Finish {
        &self.finish
    }

    /// The [`Finish`] of a child window of `view`: run `ended` on `view` once the child
    /// releases its window borrow. The problems of the child go to the opener of the tool.
    pub(crate) fn child_finish<V: 'static>(
        &self,
        view: WeakEntity<V>,
        ended: impl Fn(&mut V, ExitCode, &mut Context<V>) + Clone + 'static,
    ) -> Finish {
        self.finish.for_kept_child(move |code, cx| {
            let (view, ended) = (view.clone(), ended.clone());
            cx.defer(move |cx| {
                ignore_closed_view(view.update(cx, |view, cx| ended(view, code, cx)));
            });
        })
    }

    pub(crate) fn request(
        &mut self,
        child: Option<AnyWindowHandle>,
        busy: bool,
        code: ExitCode,
        cx: &mut App,
    ) -> bool {
        // A removed child can still write. The end of the run waits for that.
        if raise(child.filter(|child| cx.windows().contains(child)), cx) {
            return false;
        }
        self.requested = true;
        self.finish_if_ready(busy, code, cx)
    }

    /// Take back a close that waits. Tells whether one did.
    pub(crate) fn withdraw(&mut self) -> bool {
        std::mem::take(&mut self.requested)
    }

    pub(crate) fn finish_if_ready(&self, busy: bool, code: ExitCode, cx: &mut App) -> bool {
        if self.requested && !busy {
            let finish = self.finish.clone();
            cx.defer(move |cx| finish.call(code, cx));
            return true;
        }
        false
    }

    /// Settle the open of a child window: the window and its view, or the platform's
    /// refusal. A close that waits finishes on either outcome once no other job runs (`busy`
    /// false): an opened child closes with the tool, and a refusal is logged. Otherwise the
    /// outcome comes back to the tool.
    pub(crate) fn settle_child<C>(
        &self,
        opened: Result<(AnyWindowHandle, C), OpenError>,
        busy: bool,
        code: ExitCode,
        cx: &mut App,
    ) -> Option<Result<(AnyWindowHandle, C), OpenError>> {
        if !self.finish_if_ready(busy, code, cx) {
            return Some(opened);
        }
        match opened {
            Ok((child, _)) => remove(child, cx),
            Err(error) => {
                tracing::warn!(%error, "a child window failed to open as the tool closed");
            }
        }
        None
    }
}

/// Close `child`, unless it has closed already.
pub(crate) fn remove(child: AnyWindowHandle, cx: &mut App) {
    ignore_closed_view(child.update(cx, |_, window, _| window.remove_window()));
}

pub(crate) fn raise(child: Option<AnyWindowHandle>, cx: &mut App) -> bool {
    let Some(child) = child else { return false };
    cx.defer(move |cx| {
        ignore_closed_view(child.update(cx, |_, window, _| window.activate_window()));
    });
    true
}

pub(crate) fn receive<V: 'static, T: 'static>(
    task: Task<T>,
    receive: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) {
    cx.spawn(async move |this, cx| {
        let result = task.await;
        ignore_closed_view(this.update(cx, |this, cx| receive(this, result, cx)));
    })
    .detach();
}

/// [`receive`] for a job that writes. When the window of `finish` is gone, the problems of the
/// job go to its opener.
pub(crate) fn receive_written<V: 'static, T: 'static>(
    task: Task<Written<T>>,
    finish: &Finish,
    receive: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) {
    let finish = finish.clone();
    cx.spawn(async move |this, cx| {
        let written = task.await;
        if finish.is_over() {
            return;
        }
        ignore_closed_view(this.update(cx, |this, cx| {
            written.show(|result| receive(this, result, cx));
        }));
    })
    .detach();
}

/// [`receive`] for a window that `V` opens over itself, whose end is `finish`. The window
/// closes when the view goes, also when another view takes the place of `V` in its window.
pub(crate) fn receive_child<V: 'static, C: 'static>(
    opening: Task<Result<(AnyWindowHandle, C), OpenError>>,
    finish: Finish,
    receive: impl FnOnce(&mut V, Result<(AnyWindowHandle, C), OpenError>, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) {
    cx.spawn(async move |this, cx| {
        let opened = opening.await;
        let child = opened.as_ref().ok().map(|(child, _)| *child);
        let received = this.update(cx, |this, cx| {
            if let Some(child) = child {
                close_with_view(child, cx);
            }
            receive(this, opened, cx);
        });
        cx.update(|cx| {
            if let (Err(_), Some(child)) = (received, child) {
                remove(child, cx);
            }
            finish.received(cx);
        });
    })
    .detach();
}

/// Close `child` when the view of `cx` goes, unless it has closed already.
pub(crate) fn close_with_view<V: 'static>(child: AnyWindowHandle, cx: &Context<V>) {
    cx.on_release(move |_, cx| remove(child, cx)).detach();
}

/// What the title bar of a tool window shows: the title and the muted `summary` at the left,
/// the `note` of [`header_note`] and the `buttons` at the right.
pub(crate) struct Bar<B> {
    pub title: SharedString,
    /// The ID of the summary and its text, blank until the list lands. None for a window with
    /// nothing to count.
    pub summary: Option<(&'static str, Option<SharedString>)>,
    pub note: Option<AnyElement>,
    pub buttons: B,
}

/// A tool window's root: it fills the window in the theme's colours at the chrome's text
/// size, holds the key context and the title bar `bar`, and closes the window on Cancel,
/// Save & Exit, a list's Escape or the title bar's close button when `close` allows it.
pub(crate) fn frame<E: IntoElement>(
    fit: &Fit,
    bar: Bar<impl IntoIterator<Item = E>>,
    window: &Window,
    cx: &App,
    close: impl Fn(&mut Window, &mut App) -> bool + Clone + 'static,
) -> Stateful<Div> {
    let theme = cx.theme();
    let leave = close.clone();
    let quit = close.clone();
    let button = close.clone();
    let title_bar = menu_bar::title_bar(window.is_fullscreen(), pick_list::shade(theme))
        .on_close_window(move |_, window, cx| close_if(&button, window, cx))
        .child(bar_content(bar, cx));
    v_flex()
        .id("tool-window")
        .size_full()
        // The title bar is part of the content, so the window grows by the frame alone.
        .child(fit.probe(Pixels::ZERO))
        .key_context(CONTEXT)
        .bg(theme.background)
        .text_color(theme.foreground)
        .text_xs()
        .on_action(move |_: &crate::Cancel, window, cx| close_if(&close, window, cx))
        .on_action(move |_: &crate::SaveAndExit, window, cx| close_if(&quit, window, cx))
        .on_action(move |_: &crate::pick_list::Leave, window, cx| close_if(&leave, window, cx))
        .child(title_bar)
}

/// How fast the title and the note of a full bar shrink, against 1 for the summary: the title
/// gives up all its width first, then the note.
const TITLE_SHRINK: f32 = 1_000_000.;
const NOTE_SHRINK: f32 = 1000.;

/// The parts of `bar` on the line of the title bar.
fn bar_content<E: IntoElement>(bar: Bar<impl IntoIterator<Item = E>>, cx: &App) -> Div {
    let Bar { title, summary, note, buttons } = bar;
    let muted = pick_list::shaded_muted(cx.theme());
    let mut title = decorations::title(title, cx).flex_none();
    title.style().flex_shrink = Some(TITLE_SHRINK);
    let mut note = h_flex().flex_auto().min_w_0().justify_end().children(note);
    note.style().flex_shrink = Some(NOTE_SHRINK);
    // The buttons claim a press, as the mark does (`toolbar::mark`): the bar is the caption of
    // the window on Windows.
    let buttons = h_flex()
        .flex_none()
        .gap_1()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .children(buttons);
    let line = h_flex()
        .absolute()
        .inset_0()
        .pr(SIDE)
        .gap_2()
        .child(title)
        .children(summary.map(|(id, text)| div().min_w_0().child(summary_line(id, text, muted))))
        .child(note)
        .child(buttons);
    // gpui-component's bar is at least as wide as its content, so the line is absolute: a long
    // title then shrinks and does not push the buttons out of the window.
    div().relative().flex_1().h_full().child(line)
}

fn close_if(close: &impl Fn(&mut Window, &mut App) -> bool, window: &mut Window, cx: &mut App) {
    if close(window, cx) {
        window.remove_window();
    }
}

/// The header of a list in a window: `summary` at the left, muted, then `buttons` at the
/// right, over a border outside its height.
pub(crate) fn header(
    id: &'static str,
    summary: Option<SharedString>,
    buttons: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let bar = h_flex().h(HEADER_HEIGHT).px(SIDE).gap_2().justify_between();
    div().flex_none().border_b_1().border_color(theme.border).child(
        bar.child(summary_line(id, summary, theme.muted_foreground))
            .child(h_flex().flex_none().gap_1().children(buttons)),
    )
}

/// [`header`] without buttons, over a form or a list of its own: on the shade of a form.
pub(crate) fn shaded_header(id: &'static str, summary: Option<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    let bar = h_flex().h(HEADER_HEIGHT).px(SIDE);
    div()
        .flex_none()
        .border_b_1()
        .border_color(theme.border)
        .bg(pick_list::shade(theme))
        .child(bar.child(summary_line(id, summary, pick_list::shaded_muted(theme))))
}

/// The summary of a header, in `muted`.
fn summary_line(
    id: &'static str,
    summary: Option<SharedString>,
    muted: Hsla,
) -> impl IntoElement + use<> {
    let summary = summary.unwrap_or_default();
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(summary.clone())
        .flex()
        .items_center()
        .h(SUMMARY_HEIGHT)
        .min_w_0()
        .text_color(muted)
        .child(div().min_w_0().truncate().child(summary))
}

/// The note on the line of the title bar, before the buttons: one line that ends in an
/// ellipsis, with the whole text in its tooltip and its accessible name. Its place stays the
/// same as a note comes and goes, so the lists under the bar never move.
pub(crate) fn header_note(id: &'static str, note: Option<&Note>, cx: &App) -> Option<AnyElement> {
    let theme = cx.theme();
    note.map(|note| {
        let role = match note {
            Note::Outcome(_) => Role::Status,
            Note::Warning { .. } | Note::Error(_) => Role::Alert,
        };
        let (text, full) = (note.line(), note.full());
        let line = div()
            .id(ElementId::Name(id.into()))
            .tooltip(crate::tooltip::build(full.clone()))
            .test_support()
            .role(role)
            .aria_label(full.clone())
            .min_w_0()
            .px(NOTE_INSET)
            .rounded_sm()
            .line_height(alert::LINE_HEIGHT)
            .relative()
            .child(one_line(text))
            .children(cfg!(debug_assertions).then(|| overflow_check(one_line(text))));
        let line = match note {
            Note::Outcome(_) => line.text_color(pick_list::shaded_muted(theme)),
            Note::Warning { .. } => alert::banner_style(line, theme.warning, theme),
            Note::Error(_) => alert::style(line, theme.danger),
        };
        line.truncate().into_any_element()
    })
}

/// The text widths that a debug build tolerates past the space of a note, for rounding.
const OVERFLOW_TOLERANCE: Pixels = px(0.5);

thread_local! {
    /// The notes that a debug build has logged as too wide, so each one logs once.
    static OVERFLOWED: std::cell::RefCell<std::collections::HashSet<SharedString>> =
        std::cell::RefCell::default();
}

/// In a debug build, a zero-paint layer over the note `text` that logs a warning when the
/// text is wider than its line, in the real font. The ellipsis then hides part of the note,
/// which STYLE.md § Errors asks to keep short.
fn overflow_check(text: SharedString) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let style = window.text_style();
            let size = style.font_size.to_pixels(window.rem_size());
            let run = style.to_run(text.len());
            let width = window.text_system().shape_line(text.clone(), size, &[run], None).width;
            let space = bounds.size.width - NOTE_INSET.to_pixels(window.rem_size()) * 2.;
            if width > space + OVERFLOW_TOLERANCE
                && OVERFLOWED.with(|seen| seen.borrow_mut().insert(text.clone()))
            {
                tracing::warn!(?width, ?space, %text, "a note is wider than its line; shorten it");
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// The parts between the lines of a note, on the one line of the header.
const NOTE_PARTS: &str = " · ";

/// `text` with each line break as [`NOTE_PARTS`], for a place that holds one line. The parts
/// of a note have no full stop, so the mark keeps them apart.
fn one_line(text: &SharedString) -> SharedString {
    if text.contains('\n') { text.replace('\n', NOTE_PARTS).into() } else { text.clone() }
}

/// The icon on the header's button that lists again.
pub(crate) const REFRESH_ICON: IconName = IconName::RefreshCw;

/// The header's button that lists again: an icon button whose tooltip, `Refresh`, is also its
/// accessible name.
pub(crate) fn refresh_button(
    id: &'static str,
    disabled: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = crate::strings::refresh();
    icon_button(id, REFRESH_ICON, (label.clone(), label), disabled, on_click)
}

/// A ghost icon button with the accessible name `label`, in a box that shows `tip`.
pub(crate) fn icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    (label, tip): (SharedString, SharedString),
    disabled: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let button = Button::new(id.clone())
        .ghost()
        .small()
        .icon(icon)
        .accessibility_label(label)
        .disabled(disabled)
        .on_click(on_click);
    crate::tooltip::wrap(id, button, crate::tooltip::build(tip))
}

/// A header button that changes nothing.
pub(crate) fn button(
    id: &'static str,
    label: SharedString,
    disabled: bool,
    cx: &gpui_kit::App,
) -> Button {
    crate::button::outlined(id, label, cx).disabled(disabled)
}

/// The header button that writes: the window's one default action.
pub(crate) fn write_button(
    id: &'static str,
    label: SharedString,
    disabled: bool,
    cx: &gpui_kit::App,
) -> Button {
    crate::button::default_action(id, label, cx).disabled(disabled)
}

/// What a tool window's status line says.
#[derive(Debug, Clone)]
pub(crate) enum Note {
    /// The outcome of an action, such as what absorb moved.
    Outcome(SharedString),
    /// An outcome that leaves the user something to do: its line, and the whole text when
    /// the line gives less.
    Warning { line: SharedString, full: Option<SharedString> },
    /// Why an action failed.
    Error(SharedString),
}

impl Note {
    /// The note for `error`, in the run's language.
    pub(crate) fn failed(error: &(dyn std::error::Error + 'static)) -> Self {
        Self::Error(crate::error_text::describe(error).into())
    }

    /// A warning that `text` gives whole.
    pub(crate) fn warning(text: impl Into<SharedString>) -> Self {
        Self::Warning { line: text.into(), full: None }
    }

    pub(crate) fn text(&self) -> &str {
        self.line()
    }

    /// The line of the note.
    fn line(&self) -> &SharedString {
        match self {
            Self::Outcome(text) | Self::Warning { line: text, .. } | Self::Error(text) => text,
        }
    }

    /// The whole text of the note, for its tooltip, its accessible name and a status line
    /// that wraps.
    pub(crate) fn full(&self) -> &SharedString {
        match self {
            Self::Warning { full: Some(full), .. } => full,
            _ => self.line(),
        }
    }
}

/// The status line under the header, wrapping: an outcome muted, a warning as a banner, an
/// error as an alert in `danger`.
pub(crate) fn status(
    id: &'static str,
    note: Option<&Note>,
    cx: &App,
) -> Option<ObservedElement<Stateful<Div>>> {
    let theme = cx.theme();
    note.map(|note| match note {
        Note::Outcome(text) => {
            line(id, Role::Status, text.clone()).text_color(theme.muted_foreground)
        }
        Note::Warning { .. } => {
            alert::banner_style(line(id, Role::Alert, note.full().clone()), theme.warning, theme)
        }
        Note::Error(text) => alert::style(line(id, Role::Alert, text.clone()), theme.danger),
    })
}

/// What the status line shows: `note`, or `blocked`, why the write button is off, in place
/// of an outcome. A warning or an error stays, because it asks for more attention.
pub(crate) fn note_or_blocked(note: Option<&Note>, blocked: Option<SharedString>) -> Option<Note> {
    match (note, blocked) {
        (None | Some(Note::Outcome(_)), Some(reason)) => Some(Note::Outcome(reason)),
        (note, _) => note.cloned(),
    }
}

/// The footer: a line of text over the window's bottom edge, such as a preview's result.
pub(crate) fn footer(
    id: &'static str,
    text: SharedString,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    line(id, Role::Status, text).flex_none().border_t_1().border_color(cx.theme().border)
}

fn line(id: &'static str, role: Role, text: SharedString) -> ObservedElement<Stateful<Div>> {
    div()
        .id(ElementId::Name(id.into()))
        .test_support()
        .role(role)
        .aria_label(text.clone())
        .px(SIDE)
        .py(STATUS_PADDING)
        .line_height(alert::LINE_HEIGHT)
        .whitespace_normal()
        .child(text)
}

/// The space under the header that holds a window's lists.
pub(crate) fn body() -> Div {
    div().flex().flex_1().min_h_0()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext};

    use super::Close;
    use crate::window::OpenError;
    use crate::{ExitCode, Finish};

    /// The exit code each test closes with.
    const CODE: ExitCode = ExitCode::Resolved;

    #[test]
    fn the_lines_of_a_note_show_apart_on_one_line() {
        let note = "Split 2 changes into 1 commit\nThe working copy is stale".into();
        assert_eq!(
            super::one_line(&note),
            "Split 2 changes into 1 commit · The working copy is stale"
        );
    }

    /// A title bar line `width` wide with `note` before its buttons.
    struct NoteProbe {
        width: gpui_kit::Pixels,
        title: gpui_kit::SharedString,
        note: super::Note,
    }

    impl gpui_kit::Render for NoteProbe {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            let note = super::header_note("note", Some(&self.note), cx);
            let buttons = [gpui_kit::div()];
            let bar = super::Bar { title: self.title.clone(), summary: None, note, buttons };
            gpui_kit::div().flex().w(self.width).child(super::bar_content(bar, cx))
        }
    }

    /// A log writer that keeps what it is given.
    #[derive(Clone, Default)]
    struct Logged(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Logged {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The warnings that a frame of a title bar `width` wide logs with `title` and `note` on it.
    fn warnings(
        cx: &mut TestAppContext,
        width: f32,
        title: &'static str,
        note: &'static str,
    ) -> String {
        cx.update(gpui_kit::init);
        let note = super::Note::Outcome(note.into());
        let logged = Logged::default();
        let writer = logged.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let window = cx.add_window(|_, _| NoteProbe {
                width: gpui_kit::px(width),
                title: title.into(),
                note,
            });
            cx.update_window(window.into(), |_, window, cx| window.render_frame(cx))
                .expect("window open");
        });
        let bytes = logged.0.lock().expect("log lock").clone();
        String::from_utf8(bytes).expect("utf-8 log")
    }

    #[gpui_kit::test]
    fn a_debug_build_warns_of_a_note_wider_than_its_line(cx: &mut TestAppContext) {
        let log = warnings(
            cx,
            200.,
            "",
            "Absorbed 12 hunks into 3 commits · 12 hunks stay in @ · Moved 12 changes",
        );
        assert!(log.contains("a note is wider than its line; shorten it"), "{log}");
        assert!(
            log.contains("Absorbed 12 hunks into 3 commits"),
            "the warning names the note: {log}"
        );
    }

    #[gpui_kit::test]
    fn a_note_that_fits_its_line_logs_nothing(cx: &mut TestAppContext) {
        assert_eq!(warnings(cx, 1200., "", "The absorb is undone"), "");
    }

    /// STYLE.md § Tool windows: the note keeps its width, and the title gives way.
    #[gpui_kit::test]
    fn a_long_title_gives_way_to_the_note(cx: &mut TestAppContext) {
        let title = "History of a/long/path/that/takes/the/whole/of/the/title/bar/by/itself.txt";
        assert_eq!(warnings(cx, 400., title, "The absorb is undone"), "");
    }

    /// A close whose exit records its code.
    fn recording() -> (Close, Rc<Cell<Option<ExitCode>>>) {
        let exited = Rc::new(Cell::new(None));
        let record = Rc::clone(&exited);
        (Close::new(Finish::new(move |code, _| record.set(Some(code)))), exited)
    }

    fn refused() -> Result<(AnyWindowHandle, ()), OpenError> {
        Err(OpenError::Window(anyhow::anyhow!("the platform refused the window")))
    }

    #[gpui_kit::test]
    fn a_refused_child_ends_a_close_that_waited_for_it(cx: &mut TestAppContext) {
        let (mut close, exited) = recording();
        let settled = cx.update(|cx| {
            assert!(!close.request(None, true, CODE, cx), "the close waits for the child");
            close.settle_child(refused(), false, CODE, cx)
        });
        cx.run_until_parked();
        assert!(settled.is_none(), "the refusal shows nowhere: the window closes");
        assert_eq!(exited.get(), Some(CODE));
    }

    #[gpui_kit::test]
    fn a_refused_child_comes_back_when_no_close_waits(cx: &mut TestAppContext) {
        let (close, exited) = recording();
        let settled = cx.update(|cx| close.settle_child(refused(), false, CODE, cx));
        cx.run_until_parked();
        assert!(matches!(settled, Some(Err(OpenError::Window(_)))), "{settled:?}");
        assert_eq!(exited.get(), None);
    }

    #[gpui_kit::test]
    fn a_refused_child_leaves_the_close_waiting_while_another_job_runs(cx: &mut TestAppContext) {
        let (mut close, exited) = recording();
        let settled = cx.update(|cx| {
            close.request(None, true, CODE, cx);
            close.settle_child(refused(), true, CODE, cx)
        });
        cx.run_until_parked();
        assert!(matches!(settled, Some(Err(OpenError::Window(_)))), "{settled:?}");
        assert_eq!(exited.get(), None);
    }
}
