//! The text of an error or a warning, alike in every window (`docs/STYLE.md` § Errors): 12 px
//! chrome text on 16 px lines that wraps, in a status colour.

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::{ActiveTheme as _, Theme, h_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, PromptButton, PromptLevel, Role, SharedString,
    StatefulInteractiveElement as _, Styled, Task, TestSupportExt as _, Window, div,
};

use crate::strings;

/// The height of a line of alert text: a tooltip's and the status bar's.
pub(crate) const LINE_HEIGHT: Rems = at_base(16.);

/// Ask what to do about a failure, with `buttons` and Copy Message. Copy Message puts `detail`
/// on the clipboard and asks again, because a prompt closes on each button. Gives the index of
/// the button in `buttons`, or none when the prompt closed with its window.
pub(crate) fn ask(
    title: &str,
    detail: &str,
    buttons: Vec<PromptButton>,
    window: &mut Window,
    cx: &mut App,
) -> Task<Option<usize>> {
    let copy = buttons.len();
    let mut buttons = buttons;
    buttons.push(PromptButton::new(strings::copy_message()));
    let (title, detail) = (title.to_owned(), detail.to_owned());
    let mut answer = window.prompt(PromptLevel::Critical, &title, Some(&detail), &buttons, cx);
    window.spawn(cx, async move |cx| {
        loop {
            let chosen = answer.await.ok()?;
            if chosen != copy {
                return Some(chosen);
            }
            answer = cx
                .update(|window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(detail.clone()));
                    window.prompt(PromptLevel::Critical, &title, Some(&detail), &buttons, cx)
                })
                .ok()?;
        }
    })
}

/// `element` styled as alert text in `colour`.
pub(crate) fn style<E: Styled>(element: E, colour: Hsla) -> E {
    element.text_xs().line_height(LINE_HEIGHT).whitespace_normal().text_color(colour)
}

/// `element` styled as a banner on `fill`, a status colour. Its text takes the theme's
/// near-black, which reads on every status fill; the theme's `warning_foreground` and
/// `danger_foreground` do not.
pub(crate) fn banner_style<E: Styled>(element: E, fill: Hsla, theme: &Theme) -> E {
    let text = if theme.is_dark() { theme.background } else { theme.foreground };
    style(element, text).bg(fill)
}

/// A warning across the window above its panes, with element id `id`.
pub(crate) fn warning_banner(
    id: &'static str,
    text: SharedString,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    banner_style(div(), theme.warning, theme)
        .id(id)
        .test_support()
        .role(Role::Alert)
        .aria_label(text.clone())
        .px_2()
        .child(text)
}

/// A warning across the window above its panes, with element id `id`, saying `text`, and
/// the button `(button_id, label)` that runs `on_click`.
pub(crate) fn warning_banner_with_button(
    id: &'static str,
    text: SharedString,
    (button_id, label): (&'static str, SharedString),
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (fill, foreground) = (theme.background, theme.foreground);
    banner_style(h_flex(), theme.warning, theme)
        .id(id)
        .test_support()
        .role(Role::Alert)
        .aria_label(text.clone())
        .w_full()
        .px_2()
        .py_1()
        .gap_2()
        .child(div().min_w_0().child(text))
        .child(
            crate::button::outlined(button_id, label, cx)
                .bg(fill)
                .text_color(foreground)
                .on_click(on_click),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::ThemeMode;
    use gpui_kit::{Fill, TestAppContext};

    use super::*;
    use crate::contrast::contrast;

    /// WCAG's least contrast for text.
    const READABLE: f32 = 4.5;

    #[gpui_kit::test]
    fn a_banners_text_reads_on_its_fill_in_both_themes(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                for (name, fill) in [("warning", theme.warning), ("danger", theme.danger)] {
                    let mut banner = banner_style(div(), fill, theme);
                    let style = banner.style();
                    assert_eq!(style.background, Some(Fill::from(fill)), "{name}, {mode:?}");
                    let text = style.text.color.expect("the banner sets its text colour");
                    let ratio = contrast(text.into(), fill.into());
                    assert!(ratio >= READABLE, "{name}, {mode:?}: {ratio:.2}");
                }
            });
        }
    }
}
