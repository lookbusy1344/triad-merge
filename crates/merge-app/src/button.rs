//! Text buttons, after Zed's `Button` (`crates/ui/src/components/button/`) at
//! `ButtonSize::Default` with a `LabelSize::Small` label: 22 px tall, 4 px side padding, a 12 px
//! label, a faint 1 px edge and a grey hover, as Zed's `ButtonStyle::Outlined` draws them. Icon
//! buttons stay ghost, as Zed's `IconButton`s are subtle (`docs/STYLE.md` § Controls).

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Colorize as _, Icon, Sizable as _};
use gpui_kit::{
    App, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    SharedString, Styled as _, div, px,
};

use crate::id_chip;

/// Zed's `ButtonSize::Default`.
pub(crate) const HEIGHT: Rems = at_base(22.);

/// The key context round a button that is inside a view that binds Enter. The binding excludes
/// it, so Enter on the button clicks the button.
pub(crate) const CONTEXT: &str = "TriadButtons";

/// How far a resting edge goes from the background to `border`. Zed's outlined edge,
/// `border.variant`, sits a third of the way from the button's fill to `border` in its One
/// themes: light `#ebebec`, `#dfdfe0`, `#c9c9ca`; dark `#2e343e`, `#363c46`, `#464b57`. triad
/// goes 85 % of the way, a step lighter than a divider, so the edge holds on a white dialog.
const EDGE_SHARE: f32 = 0.85;
/// A text button: gpui-kit's default variant at extra small gives the 12 px label, the 4 px
/// side padding and the grey hover with an `input` edge; the height and the faint resting edge
/// are Zed's.
#[must_use]
pub fn outlined(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    sized(id).border_color(faint_edge(cx)).label(label)
}

/// The button that finishes a dialog or writes from a tool window, which Enter takes in a
/// prompt: the outlined button on a light grey fill, `muted` at rest, `secondary` under the
/// pointer and `secondary_active` while pressed. The label keeps the text colour.
#[must_use]
pub fn default_action(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    default_fill(id, cx).label(label)
}

/// [`default_action`] without a label. A label added as a child takes the text size of its own
/// element, as the toolbar's labels do.
pub(crate) fn default_fill(id: impl Into<ElementId>, cx: &App) -> Button {
    let fill = grey_fill(cx);
    // A custom variant draws its resting fill at a fifth of its colour; `bg` sets it whole.
    sized(id).custom(fill.variant).bg(fill.rest).border_color(faint_edge(cx))
}

/// How far each segment lies over the next, so that the two share one edge.
const SHARED_EDGE: Pixels = px(1.);
/// The tick of the selected segment, and the room for it in the others.
const TICK: Rems = at_base(10.);

/// One button of [`segments`], after Zed's `ToggleButtonGroup`
/// (`crates/ui/src/components/button/toggle_button.rs`): a copy of a commit by its number, on
/// the colours of a commit's chip with a tick while it is selected.
pub(crate) fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &App,
) -> Button {
    let theme = cx.theme();
    let (fill, text) = if selected {
        id_chip::commit_colours(cx)
    } else {
        (theme.background, theme.muted_foreground)
    };
    let variant = ButtonCustomVariant::new(cx)
        .color(fill)
        .foreground(text)
        .hover(if selected { fill } else { theme.secondary })
        .active(if selected { fill } else { theme.secondary_active });
    let tick = div()
        .flex_none()
        .size(TICK)
        .children(selected.then(|| Icon::new(IconName::Check).size(TICK).text_color(text)));
    let label = div()
        .flex()
        .items_center()
        .gap_1()
        .pr_1()
        .font_family(theme.mono_font_family.clone())
        .text_size(id_chip::TEXT_SIZE)
        .text_color(text)
        .child(tick)
        .child(label.into());
    // A custom variant draws its resting fill at a fifth of its colour; `bg` sets it whole.
    sized(id).custom(variant).bg(fill).border_color(theme.border).toggled(selected).child(label)
}

/// A segmented control of `segments`, each from [`segment`]. A long one wraps.
pub(crate) fn segments(segments: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let segments = segments
        .into_iter()
        .map(|segment| div().flex_none().mr(-SHARED_EDGE).mb(-SHARED_EDGE).child(segment));
    div()
        .key_context(CONTEXT)
        .flex()
        .flex_wrap()
        .min_w_0()
        .pr(SHARED_EDGE)
        .pb(SHARED_EDGE)
        .children(segments)
}

/// The default action's fill.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GreyFill {
    rest: Hsla,
    variant: ButtonCustomVariant,
}

fn grey_fill(cx: &App) -> GreyFill {
    let theme = cx.theme();
    GreyFill {
        rest: theme.muted,
        variant: ButtonCustomVariant::new(cx)
            .color(theme.muted)
            .foreground(theme.foreground)
            .hover(theme.secondary)
            .active(theme.secondary_active),
    }
}

/// gpui-component borders only its default variant and outlined buttons, so the edge is set
/// here for every text button.
fn sized(id: impl Into<ElementId>) -> Button {
    Button::new(id).xsmall().h(HEIGHT).border_1()
}

fn faint_edge(cx: &App) -> Hsla {
    let theme = cx.theme();
    theme.border.mix_oklab(theme.background, EDGE_SHARE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::{AbsoluteLength, TestAppContext};

    fn in_mode(cx: &mut TestAppContext, mode: ThemeMode, check: impl FnOnce(&App)) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Theme::change(mode, None, cx);
            check(cx);
        });
    }

    /// Whether `colour` is `#rrggbb` to within one step a channel: the theme builds
    /// Tailwind's neutrals from oklch, which rounds a step either way.
    fn near(colour: Hsla, rrggbb: u32) -> bool {
        const STEP: f32 = 1. / 255.;
        let rgba = colour.to_rgb();
        let channel =
            |shift: u32| f32::from(u8::try_from((rrggbb >> shift) & 0xff).expect("a byte")) / 255.;
        [(rgba.r, 16), (rgba.g, 8), (rgba.b, 0)]
            .into_iter()
            .all(|(value, shift)| (value - channel(shift)).abs() <= STEP + f32::EPSILON)
    }

    /// gpui-component's light theme: `muted` is neutral-100, `secondary` neutral-200,
    /// `secondary_active` neutral-300 (Tailwind's neutral scale).
    #[gpui_kit::test]
    fn the_default_action_sits_on_light_grey(cx: &mut TestAppContext) {
        in_mode(cx, ThemeMode::Light, |cx| {
            let theme = cx.theme();
            let fill = grey_fill(cx);
            assert!(near(fill.rest, 0xf5_f5_f5), "rest {fill:?}");
            assert!(near(theme.secondary, 0xe5_e5_e5), "hover {:?}", theme.secondary);
            assert!(
                near(theme.secondary_active, 0xd4_d4_d4),
                "pressed {:?}",
                theme.secondary_active
            );
            let expected = ButtonCustomVariant::new(cx)
                .color(theme.muted)
                .foreground(theme.foreground)
                .hover(theme.secondary)
                .active(theme.secondary_active);
            assert_eq!(fill.variant, expected);
        });
    }

    /// Both buttons draw a 1 px edge on every side. gpui-component draws a border only for
    /// its default variant or an outlined button; the default action's grey is a custom one.
    #[gpui_kit::test]
    fn both_buttons_draw_a_one_pixel_edge(cx: &mut TestAppContext) {
        in_mode(cx, ThemeMode::Light, |cx| {
            let one = Some(AbsoluteLength::from(px(1.)));
            let check_edge = |name, mut button: Button| {
                let widths = button.style().border_widths.clone();
                let sides = [widths.top, widths.right, widths.bottom, widths.left];
                assert_eq!(sides, [one; 4], "{name}");
            };
            check_edge("outlined", outlined("o", "O", cx));
            check_edge("default", default_action("d", "D", cx));
        });
    }

    /// The edge sits 85 % of the way from the background to `border`, measured on lightness.
    #[gpui_kit::test]
    fn the_resting_edge_is_most_of_the_way_to_border(cx: &mut TestAppContext) {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            in_mode(cx, mode, |cx| {
                let (border, background) = (cx.theme().border, cx.theme().background);
                let share = (faint_edge(cx).l - background.l) / (border.l - background.l);
                assert!((share - 0.85).abs() < 0.05, "{mode:?}: share {share}");
            });
        }
    }
}
