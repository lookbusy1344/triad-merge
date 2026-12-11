//! The chip every window shows a revision's ID on: a change ID on one background, a commit or
//! operation ID on another, from the `color-change-id` and `color-commit-id` settings
//! (`docs/STYLE.md` § Controls).

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Div, FontWeight, Global, Hsla, ParentElement as _, Pixels, SharedString, Styled as _, div,
    px, rgb,
};
use merge_config::settings::{Colour, Colours, DEFAULT_COLOURS, Themed};
use vcs::IdKind;

/// The ID's text size in a list: a px under the chrome's 12 px, as a monospace font looks larger
/// than the UI font beside it. A pane heading sets its own.
const TEXT_SIZE: Pixels = px(11.);
/// The space either side of the ID.
const PADDING: Pixels = px(4.);
/// A background at least this light takes dark text, a darker one light text.
const LIGHT_FILL: f32 = 0.5;
/// The lightness of the text, in the background's hue, on a light and on a dark background.
const DARK_TEXT: f32 = 0.25;
const LIGHT_TEXT: f32 = 0.85;

/// The chips' backgrounds in each theme, held for the app as the theme is.
#[derive(Debug, Clone, Copy)]
struct Fills {
    change: Themed<Colour>,
    commit: Themed<Colour>,
}

impl Global for Fills {}

impl Fills {
    const fn new(colours: &Colours) -> Self {
        Self { change: colours.change_id, commit: colours.commit_id }
    }

    fn of(cx: &App) -> Self {
        cx.try_global().copied().unwrap_or(Self::new(&DEFAULT_COLOURS))
    }
}

/// Give every window's chips the backgrounds `colours` sets.
pub(crate) fn install(colours: &Colours, cx: &mut App) {
    cx.set_global(Fills::new(colours));
}

/// The text colour on `fill`: its hue, dark or light enough to read.
fn text_on(fill: Hsla) -> Hsla {
    Hsla { l: if fill.l >= LIGHT_FILL { DARK_TEXT } else { LIGHT_TEXT }, ..fill }
}

/// `id`, an ID of `kind`, on its chip. An operation's ID is drawn as a commit's, as jj does.
pub(crate) fn id_chip(id: SharedString, kind: IdKind, cx: &App) -> Div {
    let theme = cx.theme();
    let fills = Fills::of(cx);
    let fill = match kind {
        IdKind::Change => fills.change,
        IdKind::Commit => fills.commit,
    };
    let fill = Hsla::from(rgb(fill.get(theme.is_dark()).hex()));
    div()
        .flex_none()
        .px(PADDING)
        .rounded(theme.radius)
        .bg(fill)
        .text_color(text_on(fill))
        .font_family(theme.mono_font_family.clone())
        .font_weight(FontWeight::NORMAL)
        .text_size(TEXT_SIZE)
        .child(id)
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{Theme, ThemeMode};

    use super::*;
    use crate::contrast::contrast;

    /// WCAG's least contrast for text.
    const READABLE: f32 = 4.5;

    fn fill_of(hex: u32) -> Hsla {
        rgb(hex).into()
    }

    #[test]
    fn an_id_reads_on_every_default_background_and_on_pale_or_dark_ones_a_user_sets() {
        let Colours { change_id, commit_id, .. } = DEFAULT_COLOURS;
        let defaults =
            [change_id.light, change_id.dark, commit_id.light, commit_id.dark].map(Colour::hex);
        // Pale yellow, pale green, grey, white, dark green and black.
        let set = [0xff_f3_b0, 0xc8_f0_d0, 0xdd_dd_dd, 0xff_ff_ff, 0x14_3d_1f, 0x00_00_00];
        for hex in defaults.into_iter().chain(set) {
            let fill = fill_of(hex);
            let ratio = contrast(text_on(fill).into(), fill.into());
            assert!(ratio >= READABLE, "#{hex:06x}: {ratio:.2}");
        }
    }

    #[gpui_kit::test]
    fn each_kind_takes_its_setting_for_the_theme(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let pair = |light, dark| Themed { light: Colour::rgb(light), dark: Colour::rgb(dark) };
        let colours = Colours {
            change_id: pair(0xff_f3_b0, 0x14_3d_1f),
            commit_id: pair(0xc8_f0_d0, 0x00_00_00),
            ..DEFAULT_COLOURS
        };
        let fills = |cx: &App| {
            [IdKind::Change, IdKind::Commit]
                .map(|kind| id_chip("a".into(), kind, cx).style().background.clone())
        };
        let want = |hexes: [u32; 2]| hexes.map(|hex| Some(fill_of(hex).into()));
        cx.update(|cx| {
            Theme::change(ThemeMode::Light, None, cx);
            assert_eq!(fills(cx), want([0xec_da_fb, 0xd8_e3_fb]), "spec §6.4's defaults");
            crate::apply_theme(merge_config::settings::Theme::Light, &colours, cx);
            assert_eq!(fills(cx), want([0xff_f3_b0, 0xc8_f0_d0]));
            crate::apply_theme(merge_config::settings::Theme::Dark, &colours, cx);
            assert_eq!(fills(cx), want([0x14_3d_1f, 0x00_00_00]));
        });
    }
}
