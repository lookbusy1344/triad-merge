//! The prompts of Linux, which has no platform dialog. GPUI's fallback cuts off long details
//! and ignores the theme and the keyboard. Enter takes the button with the focus, or else the
//! first one, as a native alert does. Escape takes the button that keeps the user's work, and no other: `Start Over` throws
//! a recovery journal away.

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::{ActiveTheme as _, Theme, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Div, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, PromptButton,
    PromptHandle, PromptLevel, PromptResponse, Render, RenderablePromptHandle, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, black, div,
};

use crate::elevation::{self, Elevation};
use crate::strings;

const ENTER: &str = "enter";
const ESCAPE: &str = "escape";
const ID: &str = "prompt";
const WIDTH: Rems = at_base(380.);
/// A dialog's edge and its content (`docs/STYLE.md` § Spacing).
const PADDING: Rems = at_base(12.);
/// Rows of a dialog (`docs/STYLE.md` § Spacing).
const GAP: Rems = at_base(8.);
/// Dialog text (`docs/STYLE.md` § Type) on Zed's 16 px lines.
const TEXT_SIZE: Rems = at_base(12.);
const LINE_HEIGHT: Rems = at_base(16.);
/// Zed's scrim under a prompt: black at 20 %.
const SCRIM_ALPHA: f32 = 0.2;

/// Use these prompts in place of GPUI's fallback, on the platform that needs them. Headless
/// tests answer the test platform's prompts, so `run` calls this and `init` does not. A host of
/// the windows calls it in the same place.
pub fn install(cx: &mut App) {
    if cfg!(target_os = "linux") {
        cx.set_prompt_builder(build);
    }
}

fn build(
    _level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    buttons: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| PromptView {
        message: SharedString::from(message.to_owned()),
        detail: detail.map(|detail| SharedString::from(detail.to_owned())),
        buttons: buttons.to_vec(),
        focus: cx.focus_handle(),
    });
    handle.with_view(view, window, cx)
}

/// The index of the button `key` takes.
fn answer(key: &str, buttons: &[PromptButton]) -> Option<usize> {
    match key {
        ENTER => (!buttons.is_empty()).then_some(0),
        ESCAPE => {
            let copy = strings::copy_message();
            let mut answers = (0..buttons.len()).filter(|&at| *buttons[at].label() != copy);
            let only = answers.next().filter(|_| answers.next().is_none());
            buttons.iter().position(PromptButton::is_cancel).or(only)
        }
        _ => None,
    }
}

struct PromptView {
    message: SharedString,
    detail: Option<SharedString>,
    buttons: Vec<PromptButton>,
    focus: FocusHandle,
}

impl PromptView {
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A button with the focus claims Enter, and takes its click when the key goes up.
        if window.default_prevented() {
            return;
        }
        if let Some(index) = answer(&event.keystroke.key, &self.buttons) {
            cx.emit(PromptResponse(index));
            cx.stop_propagation();
        }
    }
}

impl EventEmitter<PromptResponse> for PromptView {}

impl Focusable for PromptView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PromptView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let buttons = self.buttons.iter().enumerate().map(|(index, button)| {
            let label = button.label().clone();
            let button = if index == 0 {
                crate::button::default_action(index, label, cx)
            } else {
                crate::button::outlined(index, label, cx)
            };
            button.on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(PromptResponse(index));
                cx.stop_propagation();
            }))
        });
        let card = card(theme)
            .id(ID)
            .test_support()
            .role(Role::AlertDialog)
            .aria_label(self.message.clone())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(self.message.clone()))
            .children(self.detail.clone().map(|detail| div().text_color(muted).child(detail)))
            .child(h_flex().pt_2().gap_2().justify_end().flex_wrap().children(buttons));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(SCRIM_ALPHA))
            .child(card)
    }
}

/// The dialog's card: dialog text in the UI font, on a modal surface.
fn card(theme: &Theme) -> Div {
    let card = v_flex()
        .w(WIDTH)
        .p(PADDING)
        .gap(GAP)
        .font_family(theme.font_family.clone())
        .text_size(TEXT_SIZE)
        .line_height(LINE_HEIGHT);
    elevation::surface(card, Elevation::Modal, theme)
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AbsoluteLength, DefiniteLength, TestAppContext, rems};

    use crate::strings::prompt;

    use super::*;

    #[test]
    fn the_card_takes_dialog_spacing_and_text_on_a_modal_surface() {
        let mut theme = Theme::default();
        theme.font_family = "UI".into();
        let mut card = card(&theme);
        let style = card.style();
        let twelve = Some(DefiniteLength::Absolute(AbsoluteLength::Rems(rems(0.75))));
        assert_eq!((style.padding.top, style.padding.left), (twelve, twelve));
        assert_eq!(
            style.gap.height,
            Some(DefiniteLength::Absolute(AbsoluteLength::Rems(rems(0.5))))
        );
        assert_eq!(style.text.font_size, Some(AbsoluteLength::Rems(rems(0.75))));
        assert_eq!(style.text.font_family, Some("UI".into()));
        assert_eq!(style.box_shadow, Some(Elevation::Modal.shadow(false)));
    }

    fn buttons(labels: &[SharedString]) -> Vec<PromptButton> {
        labels.iter().cloned().map(prompt::button).collect()
    }

    #[test]
    fn enter_takes_the_first_button() {
        let save = buttons(&[prompt::save(), prompt::discard(), prompt::keep_editing()]);
        assert_eq!(answer(ENTER, &save), Some(0));
    }

    #[test]
    fn enter_without_buttons_takes_none() {
        assert_eq!(answer(ENTER, &[]), None);
    }

    #[test]
    fn escape_keeps_editing_wherever_that_button_sits() {
        let last = buttons(&[prompt::save(), prompt::discard(), prompt::keep_editing()]);
        assert_eq!(answer(ESCAPE, &last), Some(2));
        let first = buttons(&[prompt::keep_editing(), prompt::discard()]);
        assert_eq!(answer(ESCAPE, &first), Some(0));
    }

    #[test]
    fn escape_keeps_mine_on_a_change_on_disk() {
        let changed = buttons(&[prompt::keep_mine(), prompt::reload()]);
        assert_eq!(answer(ESCAPE, &changed), Some(0));
        let reversed = buttons(&[prompt::reload(), prompt::keep_mine()]);
        assert_eq!(answer(ESCAPE, &reversed), Some(1));
    }

    #[test]
    fn escape_takes_a_cancel_button() {
        let cancel = buttons(&[prompt::save(), crate::strings::menu::cancel()]);
        assert_eq!(answer(ESCAPE, &cancel), Some(1));
    }

    #[test]
    fn escape_closes_an_alert_with_one_button() {
        assert_eq!(answer(ESCAPE, &buttons(&[prompt::quit()])), Some(0));
        let copy = buttons(&[prompt::quit(), strings::copy_message()]);
        assert_eq!(answer(ESCAPE, &copy), Some(0), "Copy Message is no answer");
    }

    #[test]
    fn escape_does_not_choose_between_a_restore_and_starting_over() {
        let restore = buttons(&[prompt::restore(), prompt::start_over()]);
        assert_eq!(answer(ESCAPE, &restore), None);
    }

    #[test]
    fn escape_without_buttons_takes_none() {
        assert_eq!(answer(ESCAPE, &[]), None);
    }

    #[test]
    fn another_key_takes_none() {
        assert_eq!(answer("a", &buttons(&[prompt::quit()])), None);
    }

    /// Focus the button at `focused` of the question before a close, press Enter, and give the
    /// answer.
    fn enter_with_focus_on(focused: Option<usize>, cx: &mut TestAppContext) -> Option<usize> {
        struct Blank;
        impl Render for Blank {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
            }
        }
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_prompt_builder(build);
        });
        let window = cx.add_window(|window, cx| {
            let view = cx.new(|_| Blank);
            gpui_kit::component::Root::new(view, window, cx)
        });
        let mut answer = cx
            .update_window(window.into(), |_, window, cx| {
                let buttons = buttons(&[prompt::save(), prompt::discard(), prompt::keep_editing()]);
                let answer = window.prompt(PromptLevel::Warning, "Save?", None, &buttons, cx);
                window.render_frame(cx);
                if let Some(focused) = focused {
                    (0..=focused).for_each(|_| window.focus_next(cx));
                    window.render_frame(cx);
                    assert_eq!(window.find(focused).focused(), Some(true));
                }
                window.press(ENTER, cx);
                answer
            })
            .expect("the window is open");
        cx.run_until_parked();
        answer.try_recv().expect("the prompt lives")
    }

    #[gpui_kit::test]
    fn enter_presses_the_button_with_the_focus(cx: &mut TestAppContext) {
        assert_eq!(enter_with_focus_on(Some(2), cx), Some(2));
    }

    #[gpui_kit::test]
    fn enter_takes_the_first_button_while_no_button_has_the_focus(cx: &mut TestAppContext) {
        assert_eq!(enter_with_focus_on(None, cx), Some(0));
    }
}
