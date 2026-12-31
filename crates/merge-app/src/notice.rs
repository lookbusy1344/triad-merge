//! What a window tells the user about its work. An outcome or a warning of a tool window goes to
//! the status line. A failure goes to a card over the lower right corner, after Zed's `MessageNotification`
//! (`crates/workspace/src/notifications.rs`) and `docs/STYLE.md` § Cards.

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::{
    Action, App, ClickEvent, ClipboardItem, Context, Div, FocusHandle, InteractiveElement as _,
    KeyBinding, ParentElement as _, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, actions, deferred,
    div, px,
};

use crate::diff_window::DIFF_CONTEXT;
use crate::elevation::{self, Elevation};
use crate::tool_window::{self, Note};
use crate::window::WINDOW_CONTEXT;
use crate::{Finish, alert, button, strings};

/// The text of the failure of a tool window.
pub const FAILURE_ID: &str = "failure";
/// The button that copies the text of the failure.
pub const COPY_ID: &str = "failure-copy";
/// The button that closes the card.
pub const CLOSE_ID: &str = "failure-close";

const CONTEXT: &str = "TriadCard";
/// Zed's width of a notification.
const WIDTH: Pixels = px(448.);
/// Zed's space between a notification and the edges.
const MARGIN: Pixels = px(12.);
/// The most height of the text, as a share of the window. A longer text scrolls.
const TEXT_SHARE: f32 = 0.6;

actions!(triad_notice, [GoToNotification, CloseNotification]);

/// Settings… failed. The window that was active shows the reason.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = triad_notice, no_json)]
pub(crate) struct SettingsFailed {
    pub reason: SharedString,
}

/// Bind F6, which goes to the next part of a window on Windows and Linux, and Escape.
pub(crate) fn init(cx: &mut App) {
    let windows = [tool_window::CONTEXT, WINDOW_CONTEXT, DIFF_CONTEXT];
    cx.bind_keys(windows.map(|context| KeyBinding::new("f6", GoToNotification, Some(context))));
    cx.bind_keys([KeyBinding::new("escape", CloseNotification, Some(CONTEXT))]);
}

/// The work of the user that a card tells about. A window has one card for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// The work of a tool window: a list, a write or an undo.
    Tool,
    /// Resolve in the diff window.
    Resolve,
    /// Save Copy As.
    Copy,
    /// The record of a save in the repository.
    Record,
    FileDialog,
    Settings,
}

/// The element IDs of the parts of a card.
#[derive(Debug, Clone, Copy)]
pub struct CardIds {
    pub text: &'static str,
    pub copy: &'static str,
    pub close: &'static str,
}

impl Work {
    #[must_use]
    pub const fn ids(self) -> CardIds {
        let (text, copy, close) = match self {
            Self::Tool => (FAILURE_ID, COPY_ID, CLOSE_ID),
            Self::Resolve => ("resolve-failed", "resolve-failed-copy", "resolve-failed-close"),
            Self::Copy => ("copy-failed", "copy-failed-copy", "copy-failed-close"),
            Self::Record => ("record-failed", "record-failed-copy", "record-failed-close"),
            Self::FileDialog => ("dialog-failed", "dialog-failed-copy", "dialog-failed-close"),
            Self::Settings => ("settings-failed", "settings-failed-copy", "settings-failed-close"),
        };
        CardIds { text, copy, close }
    }
}

struct Failure {
    work: Work,
    reason: SharedString,
}

/// The file dialog of the platform did not show.
#[derive(Debug, thiserror::Error)]
#[error("cannot show the file dialog: {0:#}")]
pub struct FileDialogError(pub anyhow::Error);

impl FileDialogError {
    /// The error in the language of the run.
    pub(crate) fn text(&self) -> SharedString {
        strings::file_dialog_failed(&merge_core::unusual::escaped_owned(format!("{:#}", self.0)))
    }
}

/// The failures that a window shows as cards, oldest first.
pub(crate) struct Cards {
    failures: Vec<Failure>,
    /// Takes each failure that the user did not close when the window goes.
    finish: Finish,
    focus: FocusHandle,
    /// Where the focus goes from the last card, if it did not come from another part.
    home: FocusHandle,
    /// The part that had the focus before the cards.
    back: Option<FocusHandle>,
}

impl Cards {
    pub(crate) fn new(finish: Finish, home: FocusHandle, cx: &mut App) -> Self {
        Self { failures: Vec::new(), finish, focus: cx.focus_handle(), home, back: None }
    }

    /// Show why `work` failed, in place of its last failure.
    pub(crate) fn fail(&mut self, work: Work, reason: impl Into<SharedString>) {
        self.clear(work);
        let reason = reason.into();
        self.finish.problem_shown(&reason);
        self.failures.push(Failure { work, reason });
    }

    /// Remove the card of `work`, which the user closed or starts again.
    pub(crate) fn clear(&mut self, work: Work) {
        for read in self.failures.extract_if(.., |failure| failure.work == work) {
            self.finish.problem_answered(&read.reason);
        }
    }

    fn reason(&self, work: Work) -> Option<&SharedString> {
        self.failures.iter().find(|failure| failure.work == work).map(|failure| &failure.reason)
    }

    fn go(&mut self, window: &mut Window, cx: &mut App) {
        if self.failures.is_empty() {
            return;
        }
        if !self.focus.contains_focused(window, cx) {
            self.back = window.focused(cx);
        }
        self.focus.focus(window, cx);
    }

    /// Close the card of `work`. The focus stays in the cards while there is one.
    fn close(&mut self, work: Work, window: &mut Window, cx: &mut App) {
        self.clear(work);
        if !self.focus.contains_focused(window, cx) {
            return;
        }
        if self.failures.is_empty() {
            self.back.take().as_ref().unwrap_or(&self.home).focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
    }
}

/// The last note of a tool window.
pub(crate) struct Notice {
    /// An outcome or a warning. A failure is in the cards.
    line: Option<Note>,
    pub(crate) cards: Cards,
}

impl Notice {
    pub(crate) fn new(finish: Finish, home: FocusHandle, cx: &mut App) -> Self {
        Self { line: None, cards: Cards::new(finish, home, cx) }
    }

    /// Show `note` in place of the last one.
    pub(crate) fn set(&mut self, note: impl Into<Option<Note>>) {
        self.cards.clear(Work::Tool);
        self.line = match note.into() {
            Some(Note::Error(reason)) => {
                self.cards.fail(Work::Tool, reason);
                None
            }
            line => line,
        };
    }

    pub(crate) fn text(&self) -> Option<&str> {
        let failure = || self.cards.reason(Work::Tool).map(AsRef::as_ref);
        self.line.as_ref().map(Note::text).or_else(failure)
    }

    /// The note of the status line: an outcome or a warning.
    pub(crate) fn line(&self) -> Option<&Note> {
        self.line.as_ref()
    }
}

/// `frame` under the cards of the view: the root of a tool window, or the part of another window
/// above its status bar.
pub(crate) fn over<V: 'static>(
    frame: Stateful<Div>,
    cards: fn(&mut V) -> &mut Cards,
    shown: &Cards,
    window: &Window,
    cx: &Context<V>,
) -> Stateful<Div> {
    let frame =
        frame.relative().on_action(cx.listener(move |this, failed: &SettingsFailed, _, cx| {
            cards(this).fail(Work::Settings, failed.reason.clone());
            cx.notify();
        }));
    let Some(newest) = shown.failures.last().map(|failure| failure.work) else { return frame };
    let close = move |work| {
        cx.listener(move |this, _: &CloseNotification, window, cx| {
            cards(this).close(work, window, cx);
            cx.notify();
        })
    };
    let stack = div()
        .absolute()
        .right(MARGIN)
        .bottom(MARGIN)
        .w(WIDTH.min(window.viewport_size().width - MARGIN * 2.))
        .flex()
        .flex_col()
        .gap_2()
        .key_context(CONTEXT)
        .track_focus(&shown.focus)
        .on_action(close(newest))
        .children(shown.failures.iter().map(|failure| {
            let work = failure.work;
            let dismiss = cx.listener(move |this, _: &ClickEvent, window, cx| {
                cards(this).close(work, window, cx);
                cx.notify();
            });
            card(failure, dismiss, window, cx).on_action(close(work))
        }));
    frame
        .on_action(cx.listener(move |this, _: &GoToNotification, window, cx| {
            cards(this).go(window, cx);
        }))
        // Over the parts that the window adds to the frame later, such as a footer.
        .child(deferred(stack))
}

fn card(
    Failure { work, reason }: &Failure,
    close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let ids = work.ids();
    let copied = reason.clone();
    let copy = tool_window::icon_button(
        ids.copy,
        IconName::Copy,
        (strings::copy_message(), strings::copy_message()),
        false,
        move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string())),
    );
    let close = tool_window::icon_button(
        ids.close,
        IconName::Close,
        (strings::close(), strings::close()),
        false,
        close,
    );
    let icon = Icon::new(IconName::CircleX).xsmall().text_color(theme.danger);
    let text = div()
        .id(ids.text)
        .test_support()
        .role(Role::Alert)
        .aria_label(reason.clone())
        .flex_1()
        .min_w_0()
        .max_h(window.viewport_size().height * TEXT_SHARE)
        .overflow_y_scroll()
        .child(reason.clone());
    let controls = div().key_context(button::CONTEXT).flex().flex_none().gap_1();
    elevation::surface(alert::style(div(), theme.foreground), Elevation::Raised, theme)
        .font_family(theme.font_family.clone())
        .occlude()
        .flex()
        .items_start()
        .gap_2()
        .p_3()
        .child(div().flex().flex_none().h(alert::LINE_HEIGHT).items_center().child(icon))
        .child(text)
        .child(controls.child(copy).child(close))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, Entity, IntoElement, Render, TestAppContext, size,
    };

    use super::*;
    use crate::ExitCode;

    const REASON: &str = "the repository changed since the listing";
    const VIEW: gpui_kit::Size<Pixels> = size(px(800.), px(500.));

    /// A tool window that holds a notice and nothing else.
    struct Tool {
        notice: Notice,
        focus: FocusHandle,
        is_covered: bool,
    }

    impl Render for Tool {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let root = div().id("root").size_full().key_context(tool_window::CONTEXT);
            let root = root.track_focus(&self.focus);
            let root = over(
                root,
                |this: &mut Self| &mut this.notice.cards,
                &self.notice.cards,
                window,
                cx,
            );
            // A window adds parts, such as a footer, after the card.
            root.children(self.is_covered.then(|| div().absolute().inset_0().occlude()))
        }
    }

    struct Opened {
        window: AnyWindowHandle,
        tool: Entity<Tool>,
        finish: Finish,
        problems: Rc<RefCell<Vec<String>>>,
    }

    fn open(cx: &mut TestAppContext, view: gpui_kit::Size<Pixels>, reason: &str) -> Opened {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init(cx);
        });
        let problems = Rc::new(RefCell::new(Vec::new()));
        let told = Rc::clone(&problems);
        let finish = Finish::new(|_, _| {})
            .with_problems(move |text| told.borrow_mut().push(text.to_owned()));
        let tool = cx.new(|cx| {
            let focus = cx.focus_handle();
            Tool {
                notice: Notice::new(finish.clone(), focus.clone(), cx),
                focus,
                is_covered: false,
            }
        });
        let root = tool.clone();
        let window = cx.open_window(view, |window, cx| {
            root.read(cx).focus.clone().focus(window, cx);
            gpui_kit::component::Root::new(root, window, cx)
        });
        let window = window.into();
        fail(cx, &tool, reason);
        Opened { window, tool, finish, problems }
    }

    fn fail(cx: &mut TestAppContext, tool: &Entity<Tool>, reason: &str) {
        tool.update(cx, |tool, cx| {
            tool.notice.set(Note::Error(reason.to_owned().into()));
            cx.notify();
        });
    }

    fn act<R>(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        act: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let result = cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            act(window, cx)
        });
        cx.run_until_parked();
        result.expect("the window is open")
    }

    fn bounds(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        id: &'static str,
    ) -> Bounds<Pixels> {
        act(cx, window, |window, _| window.find(id).bounds())
    }

    fn is_shown(cx: &mut TestAppContext, window: AnyWindowHandle) -> bool {
        act(cx, window, |window, _| window.try_find(FAILURE_ID).is_some())
    }

    /// 448 px wide, 12 px from the corner, with a padding of 12 px, a 12 px icon and 8 px after
    /// it.
    #[gpui_kit::test]
    fn a_failure_is_a_card_at_the_lower_right(cx: &mut TestAppContext) {
        let Opened { window, .. } = open(cx, VIEW, REASON);
        let text = bounds(cx, window, FAILURE_ID);
        let border = px(1.);
        let card_left = VIEW.width - px(12.) - px(448.);
        assert_eq!(text.left(), card_left + border + px(12.) + px(12.) + px(8.));
        let close = bounds(cx, window, CLOSE_ID);
        assert_eq!(close.right(), VIEW.width - px(12.) - border - px(12.));
        assert_eq!(close.bottom().max(text.bottom()), VIEW.height - px(12.) - border - px(12.));
        let copy = bounds(cx, window, COPY_ID);
        assert_eq!(copy.right() + px(4.), close.left());
        assert_eq!(copy.top(), text.top());
    }

    #[gpui_kit::test]
    fn a_long_reason_scrolls_at_60_percent_of_the_window(cx: &mut TestAppContext) {
        let Opened { window, .. } = open(cx, VIEW, &"a line\n".repeat(200));
        assert_eq!(bounds(cx, window, FAILURE_ID).size.height, px(300.));
    }

    #[gpui_kit::test]
    fn the_card_fits_a_narrow_window(cx: &mut TestAppContext) {
        let Opened { window, .. } = open(cx, size(px(300.), px(400.)), REASON);
        let left = bounds(cx, window, FAILURE_ID).left();
        assert_eq!(left, px(12. + 1. + 12. + 12. + 8.));
    }

    #[gpui_kit::test]
    fn copy_message_puts_the_reason_on_the_clipboard(cx: &mut TestAppContext) {
        let Opened { window, .. } = open(cx, VIEW, REASON);
        act(cx, window, |window, cx| window.click(COPY_ID, cx));
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some(REASON));
        assert!(is_shown(cx, window));
    }

    #[gpui_kit::test]
    fn a_failure_that_the_user_closed_does_not_go_to_the_host(cx: &mut TestAppContext) {
        let Opened { window, finish, problems, .. } = open(cx, VIEW, REASON);
        act(cx, window, |window, cx| window.click(CLOSE_ID, cx));
        assert!(!is_shown(cx, window));
        cx.update(|cx| finish.call(ExitCode::Resolved, cx));
        assert_eq!(*problems.borrow(), [""; 0]);
    }

    /// The first failure goes when the second one replaces it, so only the second one is open.
    #[gpui_kit::test]
    fn a_failure_that_is_open_at_the_end_goes_to_the_host_one_time(cx: &mut TestAppContext) {
        let Opened { tool, finish, problems, .. } = open(cx, VIEW, "an earlier failure");
        fail(cx, &tool, REASON);
        cx.update(|cx| finish.call(ExitCode::Resolved, cx));
        assert_eq!(*problems.borrow(), [REASON]);
        cx.update(|cx| finish.call(ExitCode::Resolved, cx));
        assert_eq!(*problems.borrow(), [REASON]);
    }

    #[gpui_kit::test]
    fn the_keys_go_to_the_card_and_close_it(cx: &mut TestAppContext) {
        let Opened { window, tool, .. } = open(cx, VIEW, REASON);
        let at_home = |cx: &mut TestAppContext| {
            let focus = tool.read_with(cx, |tool, _| tool.focus.clone());
            act(cx, window, |window, _| focus.is_focused(window))
        };
        act(cx, window, |window, cx| window.press("escape", cx));
        assert!(is_shown(cx, window), "Escape outside the card leaves it");
        act(cx, window, |window, cx| window.press("f6", cx));
        assert!(!at_home(cx));
        act(cx, window, |window, cx| window.press("tab", cx));
        assert_eq!(act(cx, window, |window, _| window.find(COPY_ID).focused()), Some(true));
        act(cx, window, |window, cx| window.press("escape", cx));
        assert!(!is_shown(cx, window));
        assert!(at_home(cx), "the list has the keys again");
    }

    #[gpui_kit::test]
    fn the_card_is_over_the_parts_that_the_window_adds_after_it(cx: &mut TestAppContext) {
        let Opened { window, tool, .. } = open(cx, VIEW, REASON);
        tool.update(cx, |tool, cx| {
            tool.is_covered = true;
            cx.notify();
        });
        act(cx, window, |window, cx| window.click(CLOSE_ID, cx));
        assert!(!is_shown(cx, window));
    }

    #[gpui_kit::test]
    fn enter_on_close_closes_the_card(cx: &mut TestAppContext) {
        let Opened { window, .. } = open(cx, VIEW, REASON);
        for key in ["f6", "tab", "tab", "enter"] {
            act(cx, window, |window, cx| window.press(key, cx));
        }
        assert!(!is_shown(cx, window));
    }

    #[gpui_kit::test]
    fn each_work_has_its_card_with_the_newest_at_the_bottom(cx: &mut TestAppContext) {
        let Opened { window, tool, finish, problems } = open(cx, VIEW, REASON);
        tool.update(cx, |tool, cx| {
            tool.notice.cards.fail(Work::Copy, "an earlier copy");
            tool.notice.cards.fail(Work::Copy, "the copy");
            cx.notify();
        });
        let tool_card = bounds(cx, window, FAILURE_ID);
        let copy_card = bounds(cx, window, Work::Copy.ids().text);
        // A line of 16 px in a padding of 12 px and a border of 1 px, 8 px apart. The buttons
        // are 24 px tall.
        assert_eq!(copy_card.top() - tool_card.top(), px(24. + 24. + 2. + 8.));
        // Escape closes the newest card first, and the focus stays in the cards.
        act(cx, window, |window, cx| window.press("f6", cx));
        act(cx, window, |window, cx| window.press("escape", cx));
        assert!(act(cx, window, |window, _| window.try_find(Work::Copy.ids().text).is_none()));
        assert!(is_shown(cx, window));
        act(cx, window, |window, cx| window.press("escape", cx));
        assert!(!is_shown(cx, window));
        cx.update(|cx| finish.call(ExitCode::Resolved, cx));
        assert_eq!(*problems.borrow(), [""; 0]);
    }

    #[gpui_kit::test]
    fn escape_in_a_card_closes_that_card(cx: &mut TestAppContext) {
        let Opened { window, tool, .. } = open(cx, VIEW, REASON);
        tool.update(cx, |tool, cx| {
            tool.notice.cards.fail(Work::Copy, "the copy");
            cx.notify();
        });
        for key in ["f6", "tab", "escape"] {
            act(cx, window, |window, cx| window.press(key, cx));
        }
        assert!(!is_shown(cx, window), "Tab goes to the oldest card first");
        assert!(act(cx, window, |window, _| window.try_find(Work::Copy.ids().text).is_some()));
    }

    #[gpui_kit::test]
    fn a_settings_file_that_does_not_open_gives_the_reason_in_the_window(cx: &mut TestAppContext) {
        let Opened { window, .. } = open(cx, VIEW, REASON);
        let failed = SettingsFailed { reason: "no text editor".into() };
        act(cx, window, |window, cx| window.dispatch_action(Box::new(failed), cx));
        let id = Work::Settings.ids().text;
        let label = act(cx, window, |window, _| window.find(id).label().map(str::to_owned));
        assert_eq!(label.as_deref(), Some("no text editor"));
    }
}
