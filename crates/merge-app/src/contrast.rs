//! WCAG contrast, and the text colour that reads on a background.

use gpui_kit::{Hsla, Rgba};

/// WCAG relative luminance: the linear cut-off, the offset and the channel weights.
const LINEAR_CUT: f32 = 0.039_28;
const LINEAR_DIVISOR: f32 = 12.92;
const GAMMA_OFFSET: f32 = 0.055;
const GAMMA: f32 = 2.4;
const WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
const FLARE: f32 = 0.05;
/// The least contrast of text.
const READABLE: f32 = 4.5;
/// The steps from a colour to black or white.
const LIGHTNESS_STEPS: u8 = 100;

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

/// The contrast of two luminances.
fn ratio(a: f32, b: f32) -> f32 {
    (a.max(b) + FLARE) / (a.min(b) + FLARE)
}

#[cfg(test)]
pub(crate) fn contrast(a: Rgba, b: Rgba) -> f32 {
    ratio(luminance(a), luminance(b))
}

/// `top` drawn over the opaque `under`.
pub(crate) fn over(top: Hsla, under: Rgba) -> Rgba {
    let top = Rgba::from(top);
    let mix = |t: f32, u: f32| t * top.a + u * (1.0 - top.a);
    Rgba { r: mix(top.r, under.r), g: mix(top.g, under.g), b: mix(top.b, under.b), a: 1.0 }
}

/// `colour`, or the nearest lightness of its hue that reads as text on `background`.
pub(crate) fn readable(colour: Hsla, background: Rgba) -> Hsla {
    let to = |l: f32| Hsla { l, ..colour };
    let background = luminance(background);
    let end = if ratio(0., background) > ratio(1., background) { 0. } else { 1. };
    (0..=LIGHTNESS_STEPS)
        .map(|step| f32::from(step) / f32::from(LIGHTNESS_STEPS))
        .map(|share| to(colour.l + (end - colour.l) * share))
        .find(|&text| ratio(luminance(text.into()), background) >= READABLE)
        .unwrap_or_else(|| to(end))
}
