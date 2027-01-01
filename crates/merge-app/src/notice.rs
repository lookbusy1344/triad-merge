//! What a window tells the user about its work. An outcome or a warning of a tool window goes to
//! the status line. A failure goes to a card over the lower right corner, after Zed's `MessageNotification`
//! (`crates/workspace/src/notifications.rs`) and `docs/STYLE.md` § Cards.

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, ClickEvent, ClipboardItem, Context, Div, FocusHandle,
    InteractiveElement as _, IntoElement as _, KeyBinding, MouseButton, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window, actions, deferred, div,
};

use crate::diff_window::DIFF_CONTEXT;
use crate::elevation::{self, Elevation};
use crate::tool_window::{self, Note};
use crate::window::WINDOW_CONTEXT;
use crate::{Finish, alert, button, strings, tooltip};
use merge_core::diff2::Side;

/// The text of the failure of a tool window.
pub const FAILURE_ID: &str = "failure";
/// The button that copies the text of the failure.
pub const COPY_ID: &str = "failure-copy";
/// The button that closes the card.
pub const CLOSE_ID: &str = "failure-close";

const CONTEXT: &str = "TriadCard";
/// Zed's width of a notification.
const WIDTH: Rems = at_base(448.);
/// Zed's space between a notification and the edges.
const MARGIN: Rems = at_base(12.);
/// The most height of the text, as a share of the window. A longer text scrolls.
const TEXT_SHARE: f32 = 0.6;
/// The most width of a problem in the status bar, so that the other items keep their space.
const ITEM_WIDTH: Rems = at_base(320.);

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
    /// A problem of the status bar, which the user opened to read all of it.
    Lasting(Lasting),
}

/// A problem that stays until its cause goes away. The status bar shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lasting {
    /// The window does not see all changes on disk.
    Watch,
    /// OUTPUT cannot be read, so changes to it go unseen.
    Output,
    /// Lines or headings do not show their commits.
    Origins,
    /// jj did not record the last save.
    Snapshot,
    /// The changed file of a side of a diff cannot be read.
    Read(Side),
}

impl Lasting {
    /// The element ID of the item in the status bar.
    #[must_use]
    pub const fn item_id(self) -> &'static str {
        match self {
            Self::Watch => "watch-problem",
            Self::Output => "output-problem",
            Self::Origins => "origins-problem",
            Self::Snapshot => "snapshot-problem",
            Self::Read(Side::Left) => "read-problem-left",
            Self::Read(Side::Right) => "read-problem-right",
        }
    }

    const fn card_ids(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Output => ("output-card", "output-card-copy", "output-card-close"),
            Self::Watch => ("watch-card", "watch-card-copy", "watch-card-close"),
            Self::Origins => ("origins-card", "origins-card-copy", "origins-card-close"),
            Self::Snapshot => ("snapshot-card", "snapshot-card-copy", "snapshot-card-close"),
            Self::Read(Side::Left) => ("left-card", "left-card-copy", "left-card-close"),
            Self::Read(Side::Right) => ("right-card", "right-card-copy", "right-card-close"),
        }
    }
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
            Self::Lasting(problem) => problem.card_ids(),
            Self::Settings => ("settings-failed", "settings-failed-copy", "settings-failed-close"),
        };
        CardIds { text, copy, close }
    }
}

#[derive(Clone)]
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
    /// The problems of the status bar. The opener does not get them.
    lasting: Vec<(Lasting, SharedString)>,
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
        Self {
            failures: Vec::new(),
            lasting: Vec::new(),
            finish,
            focus: cx.focus_handle(),
            home,
            back: None,
        }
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
            if !matches!(work, Work::Lasting(_)) {
                self.finish.problem_answered(&read.reason);
            }
        }
    }

    fn reason(&self, work: Work) -> Option<&SharedString> {
        self.failures.iter().find(|failure| failure.work == work).map(|failure| &failure.reason)
    }

    /// Show `reason` in the status bar until [`Self::end`].
    pub(crate) fn stay(&mut self, problem: Lasting, reason: impl Into<SharedString>) {
        self.end(problem);
        self.lasting.push((problem, reason.into()));
    }

    /// Show `reason` in the status bar, or end `problem` without one.
    pub(crate) fn set(&mut self, problem: Lasting, reason: Option<SharedString>) {
        match reason {
            Some(reason) => self.stay(problem, reason),
            None => self.end(problem),
        }
    }

    /// Show `problems` in the status bar, each different one on its own line, or end `problem`
    /// without one.
    pub(crate) fn stay_if_any(
        &mut self,
        problem: Lasting,
        problems: &[String],
        say: fn(&str) -> SharedString,
    ) {
        let mut each: Vec<&str> = Vec::with_capacity(problems.len());
        for text in problems {
            if !each.contains(&text.as_str()) {
                each.push(text);
            }
        }
        self.set(problem, (!each.is_empty()).then(|| say(&each.join("\n"))));
    }

    /// The cause of `problem` went away.
    pub(crate) fn end(&mut self, problem: Lasting) {
        self.clear(Work::Lasting(problem));
        self.lasting.retain(|(held, _)| *held != problem);
    }

    /// Why `problem` shows in the status bar, if it does.
    pub(crate) fn lasting(&self, problem: Lasting) -> Option<&SharedString> {
        self.lasting.iter().find(|(held, _)| *held == problem).map(|(_, reason)| reason)
    }

    /// Show the full text of `problem` on a card.
    fn open(&mut self, problem: Lasting) {
        let work = Work::Lasting(problem);
        if self.reason(work).is_none()
            && let Some(reason) = self.lasting(problem).cloned()
        {
            self.failures.push(Failure { work, reason });
        }
    }

    /// Give the focus to the cards. Without a failure, the problems of the status bar open.
    fn go(&mut self, window: &mut Window, cx: &mut App) {
        if self.failures.is_empty() {
            let problems: Vec<_> = self.lasting.iter().map(|(problem, _)| *problem).collect();
            for problem in problems {
                self.open(problem);
            }
        }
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
    let frame = frame.on_action(cx.listener(move |this, _: &GoToNotification, window, cx| {
        cards(this).go(window, cx);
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
        .w({
            let rem = window.rem_size();
            WIDTH.to_pixels(rem).min(window.viewport_size().width - MARGIN.to_pixels(rem) * 2.)
        })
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
        // Over the parts that the window adds to the frame later, such as a footer.
        .child(deferred(stack))
}

/// The problems of `shown` as items of a status bar: a warning icon and as much of the text as
/// fits. The tooltip has all of it, and a click opens it on a card.
pub(crate) fn status_items<V: 'static>(
    cards: fn(&mut V) -> &mut Cards,
    shown: &Cards,
    cx: &Context<V>,
) -> Vec<AnyElement> {
    let theme = cx.theme();
    let item = |(problem, reason): &(Lasting, SharedString)| {
        let problem = *problem;
        let item = div()
            .id(problem.item_id())
            .test_support()
            .role(Role::Button)
            .aria_label(reason.clone())
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .max_w(ITEM_WIDTH)
            .px_1()
            .rounded(theme.radius)
            .hover(|item| item.bg(theme.accent))
            // The editor keeps the focus.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cards(this).open(problem);
                cx.notify();
            }))
            .child(Icon::new(IconName::TriangleAlert).xsmall().text_color(theme.warning))
            .child(div().min_w_0().truncate().child(first_line(reason)));
        // The tooltip has the text of the card and would cover it.
        let is_open = shown.reason(Work::Lasting(problem)).is_some();
        item.when(!is_open, |item| item.tooltip(tooltip::build(reason.clone()))).into_any_element()
    };
    shown.lasting.iter().map(item).collect()
}

/// The status bar is one line tall.
fn first_line(text: &SharedString) -> SharedString {
    text.lines().next().unwrap_or_default().to_owned().into()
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

    use gpui_kit::{Pixels, px};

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
            let items =
                status_items(|this: &mut Self| &mut this.notice.cards, &self.notice.cards, cx);
            // A window adds parts, such as a footer, after the card.
            root.children(items)
                .children(self.is_covered.then(|| div().absolute().inset_0().occlude()))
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

    /// A long problem of two lines, which the status bar cuts.
    fn stay(cx: &mut TestAppContext, tool: &Entity<Tool>, reason: &str) {
        tool.update(cx, |tool, cx| {
            tool.notice.set(None);
            tool.notice.cards.stay(Lasting::Watch, reason.to_owned());
            cx.notify();
        });
    }

    #[gpui_kit::test]
    fn a_lasting_problem_opens_on_a_card_and_ends_with_its_cause(cx: &mut TestAppContext) {
        let Opened { window, tool, finish, problems } = open(cx, VIEW, REASON);
        let long = format!("{}\nthe second line", "a long reason ".repeat(40));
        stay(cx, &tool, &long);
        let item = Lasting::Watch.item_id();
        assert!(bounds(cx, window, item).size.width <= px(320.));
        let card = Work::Lasting(Lasting::Watch).ids();
        for key in ["escape", "f6", "escape"] {
            act(cx, window, |window, cx| window.click(item, cx));
            let label =
                act(cx, window, |window, _| window.find(card.text).label().map(str::to_owned));
            assert_eq!(label.as_deref(), Some(&*long));
            act(cx, window, |window, cx| window.press(key, cx));
        }
        assert!(act(cx, window, |window, _| window.try_find(card.text).is_none()));
        assert!(act(cx, window, |window, _| window.try_find(item).is_some()), "the cause stays");
        // F6 opens it too, and the end of the cause takes both away.
        act(cx, window, |window, cx| window.press("f6", cx));
        assert!(act(cx, window, |window, _| window.try_find(card.text).is_some()));
        tool.update(cx, |tool, cx| {
            tool.notice.cards.end(Lasting::Watch);
            cx.notify();
        });
        assert!(act(cx, window, |window, _| window.try_find(card.text).is_none()));
        assert!(act(cx, window, |window, _| window.try_find(item).is_none()));
        cx.update(|cx| finish.call(ExitCode::Resolved, cx));
        assert_eq!(*problems.borrow(), [""; 0]);
    }

    #[gpui_kit::test]
    fn problems_of_one_cause_show_each_text_one_time(cx: &mut TestAppContext) {
        let Opened { tool, .. } = open(cx, VIEW, REASON);
        let say = |text: &str| SharedString::from(format!("why: {text}"));
        let problems = ["a", "b", "a"].map(str::to_owned);
        tool.update(cx, |tool, _| {
            let cards = &mut tool.notice.cards;
            cards.stay_if_any(Lasting::Origins, &problems, say);
            assert_eq!(cards.lasting(Lasting::Origins).map(AsRef::as_ref), Some("why: a\nb"));
            cards.stay_if_any(Lasting::Origins, &[], say);
            assert_eq!(cards.lasting(Lasting::Origins), None);
        });
    }
}
