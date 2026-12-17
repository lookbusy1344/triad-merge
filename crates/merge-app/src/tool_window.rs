//! The frame of the tool windows (directory, stack, history, absorb), after the panels of
//! Zed's git panel and project panel and `docs/STYLE.md`: a header across the top with a
//! summary at the left and the window's buttons at the right, a status line under it, the
//! window's lists, and an optional footer. Escape in a list, Cancel (⌘W) and Save & Exit (⌘Q)
//! close the window as its close button does: a tool window has nothing to save.

use std::rc::Rc;

use crate::decorations::{self, Fit};
use crate::window::{OpenError, Opening};
use crate::{ExitCode, Finish, alert, ignore_closed_view};
use gpui_kit::assets::IconName;
use gpui_kit::base::ObservedElement;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Div, ElementId, Entity,
    FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Role,
    SharedString, Size, Stateful, StatefulInteractiveElement as _, Styled as _, Task,
    TestSupportExt as _, Window, WindowBounds, WindowOptions, div, px,
};

/// The key context of a tool window, in which Cancel and Save & Exit bind.
pub(crate) const CONTEXT: &str = "ToolWindow";
/// The header, as tall as Zed's panel headers (`docs/STYLE.md`).
const HEADER_HEIGHT: Pixels = px(32.);
/// The height of the header's summary: a button's, so it lines up with the buttons.
const SUMMARY_HEIGHT: Pixels = crate::button::HEIGHT;
/// The space between the header's or status line's text and the window's sides. With the
/// list's inset and a row's padding, a row's text lines up with it.
pub(crate) const SIDE: Pixels = px(12.);
/// The space above and below the status line's text (`docs/STYLE.md`).
const STATUS_PADDING: Pixels = px(4.);
/// The space at each side of a note in the header, inside the fill of a warning: the side
/// padding of a small button in Zed (`docs/STYLE.md`).
const NOTE_INSET: Pixels = px(4.);

/// Open a tool window of `size` that holds the `theme` setting and `colours`' ID chips. `close` says whether its close
/// button may close it.
pub(crate) fn open<V: Render>(
    theme: merge_config::settings::Theme,
    colours: merge_config::settings::Colours,
    size: Size<Pixels>,
    title: Option<SharedString>,
    close: fn(&mut V, &mut Window, &mut Context<V>) -> bool,
    cx: &mut App,
    build: impl FnOnce(FocusHandle, &mut Context<V>) -> V + 'static,
) -> Opening<V> {
    crate::apply_theme(theme, &colours, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(None, size, cx))),
        ..crate::menu_bar::plain_options()
    };
    crate::window::open_window(options, cx, move |window, cx| {
        if let Some(title) = title {
            window.set_window_title(&title);
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let view = cx.new(|cx| build(focus, cx));
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |view, cx| close(view, window, cx)).unwrap_or(true)
        });
        view
    })
}

type ExitFn = dyn Fn(ExitCode, &mut App);

/// A close waits for the tool's jobs to land. An open child takes focus first.
pub(crate) struct Close {
    exit: Rc<ExitFn>,
    requested: bool,
}

impl Close {
    pub(crate) fn new(exit: impl Fn(ExitCode, &mut App) + 'static) -> Self {
        Self { exit: Rc::new(exit), requested: false }
    }

    pub(crate) fn request(
        &mut self,
        child: Option<AnyWindowHandle>,
        busy: bool,
        code: ExitCode,
        cx: &mut App,
    ) -> bool {
        if raise(child, cx) {
            return false;
        }
        self.requested = true;
        self.finish_if_ready(busy, code, cx)
    }

    pub(crate) fn finish_if_ready(&self, busy: bool, code: ExitCode, cx: &mut App) -> bool {
        if self.requested && !busy {
            let exit = Rc::clone(&self.exit);
            cx.defer(move |cx| exit(code, cx));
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

/// Run the callback once the child releases its window borrow.
pub(crate) fn on_finish<V: 'static>(
    view: &Entity<V>,
    finish: impl Fn(&mut V, ExitCode, &mut Context<V>) + Clone + 'static,
    cx: &mut App,
) {
    let view = view.downgrade();
    cx.set_global(Finish::new(move |code, cx| {
        let (view, finish) = (view.clone(), finish.clone());
        cx.defer(move |cx| ignore_closed_view(view.update(cx, |view, cx| finish(view, code, cx))));
    }));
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

/// A tool window's root: it fills the window in the theme's colours at the chrome's text
/// size, holds the key context and, where triad draws the frame, the title bar, and closes
/// the window on Cancel, Save & Exit, a list's Escape or the title bar's close button when
/// `close` allows it.
pub(crate) fn frame(
    fit: &Fit,
    title: SharedString,
    window: &Window,
    cx: &App,
    close: impl Fn(&mut Window, &mut App) -> bool + Clone + 'static,
) -> Stateful<Div> {
    let theme = cx.theme();
    let leave = close.clone();
    let quit = close.clone();
    let bar = close.clone();
    let bar = move |window: &mut Window, cx: &mut App| close_if(&bar, window, cx);
    decorations::plain_root("tool-window", fit, title, bar, window, cx)
        .key_context(CONTEXT)
        .bg(theme.background)
        .text_color(theme.foreground)
        .text_xs()
        .on_action(move |_: &crate::Cancel, window, cx| close_if(&close, window, cx))
        .on_action(move |_: &crate::SaveAndExit, window, cx| close_if(&quit, window, cx))
        .on_action(move |_: &crate::pick_list::Leave, window, cx| close_if(&leave, window, cx))
}

fn close_if(close: &impl Fn(&mut Window, &mut App) -> bool, window: &mut Window, cx: &mut App) {
    if close(window, cx) {
        window.remove_window();
    }
}

/// The header: `summary` at the left, muted, then `buttons` at the right, over a border
/// outside its height.
pub(crate) fn header(
    id: &'static str,
    summary: Option<SharedString>,
    buttons: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    header_with_note(id, summary, None, buttons, cx)
}

/// [`header`] with `note`, from [`header_note`], before the buttons.
pub(crate) fn header_with_note(
    id: &'static str,
    summary: Option<SharedString>,
    note: Option<AnyElement>,
    buttons: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let summary = summary.unwrap_or_default();
    let bar = h_flex().h(HEADER_HEIGHT).px(SIDE).gap_2().justify_between();
    let end = h_flex().flex_1().min_w_0().justify_end().gap_2().children(note);
    div().flex_none().border_b_1().border_color(theme.border).child(
        bar.child(
            div()
                .id(id)
                .test_support()
                .role(Role::Status)
                .aria_label(summary.clone())
                .flex()
                .items_center()
                .h(SUMMARY_HEIGHT)
                .min_w_0()
                .text_color(theme.muted_foreground)
                .child(div().min_w_0().truncate().child(summary)),
        )
        .child(end.child(h_flex().flex_none().gap_1().children(buttons))),
    )
}

/// The note on the line of the header, before the buttons: one line that ends in an
/// ellipsis, with the whole text in its tooltip and its accessible name. Its place stays the
/// same as a note comes and goes, so the lists under the header never move.
pub(crate) fn header_note(id: &'static str, note: Option<&Note>, cx: &App) -> Option<AnyElement> {
    let theme = cx.theme();
    note.map(|note| {
        let (role, text) = match note {
            Note::Outcome(text) => (Role::Status, text),
            Note::Warning(text) | Note::Error(text) => (Role::Alert, text),
        };
        let line = div()
            .id(ElementId::Name(id.into()))
            .tooltip(crate::tooltip::build(text.clone()))
            .test_support()
            .role(role)
            .aria_label(text.clone())
            .min_w_0()
            .px(NOTE_INSET)
            .rounded_sm()
            .line_height(alert::LINE_HEIGHT)
            .child(one_line(text));
        let line = match note {
            Note::Outcome(_) => line.text_color(theme.muted_foreground),
            Note::Warning(_) => alert::banner_style(line, theme.warning, theme),
            Note::Error(_) => alert::style(line, theme.danger),
        };
        line.truncate().into_any_element()
    })
}

/// `text` with its line breaks as spaces, for a place that holds one line.
fn one_line(text: &SharedString) -> SharedString {
    if text.contains('\n') { text.replace('\n', " ").into() } else { text.clone() }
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
    /// An outcome that leaves the user something to do.
    Warning(SharedString),
    /// Why an action failed.
    Error(SharedString),
}

impl Note {
    /// The note for `error`, in the run's language.
    pub(crate) fn failed(error: &(dyn std::error::Error + 'static)) -> Self {
        Self::Error(crate::error_text::describe(error).into())
    }

    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Outcome(text) | Self::Warning(text) | Self::Error(text) => text,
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
        Note::Warning(text) => {
            alert::banner_style(line(id, Role::Alert, text.clone()), theme.warning, theme)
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

    use gpui_kit::{AnyWindowHandle, TestAppContext};

    use super::Close;
    use crate::ExitCode;
    use crate::window::OpenError;

    /// The exit code each test closes with.
    const CODE: ExitCode = ExitCode::Resolved;

    /// A close whose exit records its code.
    fn recording() -> (Close, Rc<Cell<Option<ExitCode>>>) {
        let exited = Rc::new(Cell::new(None));
        let record = Rc::clone(&exited);
        (Close::new(move |code, _| record.set(Some(code))), exited)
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
