//! The chip every window shows a revision's ID on: a change ID on one background, a commit ID
//! on another and a jj operation ID on a third, from the `color-change-id`, `color-commit-id` and
//! `color-operation-id` settings
//! (`docs/STYLE.md` § Controls).

use std::ops::Range;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Div, FontWeight, Global, HighlightStyle, Hsla, ParentElement as _, Pixels, SharedString,
    Styled as _, StyledText, div, px, rgb,
};
use merge_config::settings::{Colour, Colours, DEFAULT_COLOURS, Themed};
use vcs::{ChangeInfo, IdKind};

/// The ID's text size in a list: two px under the chrome's 12 px, as a monospace font looks
/// larger than the UI font beside it. A pane heading sets its own.
const TEXT_SIZE: Pixels = px(10.);
/// The space either side of the ID.
const PADDING: Pixels = px(4.);
/// A background at least this light takes dark text, a darker one light text.
const LIGHT_FILL: f32 = 0.5;
/// The lightness of the text, in the background's hue, on a light and on a dark background.
const DARK_TEXT: f32 = 0.25;
const LIGHT_TEXT: f32 = 0.85;
/// The lightness of the prefix that names the commit alone, further from the background.
const DARK_PREFIX: f32 = 0.12;
const LIGHT_PREFIX: f32 = 0.97;

/// What an ID on a chip names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    Revision(IdKind),
    /// A jj operation, as `jj op log` lists it.
    Operation,
}

/// An ID as a window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortId {
    pub text: SharedString,
    /// How many leading characters name the commit alone, as jj highlights them; none for an
    /// operation's ID and for git's.
    pub unique: Option<usize>,
}

impl<T: Into<SharedString>> From<T> for ShortId {
    /// An ID without a highlighted prefix.
    fn from(text: T) -> Self {
        Self { text: text.into(), unique: None }
    }
}

impl ShortId {
    /// The ID of `kind` that `change` shows.
    pub(crate) fn of(change: &ChangeInfo, kind: IdKind) -> Self {
        Self { text: change.id(kind).to_owned().into(), unique: change.unique(kind) }
    }
}

/// The chips' backgrounds in each theme, held for the app as the theme is.
#[derive(Debug, Clone, Copy)]
struct Fills {
    change: Themed<Colour>,
    commit: Themed<Colour>,
    operation: Themed<Colour>,
}

impl Global for Fills {}

impl Fills {
    const fn new(colours: &Colours) -> Self {
        Self {
            change: colours.change_id,
            commit: colours.commit_id,
            operation: colours.operation_id,
        }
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

/// How the unique prefix stands out on `fill`, as `jj log` sets it apart: bold, and further
/// from the background than the rest.
fn prefix_on(fill: Hsla) -> HighlightStyle {
    let l = if fill.l >= LIGHT_FILL { DARK_PREFIX } else { LIGHT_PREFIX };
    HighlightStyle {
        color: Some(Hsla { l, ..fill }),
        font_weight: Some(FontWeight::BOLD),
        ..HighlightStyle::default()
    }
}

/// The range of `id`'s text to highlight.
fn prefix(id: &ShortId) -> Option<Range<usize>> {
    id.unique.filter(|&len| len > 0).map(|len| 0..len.min(id.text.len()))
}

/// `id`, the ID of what `named` says, on its chip.
pub(crate) fn id_chip(id: &ShortId, named: Named, cx: &App) -> Div {
    let theme = cx.theme();
    let fills = Fills::of(cx);
    let fill = match named {
        Named::Revision(IdKind::Change) => fills.change,
        Named::Revision(IdKind::Commit) => fills.commit,
        Named::Operation => fills.operation,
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
        .child(
            StyledText::new(id.text.clone())
                .with_highlights(prefix(id).map(|range| (range, prefix_on(fill)))),
        )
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
        let Colours { change_id, commit_id, operation_id, .. } = DEFAULT_COLOURS;
        let defaults = [change_id, commit_id, operation_id]
            .map(|fill| [fill.light, fill.dark].map(Colour::hex));
        // Pale yellow, pale green, grey, white, dark green and black.
        let set = [0xff_f3_b0, 0xc8_f0_d0, 0xdd_dd_dd, 0xff_ff_ff, 0x14_3d_1f, 0x00_00_00];
        for hex in defaults.into_iter().flatten().chain(set) {
            let fill = fill_of(hex);
            let ratio = contrast(text_on(fill).into(), fill.into());
            assert!(ratio >= READABLE, "#{hex:06x}: {ratio:.2}");
            let prefix = prefix_on(fill).color.expect("the prefix has a colour of its own");
            let stronger = contrast(prefix.into(), fill.into());
            assert!(stronger > ratio, "#{hex:06x}: {stronger:.2} against {ratio:.2}");
        }
    }

    #[test]
    fn the_unique_prefix_alone_is_highlighted() {
        let id = |unique| ShortId { text: "qpvuntsm".into(), unique };
        assert_eq!(prefix(&id(Some(2))), Some(0..2));
        assert_eq!(prefix(&id(Some(8))), Some(0..8));
        assert_eq!(prefix(&id(None)), None, "git's IDs and an operation's");
    }

    #[gpui_kit::test]
    fn each_kind_takes_its_setting_for_the_theme(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let pair = |light, dark| Themed { light: Colour::rgb(light), dark: Colour::rgb(dark) };
        let colours = Colours {
            change_id: pair(0xff_f3_b0, 0x14_3d_1f),
            commit_id: pair(0xc8_f0_d0, 0x00_00_00),
            operation_id: pair(0xdd_dd_dd, 0x11_11_11),
            ..DEFAULT_COLOURS
        };
        let fills = |cx: &App| {
            [Named::Revision(IdKind::Change), Named::Revision(IdKind::Commit), Named::Operation]
                .map(|named| id_chip(&"a".into(), named, cx).style().background.clone())
        };
        let want = |hexes: [u32; 3]| hexes.map(|hex| Some(fill_of(hex).into()));
        cx.update(|cx| {
            Theme::change(ThemeMode::Light, None, cx);
            assert_eq!(
                fills(cx),
                want([0xec_da_fb, 0xd8_e3_fb, 0xe4_e4_e7]),
                "spec §6.4's defaults"
            );
            crate::apply_theme(merge_config::settings::Theme::Light, &colours, cx);
            assert_eq!(fills(cx), want([0xff_f3_b0, 0xc8_f0_d0, 0xdd_dd_dd]));
            crate::apply_theme(merge_config::settings::Theme::Dark, &colours, cx);
            assert_eq!(fills(cx), want([0x14_3d_1f, 0x00_00_00, 0x11_11_11]));
        });
    }
}
