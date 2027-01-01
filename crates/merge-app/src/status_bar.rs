//! The status bar at the foot of the merge and diff windows, after Zed's `StatusBar`
//! (`crates/workspace/src/status_bar.rs`) and `docs/STYLE.md` § Status bar: one line of
//! muted chrome text in the UI font, 24 px tall under a 1 px border outside its height.

use crate::pick_list;
use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::{Theme, h_flex};
use gpui_kit::{
    InteractiveElement as _, IntoElement, ParentElement, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, div, px,
};

/// The bar's height, its border included: a list row's and one pixel.
const HEIGHT: Rems = at_base(25.);
/// The border above the bar.
const BORDER: Pixels = px(1.);
/// Chrome text (`docs/STYLE.md` § Type).
const TEXT_SIZE: Rems = at_base(12.);
/// Chrome text's line, as Zed's 12 px labels and triad's tooltips take.
const LINE_HEIGHT: Rems = at_base(16.);
/// The space between the bar's text and the window's sides, a toolbar's ends'.
const SIDE: Rems = at_base(8.);

/// The bar `id`, named `label` for assistive technology. Its items sit 8 px apart.
pub(crate) fn bar(
    id: &'static str,
    label: SharedString,
    theme: &Theme,
) -> impl IntoElement + ParentElement + Styled + use<> {
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(label)
        .flex_none()
        .w_full()
        .h(HEIGHT)
        .gap_2()
        .px(SIDE)
        .border_t(BORDER)
        .border_color(theme.border)
        .bg(pick_list::shade(theme))
        .font_family(theme.font_family.clone())
        .text_size(TEXT_SIZE)
        .line_height(LINE_HEIGHT)
        .text_color(pick_list::shaded_muted(theme))
}

/// An item of the bar: `text` as element `id`.
pub(crate) fn item(id: &'static str, text: SharedString) -> impl IntoElement {
    div().id(id).test_support().whitespace_nowrap().child(text)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AbsoluteLength, DefiniteLength, Length, rems};

    use super::*;

    #[test]
    fn the_bar_takes_chrome_text_in_the_ui_font_over_a_border() {
        let mut theme = Theme::default();
        theme.font_family = "UI".into();
        theme.mono_font_family = "Mono".into();
        let mut bar = bar("status", "a status".into(), &theme);
        let style = bar.style();
        assert_eq!(style.text.font_family, Some("UI".into()));
        assert_eq!(style.text.font_size, Some(AbsoluteLength::Rems(rems(0.75))));
        assert_eq!(
            style.text.line_height,
            Some(DefiniteLength::Absolute(AbsoluteLength::Rems(rems(1.))))
        );
        assert_eq!(
            style.size.height,
            Some(Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Rems(rems(1.5625)))))
        );
        let side = Some(DefiniteLength::Absolute(AbsoluteLength::Rems(rems(0.5))));
        assert_eq!((style.padding.left, style.padding.right), (side, side));
        assert_eq!(style.border_widths.top, Some(AbsoluteLength::Pixels(px(1.))));
    }
}
