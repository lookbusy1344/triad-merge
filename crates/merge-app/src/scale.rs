//! The one base size of the windows, the `font-size` setting (`docs/STYLE.md` § Scale). Each
//! other size is a part of it. The theme holds the base as its text size, which
//! `gpui-component` gives each window as the rem.

use std::rc::Rc;

use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Theme, ThemeConfig};
use gpui_kit::{App, Pixels, Rems, Size, Styled as _, Window, px, rems};
use merge_config::settings::DEFAULT_FONT_SIZE;

/// The rem at the default base size, as in Zed.
const REM: f32 = 16.;
/// The text of `gpui-component`'s code blocks at the default base size.
const MONO_TEXT: f32 = 13.;
/// Zed's `rounded_lg`: 8 px at the default base size.
const LARGE_RADIUS: f32 = 8.;

/// A length that is `pixels` at the default base size.
#[must_use]
pub const fn at_base(pixels: f32) -> Rems {
    rems(pixels / REM)
}

/// How many times larger than at the default base size the windows are.
#[must_use]
pub fn factor(cx: &App) -> f32 {
    f32::from(cx.theme().font_size) / REM
}

/// How many times larger than at the default base size `window` is.
#[must_use]
pub fn factor_in(window: &Window) -> f32 {
    window.rem_size() / px(REM)
}

/// A length in the windows of `cx`.
#[must_use]
pub fn pixels(length: Rems, cx: &App) -> Pixels {
    length.to_pixels(cx.theme().font_size)
}

/// The size of a window whose content is `width` by `height` at the default base size.
#[must_use]
pub fn window_size(width: Rems, height: Rems, cx: &App) -> Size<Pixels> {
    gpui_kit::size(pixels(width, cx), pixels(height, cx))
}

/// A small field of one line, with the padding that `gpui-component` gives it at the default
/// base size: 8 px at the sides, and 2 px above and below.
#[must_use]
pub fn small_field(input: Input) -> Input {
    input.small().px(at_base(8.)).py(at_base(2.))
}

/// Make `text`, the size of the text of the panes, the base of each window. Both themes get it, so it
/// stays through changes of mode.
pub fn install(text: Pixels, cx: &mut App) {
    let factor = f32::from(text) / DEFAULT_FONT_SIZE;
    let rem = REM * factor;
    if cx.theme().font_size == px(rem) {
        return;
    }
    let scaled = |config: &ThemeConfig| {
        let mut config = config.clone();
        config.font_size = Some(rem);
        config.mono_font_size = Some(MONO_TEXT * factor);
        config.radius = Some(whole(crate::corners::RADIUS * factor));
        config.radius_lg = Some(whole(LARGE_RADIUS * factor));
        Rc::new(config)
    };
    let theme = Theme::global_mut(cx);
    theme.light_theme = scaled(&theme.light_theme);
    theme.dark_theme = scaled(&theme.dark_theme);
    let mode = cx.theme().mode;
    Theme::change(mode, None, cx);
}

/// A radius as `ThemeConfig` takes it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a radius is a few pixels, and never negative"
)]
fn whole(radius: f32) -> usize {
    radius.round() as usize
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::ThemeMode;

    use super::*;

    /// 16, 4 and 8 px are the sizes of Zed at the default text size.
    #[gpui_kit::test]
    fn the_base_size_stays_through_a_change_of_mode(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init(cx);
            let sizes = |cx: &App| (cx.theme().font_size, cx.theme().radius, cx.theme().radius_lg);
            assert_eq!(sizes(cx), (px(16.), px(4.), px(8.)));
            install(px(15.), cx);
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                Theme::change(mode, None, cx);
                assert_eq!(sizes(cx), (px(24.), px(6.), px(12.)), "{mode:?}");
                assert_eq!(cx.theme().mono_font_size, px(19.5));
            }
            assert_eq!(pixels(at_base(10.), cx), px(15.));
            install(px(10.), cx);
            assert_eq!(sizes(cx), (px(16.), px(4.), px(8.)));
        });
    }
}
