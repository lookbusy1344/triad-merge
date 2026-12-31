//! What a tool window tells the user about its work. An outcome or a warning goes to the status
//! line. A failure goes to a card over the lower right corner, after Zed's `MessageNotification`
//! (`crates/workspace/src/notifications.rs`) and `docs/STYLE.md` § Cards.

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::{
    App, ClickEvent, ClipboardItem, Context, Div, FocusHandle, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, actions, deferred,
    div, px,
};

use crate::elevation::{self, Elevation};
use crate::tool_window::{self, Note};
use crate::{Finish, alert, button, strings};

/// The text of the failure.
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

/// Bind F6, which goes to the next part of a window on Windows and Linux, and Escape.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("f6", GoToNotification, Some(tool_window::CONTEXT)),
        KeyBinding::new("escape", CloseNotification, Some(CONTEXT)),
    ]);
}

/// The last note of a tool window.
pub(crate) struct Notice {
    note: Option<Note>,
    /// Takes a failure that the user did not close when the window goes.
    finish: Finish,
    focus: FocusHandle,
    /// Where the focus goes from a card that closes.
    home: FocusHandle,
}

impl Notice {
    pub(crate) fn new(finish: Finish, home: FocusHandle, cx: &mut App) -> Self {
        Self { note: None, finish, focus: cx.focus_handle(), home }
    }

    /// Show `note` in place of the last one.
    pub(crate) fn set(&mut self, note: impl Into<Option<Note>>) {
        if let Some(Note::Error(read)) = &self.note {
            self.finish.problem_answered(read);
        }
        self.note = note.into();
        if let Some(Note::Error(unread)) = &self.note {
            self.finish.problem_shown(unread);
        }
    }

    pub(crate) fn text(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// The note of the status line: an outcome or a warning.
    pub(crate) fn line(&self) -> Option<&Note> {
        self.note.as_ref().filter(|note| !matches!(note, Note::Error(_)))
    }

    /// The reason that the card shows.
    fn failure(&self) -> Option<&SharedString> {
        match &self.note {
            Some(Note::Error(reason)) => Some(reason),
            _ => None,
        }
    }
}

/// `frame`, the root of a tool window, under the card of the failure of the `notice` of a view.
pub(crate) fn over<V: 'static>(
    frame: Stateful<Div>,
    notice: fn(&mut V) -> &mut Notice,
    shown: &Notice,
    window: &Window,
    cx: &Context<V>,
) -> Stateful<Div> {
    let Some(reason) = shown.failure() else { return frame };
    let close = move |this: &mut V, window: &mut Window, cx: &mut Context<V>| {
        let notice = notice(this);
        notice.set(None);
        if notice.focus.contains_focused(window, cx) {
            notice.home.focus(window, cx);
        }
        cx.notify();
    };
    let copied = reason.clone();
    let copy = tool_window::icon_button(
        COPY_ID,
        IconName::Copy,
        (strings::copy_message(), strings::copy_message()),
        false,
        move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string())),
    );
    let dismiss = tool_window::icon_button(
        CLOSE_ID,
        IconName::Close,
        (strings::close(), strings::close()),
        false,
        cx.listener(move |this, _: &ClickEvent, window, cx| close(this, window, cx)),
    );
    let card = card(reason, [copy, dismiss], window, cx)
        .key_context(CONTEXT)
        .track_focus(&shown.focus)
        .on_action(cx.listener(move |this, _: &CloseNotification, window, cx| {
            close(this, window, cx);
        }));
    frame
        .relative()
        .on_action(cx.listener(move |this, _: &GoToNotification, window, cx| {
            notice(this).focus.focus(window, cx);
        }))
        // Over the parts that the window adds to the frame later, such as a footer.
        .child(deferred(card))
}

fn card(
    reason: &SharedString,
    controls: impl IntoIterator<Item = impl IntoElement>,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let viewport = window.viewport_size();
    let icon = Icon::new(IconName::CircleX).xsmall().text_color(theme.danger);
    let text = div()
        .id(FAILURE_ID)
        .test_support()
        .role(Role::Alert)
        .aria_label(reason.clone())
        .flex_1()
        .min_w_0()
        .max_h(viewport.height * TEXT_SHARE)
        .overflow_y_scroll()
        .child(reason.clone());
    elevation::surface(alert::style(div(), theme.foreground), Elevation::Raised, theme)
        .absolute()
        .right(MARGIN)
        .bottom(MARGIN)
        .w(WIDTH.min(viewport.width - MARGIN * 2.))
        .occlude()
        .flex()
        .items_start()
        .gap_2()
        .p_3()
        .child(div().flex().flex_none().h(alert::LINE_HEIGHT).items_center().child(icon))
        .child(text)
        .child(div().key_context(button::CONTEXT).flex().flex_none().gap_1().children(controls))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, Entity, Render, TestAppContext, size,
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
            let root = over(root, |this: &mut Self| &mut this.notice, &self.notice, window, cx);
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
}
