//! Colours for region tones (spec §5): left blue, right indigo, side 3 pink, side 4 green, base
//! yellow, conflict orange, edited purple, word-merged green, moved a faint teal by default. Bands are translucent so text and the active
//! line show through.
//!
//! A window builds its [`Palette`] from the settings' colours (spec §6.4) when it opens.

use gpui_kit::{Hsla, Rgba, hsla, rgb};
use merge_config::settings::{Colour, Colours, DEFAULT_COLOURS, Themed};
use merge_view::marks::Tone;

const OPAQUE: f32 = 1.;
/// A move's band opacity as a share of the others': fainter than a side's band, since a move
/// explains where text came from and needs no action.
const MOVED_BAND_SHARE: f32 = 0.5;
/// The inherited colour's share when a side's tone blends toward it: an inherited conflict's
/// blocks keep a trace of their side's hue.
const INHERITED_SHARE: f32 = 0.6;
/// The grey of the cleared tone, which has no setting.
const CLEARED_LIGHTNESS: f32 = 0.45;
const CLEARED_LIGHTNESS_DARK: f32 = 0.65;

/// The colours of one theme.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tones {
    left: Hsla,
    right: Hsla,
    side_3: Hsla,
    side_4: Hsla,
    base: Hsla,
    conflict: Hsla,
    edited: Hsla,
    both: Hsla,
    word_merged: Hsla,
    cleared: Hsla,
    current: Hsla,
    deleted: Hsla,
    resolved: Hsla,
    inherited: Hsla,
    lookalike: Hsla,
    band_opacity: f32,
}

impl Tones {
    fn new(colours: &Colours, dark: bool) -> Self {
        let pick = |colour: Themed<Colour>| Hsla::from(rgb(colour.get(dark).hex()));
        let cleared = if dark { CLEARED_LIGHTNESS_DARK } else { CLEARED_LIGHTNESS };
        Self {
            left: pick(colours.left),
            right: pick(colours.right),
            side_3: pick(colours.side_3),
            side_4: pick(colours.side_4),
            base: pick(colours.base),
            conflict: pick(colours.conflict),
            edited: pick(colours.edited),
            both: pick(colours.both),
            word_merged: pick(colours.word_merged),
            cleared: hsla(0., 0., cleared, OPAQUE),
            current: pick(colours.current),
            deleted: pick(colours.deleted),
            resolved: pick(colours.resolved),
            inherited: pick(colours.inherited),
            lookalike: pick(colours.lookalike),
            band_opacity: colours.band_opacity.get(dark),
        }
    }

    /// The opaque colour of a tone's gutter marks, labels and changed words.
    pub(crate) const fn mark(&self, tone: Tone) -> Hsla {
        match tone {
            Tone::Left => self.left,
            Tone::Right => self.right,
            Tone::Side3 => self.side_3,
            Tone::Side4 => self.side_4,
            Tone::Base => self.base,
            Tone::Conflict => self.conflict,
            Tone::Edited => self.edited,
            Tone::Both | Tone::Moved => self.both,
            Tone::WordMerged => self.word_merged,
            Tone::Cleared => self.cleared,
            Tone::Inherited => self.inherited,
        }
    }

    /// The translucent band behind a tone's rows: its mark at the band opacity, a move's at
    /// [`MOVED_BAND_SHARE`] of it.
    pub(crate) const fn band(&self, tone: Tone) -> Hsla {
        let band = self.translucent(self.mark(tone));
        match tone {
            Tone::Moved => Hsla { a: band.a * MOVED_BAND_SHARE, ..band },
            _ => band,
        }
    }

    /// The band behind an inherited conflict's rows in `tone`: the tone's mark blended
    /// [`INHERITED_SHARE`] of the way toward the inherited colour, at the band opacity.
    pub(crate) fn inherited_band(&self, tone: Tone) -> Hsla {
        let (from, to) = (Rgba::from(self.mark(tone)), Rgba::from(self.inherited));
        let mix = |a: f32, b: f32| a + (b - a) * INHERITED_SHARE;
        let blended =
            Rgba { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b), a: 1. };
        self.translucent(Hsla::from(blended))
    }

    /// The colour of the current region's bars in the top panes and frame in the result.
    pub(crate) const fn current(&self) -> Hsla {
        self.current
    }

    /// The colour of a deletion's note and marks in the input panes.
    pub(crate) const fn deleted(&self) -> Hsla {
        self.deleted
    }

    /// The colour of the frame on a lookalike character, and of the fill inside it.
    pub(crate) const fn lookalike(&self) -> Hsla {
        self.lookalike
    }

    /// The conflict badge's background: the conflict band while any conflict is unresolved,
    /// the resolved colour's band once none is.
    pub(crate) const fn conflict_badge(&self, resolved: bool) -> Hsla {
        if resolved { self.translucent(self.resolved) } else { self.band(Tone::Conflict) }
    }

    /// `colour` at the band opacity, as a tone's band takes its mark.
    pub(crate) const fn translucent(&self, colour: Hsla) -> Hsla {
        Hsla { a: self.band_opacity, ..colour }
    }
}

/// The colours of both themes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Palette {
    light: Tones,
    dark: Tones,
}

impl Palette {
    pub(crate) fn new(colours: &Colours) -> Self {
        Self { light: Tones::new(colours, false), dark: Tones::new(colours, true) }
    }

    /// The dark theme's colours when `dark`, else the light theme's.
    pub(crate) const fn tones(&self, dark: bool) -> &Tones {
        if dark { &self.dark } else { &self.light }
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::new(&DEFAULT_COLOURS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONES: [Tone; 11] = [
        Tone::Left,
        Tone::Right,
        Tone::Side3,
        Tone::Side4,
        Tone::Base,
        Tone::Both,
        Tone::Conflict,
        Tone::Edited,
        Tone::Cleared,
        Tone::WordMerged,
        Tone::Inherited,
    ];
    /// The tones without a hue, which the hue tests leave out.
    const GREYS: [Tone; 2] = [Tone::Cleared, Tone::Inherited];
    const THEMES: [bool; 2] = [false, true];
    const DEGREES: f32 = 360.;
    /// Hues closer than this read as one colour in a translucent band. The default hues
    /// keep this gap before they round to `#rrggbb`, which moves each by up to
    /// [`HEX_HUE_ROUNDING`].
    const MIN_HUE_GAP: f32 = 30.;
    /// Indigo, per spec §5: between blue and violet.
    const INDIGO: std::ops::RangeInclusive<f32> = 235.0..=260.0;
    /// Blue, per spec §5: between cyan and violet.
    const BLUE: std::ops::RangeInclusive<f32> = 190.0..=250.0;
    /// Red: within 10 degrees of 0.
    const RED_MAX_GAP: f32 = 10.;
    /// The most a hue moves when an HSL colour rounds to `#rrggbb`, in degrees.
    const HEX_HUE_ROUNDING: f32 = 0.5;
    /// The most saturation or lightness moves when an HSL colour rounds to `#rrggbb`.
    const HEX_ROUNDING: f32 = 1. / 255.;

    fn hue_of(colour: Hsla) -> f32 {
        colour.h * DEGREES
    }

    fn hue_gap(a: f32, b: f32) -> f32 {
        (a - b).abs().min(DEGREES - (a - b).abs())
    }

    /// Whether `colour` is the HSL colour `hue`, `s`, `l`, rounded to `#rrggbb`.
    fn rounds_from(colour: Hsla, hue: f32, s: f32, l: f32) -> bool {
        hue_gap(hue_of(colour), hue) <= HEX_HUE_ROUNDING
            && (colour.s - s).abs() <= HEX_ROUNDING
            && (colour.l - l).abs() <= HEX_ROUNDING
    }

    #[test]
    fn the_default_light_left_mark_is_2273c3_and_its_band_that_at_0_18() {
        let palette = Palette::default();
        let light = palette.tones(false);
        let left = Hsla::from(rgb(0x22_73_c3));
        assert_eq!(light.mark(Tone::Left), left);
        assert_eq!(light.band(Tone::Left), Hsla { a: 0.18, ..left });
    }

    #[test]
    fn the_default_marks_are_the_tones_hues_at_the_theme_lightness() {
        let palette = Palette::default();
        for (dark, l) in [(false, 0.45), (true, 0.65)] {
            let tones = palette.tones(dark);
            for (tone, hue) in [
                (Tone::Left, 210.),
                (Tone::Right, 245.),
                (Tone::Side3, 320.),
                (Tone::Base, 55.),
                (Tone::Conflict, 25.),
                (Tone::Edited, 275.),
                (Tone::Both, 180.),
                (Tone::WordMerged, 120.),
            ] {
                let mark = tones.mark(tone);
                assert!(rounds_from(mark, hue, 0.7, l), "{tone:?} {mark:?} dark {dark}");
            }
            // The green of the light theme is darker, so that its text reads on white.
            let side_4 = if dark { l } else { 0.3 };
            assert!(rounds_from(tones.mark(Tone::Side4), 150., 0.7, side_4), "dark {dark}");
            assert!(rounds_from(tones.deleted(), 0., 0.7, l), "dark {dark}");
            assert!(rounds_from(tones.resolved, 140., 0.7, l), "dark {dark}");
        }
        assert!(rounds_from(palette.tones(false).current(), 88., 0.85, 0.4));
        assert!(rounds_from(palette.tones(true).current(), 88., 0.75, 0.55));
    }

    /// The mark of a side is also the colour of its small text: its number and its label.
    #[test]
    fn the_number_of_each_side_reads_on_the_background() {
        const LEAST_CONTRAST: f32 = 4.5;
        for (dark, background) in [(false, 0xff_ff_ff), (true, 0x0a_0a_0a)] {
            for tone in [Tone::Left, Tone::Right, Tone::Side3, Tone::Side4] {
                let mark = Rgba::from(Palette::default().tones(dark).mark(tone));
                let ratio = crate::contrast::contrast(mark, rgb(background));
                assert!(ratio >= LEAST_CONTRAST, "{tone:?} {ratio} dark {dark}");
            }
        }
    }

    #[test]
    fn a_set_colour_gives_its_mark_and_band_at_the_theme_opacity() {
        let colours =
            Colours { conflict: Themed::both(Colour::rgb(0xff_00_00)), ..DEFAULT_COLOURS };
        let palette = Palette::new(&colours);
        let red = hsla(0., 1., 0.5, OPAQUE);
        assert_eq!(palette.tones(false).mark(Tone::Conflict), red);
        assert_eq!(palette.tones(false).band(Tone::Conflict), hsla(0., 1., 0.5, 0.18));
        assert_eq!(palette.tones(true).band(Tone::Conflict), hsla(0., 1., 0.5, 0.28));
        assert_eq!(
            palette.tones(false).mark(Tone::Left),
            Palette::default().tones(false).mark(Tone::Left)
        );
    }

    #[test]
    fn each_theme_takes_its_own_colour_and_opacity() {
        let colours = Colours {
            left: Themed { light: Colour::rgb(0x00_00_ff), dark: Colour::rgb(0x00_ff_00) },
            band_opacity: Themed { light: 0.5, dark: 0.25 },
            ..DEFAULT_COLOURS
        };
        let palette = Palette::new(&colours);
        assert_eq!(palette.tones(false).band(Tone::Left), hsla(240. / DEGREES, 1., 0.5, 0.5));
        assert_eq!(palette.tones(true).band(Tone::Left), hsla(120. / DEGREES, 1., 0.5, 0.25));
    }

    #[test]
    fn every_setting_colours_its_own_tone() {
        let colours = Colours {
            left: Themed::both(Colour::rgb(0x01_00_00)),
            right: Themed::both(Colour::rgb(0x02_00_00)),
            side_3: Themed::both(Colour::rgb(0x0d_00_00)),
            side_4: Themed::both(Colour::rgb(0x0e_00_00)),
            base: Themed::both(Colour::rgb(0x03_00_00)),
            conflict: Themed::both(Colour::rgb(0x04_00_00)),
            edited: Themed::both(Colour::rgb(0x05_00_00)),
            both: Themed::both(Colour::rgb(0x06_00_00)),
            word_merged: Themed::both(Colour::rgb(0x07_00_00)),
            current: Themed::both(Colour::rgb(0x08_00_00)),
            deleted: Themed::both(Colour::rgb(0x09_00_00)),
            resolved: Themed::both(Colour::rgb(0x0a_00_00)),
            inherited: Themed::both(Colour::rgb(0x0b_00_00)),
            change_id: DEFAULT_COLOURS.change_id,
            commit_id: DEFAULT_COLOURS.commit_id,
            operation_id: DEFAULT_COLOURS.operation_id,
            lookalike: Themed::both(Colour::rgb(0x0c_00_00)),
            band_opacity: Themed::both(0.5),
        };
        let palette = Palette::new(&colours);
        let tones = palette.tones(false);
        let red = |n: u32| Hsla::from(rgb(n << 16));
        let got = [
            tones.mark(Tone::Left),
            tones.mark(Tone::Right),
            tones.mark(Tone::Base),
            tones.mark(Tone::Conflict),
            tones.mark(Tone::Edited),
            tones.mark(Tone::Both),
            tones.mark(Tone::WordMerged),
            tones.current(),
            tones.deleted(),
        ];
        assert!(got.into_iter().eq((1..=9).map(red)), "{got:?}");
        assert_eq!(tones.mark(Tone::Inherited), red(11));
        assert_eq!(tones.lookalike(), red(12));
        assert_eq!([Tone::Side3, Tone::Side4].map(|tone| tones.mark(tone)), [red(13), red(14)]);
        assert_eq!(tones.conflict_badge(true), Hsla { a: 0.5, ..red(10) });
        assert_eq!(tones.conflict_badge(false), Hsla { a: 0.5, ..red(4) });
    }

    #[test]
    fn a_move_takes_the_both_colour_with_a_band_half_as_strong() {
        for dark in THEMES {
            let palette = Palette::default();
            let tones = palette.tones(dark);
            let both = tones.band(Tone::Both);
            assert_eq!(tones.mark(Tone::Moved), tones.mark(Tone::Both), "dark {dark}");
            assert_eq!(tones.band(Tone::Moved), Hsla { a: both.a / 2., ..both }, "dark {dark}");
        }
    }

    #[test]
    fn the_cleared_tone_is_grey_whatever_the_colours() {
        for dark in THEMES {
            let grey = Palette::default().tones(dark).mark(Tone::Cleared);
            assert_eq!(grey.s, 0., "dark {dark}");
            assert_eq!(grey.a, OPAQUE, "dark {dark}");
        }
        assert_eq!(Palette::default().tones(false).mark(Tone::Cleared).l, 0.45);
        assert_eq!(Palette::default().tones(true).mark(Tone::Cleared).l, 0.65);
    }

    #[test]
    fn an_inherited_band_blends_its_tone_six_tenths_toward_the_inherited_colour() {
        // Black left and white inherited: 0.6 of the way is a grey of 0.6, at the opacity.
        let colours = Colours {
            left: Themed::both(Colour::rgb(0x00_00_00)),
            inherited: Themed::both(Colour::rgb(0xff_ff_ff)),
            band_opacity: Themed::both(0.5),
            ..DEFAULT_COLOURS
        };
        let band = Palette::new(&colours).tones(false).inherited_band(Tone::Left);
        assert_eq!(band.s, 0.);
        assert!((band.l - 0.6).abs() < 1e-6, "{band:?}");
        assert_eq!(band.a, 0.5);
        // The other way round: a white side toward a black inherited colour leaves 0.4.
        let colours = Colours {
            left: Themed::both(Colour::rgb(0xff_ff_ff)),
            inherited: Themed::both(Colour::rgb(0x00_00_00)),
            ..colours
        };
        let band = Palette::new(&colours).tones(false).inherited_band(Tone::Left);
        assert!((band.l - 0.4).abs() < 1e-6, "{band:?}");
    }

    #[test]
    fn the_default_inherited_tone_is_the_cleared_grey() {
        // Spec §6.4: `color-inherited` is `light:#737373,dark:#a6a6a6`, grey at the tones'
        // lightness.
        for (dark, l) in [(false, 0.45), (true, 0.65)] {
            let grey = Palette::default().tones(dark).mark(Tone::Inherited);
            assert!(rounds_from(grey, 0., 0., l), "{grey:?} dark {dark}");
        }
    }

    #[test]
    fn a_deletion_is_red_in_both_themes() {
        for dark in THEMES {
            let colour = Palette::default().tones(dark).deleted();
            let hue = hue_of(colour);
            assert!(hue_gap(hue, 0.) <= RED_MAX_GAP, "deletion hue {hue} in dark {dark}");
            assert_eq!(colour.a, 1., "deletion text is opaque in dark {dark}");
        }
    }

    #[test]
    fn the_current_region_highlight_stands_apart_from_every_tone() {
        for dark in THEMES {
            let palette = Palette::default();
            let tones = palette.tones(dark);
            let highlight = hue_of(tones.current());
            for tone in TONES.into_iter().filter(|t| !GREYS.contains(t)) {
                let gap = hue_gap(highlight, hue_of(tones.mark(tone)));
                assert!(
                    gap + 2. * HEX_HUE_ROUNDING >= MIN_HUE_GAP,
                    "highlight and {tone:?} are {gap} degrees apart in dark {dark}"
                );
            }
        }
    }

    #[test]
    fn left_is_blue_and_right_is_indigo_in_both_themes() {
        for dark in THEMES {
            let palette = Palette::default();
            let tones = palette.tones(dark);
            let (left, right) = (tones.mark(Tone::Left), tones.mark(Tone::Right));
            assert!(BLUE.contains(&hue_of(left)), "left {left:?} dark {dark}");
            assert!(INDIGO.contains(&hue_of(right)), "right {right:?} dark {dark}");
        }
    }

    #[test]
    fn marks_are_opaque_and_bands_let_text_through() {
        for dark in THEMES {
            let palette = Palette::default();
            let tones = palette.tones(dark);
            for tone in TONES {
                assert_eq!(tones.mark(tone).a, 1., "{tone:?} dark {dark}");
                let alpha = tones.band(tone).a;
                assert!(alpha > 0. && alpha < 1., "{tone:?} band alpha {alpha}");
            }
        }
    }

    #[test]
    fn tones_are_far_apart_on_the_colour_wheel() {
        for dark in THEMES {
            let palette = Palette::default();
            let tones = palette.tones(dark);
            let hues: Vec<(Tone, f32)> = TONES
                .iter()
                .filter(|t| !GREYS.contains(t))
                .map(|&t| (t, hue_of(tones.mark(t))))
                .collect();
            for (i, &(a, ha)) in hues.iter().enumerate() {
                for &(b, hb) in &hues[i + 1..] {
                    let gap = hue_gap(ha, hb);
                    assert!(
                        gap + 2. * HEX_HUE_ROUNDING >= MIN_HUE_GAP,
                        "{a:?} and {b:?} are {gap} degrees apart in dark {dark}"
                    );
                }
            }
        }
    }
}
