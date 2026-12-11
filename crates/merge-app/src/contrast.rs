//! WCAG contrast, for the tests that check a colour reads on its background.

use gpui_kit::{Hsla, Rgba};

/// WCAG relative luminance: the linear cut-off, the offset and the channel weights.
const LINEAR_CUT: f32 = 0.039_28;
const LINEAR_DIVISOR: f32 = 12.92;
const GAMMA_OFFSET: f32 = 0.055;
const GAMMA: f32 = 2.4;
const WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
const FLARE: f32 = 0.05;

fn channel(value: f32) -> f32 {
    if value <= LINEAR_CUT {
        value / LINEAR_DIVISOR
    } else {
        ((value + GAMMA_OFFSET) / (1.0 + GAMMA_OFFSET)).powf(GAMMA)
    }
}

fn luminance(colour: Rgba) -> f32 {
    [colour.r, colour.g, colour.b]
        .into_iter()
        .zip(WEIGHTS)
        .map(|(value, weight)| channel(value) * weight)
        .sum()
}

pub(crate) fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + FLARE) / (a.min(b) + FLARE)
}

/// `top` drawn over the opaque `under`.
pub(crate) fn over(top: Hsla, under: Rgba) -> Rgba {
    let top = Rgba::from(top);
    let mix = |t: f32, u: f32| t * top.a + u * (1.0 - top.a);
    Rgba { r: mix(top.r, under.r), g: mix(top.g, under.g), b: mix(top.b, under.b), a: 1.0 }
}
