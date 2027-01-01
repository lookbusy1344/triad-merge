//! The chip every window shows a revision's ID on: a change ID on one background, a commit ID
//! on another and a jj operation ID on a third, from the `color-change-id`, `color-commit-id` and
//! `color-operation-id` settings
//! (`docs/STYLE.md` § Controls). A right-click on a chip opens a menu that copies the IDs in
//! full (spec §6.5).

use std::ops::Range;
use std::rc::Rc;

use crate::scale::{self, at_base};
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, ElementId, FontWeight, Global, HighlightStyle, Hsla,
    IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, StyledText, div, rgb,
};
use merge_config::settings::{Colour, Colours, DEFAULT_COLOURS, Themed};
use vcs::{ChangeInfo, Divergence, IdKind, LineOrigin};

use crate::menu_button::{Item, RightClickMenu, Run};
use crate::pick_list::MARKED_BAND;
use crate::strings;

/// The ID's text size in a list: two px under the chrome's 12 px, as a monospace font looks
/// larger than the UI font beside it. A pane heading sets its own.
pub(crate) const TEXT_SIZE: Rems = at_base(10.);
/// The space either side of the ID.
const PADDING: Rems = at_base(4.);
/// A background at least this light takes dark text, a darker one light text.
const LIGHT_FILL: f32 = 0.5;
/// The lightness of the text, in the background's hue, on a light and on a dark background.
const DARK_TEXT: f32 = 0.25;
const LIGHT_TEXT: f32 = 0.85;
/// The lightness of the prefix that names the commit alone, further from the background.
const DARK_PREFIX: f32 = 0.12;
const LIGHT_PREFIX: f32 = 0.97;

/// The hue of the first change of an origin column, that of the default `color-change-id`, and
/// the step to the next change's: the golden angle, which keeps the hues of any few
/// consecutive changes far apart. Both in turns of the colour wheel.
const FIRST_HUE: f32 = 0.757;
const HUE_STEP: f32 = 0.381_966;
/// The saturation and lightness of those fills in a light and in a dark theme.
const LIGHT_SERIES: (f32, f32) = (0.75, 0.87);
const DARK_SERIES: (f32, f32) = (0.45, 0.24);
/// The saturation and lightness of the line that joins a run of lines from one change, in a
/// light and in a dark theme: at least 3:1 on the background, for each hue.
const LIGHT_LINE: (f32, f32) = (0.55, 0.38);
const DARK_LINE: (f32, f32) = (0.55, 0.6);

/// What an ID on a chip names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    Revision(IdKind),
    /// A jj operation, as `jj op log` lists it.
    Operation,
}

/// The IDs a chip's menu copies, in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FullId {
    /// A commit: jj's change ID, which git does not have, and the commit ID.
    Revision { change: Option<SharedString>, commit: SharedString },
    /// A jj operation.
    Operation(SharedString),
}

impl FullId {
    /// `change`'s IDs.
    pub(crate) fn of(change: &ChangeInfo) -> Self {
        Self::Revision {
            change: change.full.change.as_deref().map(|id| id.to_owned().into()),
            commit: change.full.commit.clone().into(),
        }
    }

    /// The IDs of copy `offset` of a divergent change, whose commit is `commit`. jj refuses the
    /// change ID without the number.
    fn of_copy(commit: &ChangeInfo, offset: usize) -> Self {
        Self::Revision {
            change: commit.full.change.as_deref().map(|id| format!("{id}/{offset}").into()),
            commit: commit.full.commit.clone().into(),
        }
    }

    /// The IDs that name `commit` in the VCS. A hidden commit of a divergent change has only its
    /// commit ID.
    pub(crate) fn of_commit(commit: &ChangeInfo, divergence: Option<Divergence>) -> Self {
        match divergence {
            None => Self::of(commit),
            Some(Divergence::Copy(offset)) => Self::of_copy(commit, offset),
            Some(Divergence::Hidden) => Self::of_hidden(commit),
        }
    }

    /// The commit ID alone, because the change ID of a hidden commit does not name it.
    fn of_hidden(commit: &ChangeInfo) -> Self {
        Self::Revision { change: None, commit: commit.full.commit.clone().into() }
    }

    /// The IDs that name the commit `origin` in the VCS.
    pub(crate) fn of_origin(origin: &LineOrigin) -> Self {
        if origin.hidden {
            Self::of_hidden(&origin.change)
        } else {
            Self::of_commit(&origin.change, origin.divergence)
        }
    }

    /// Each item of the menu: its label and the ID it copies, the change ID first.
    pub(crate) fn copies(&self) -> Vec<(SharedString, SharedString)> {
        match self {
            Self::Revision { change, commit } => change
                .iter()
                .map(|change| (strings::copy_change_id(), change.clone()))
                .chain([(strings::copy_commit_id(), commit.clone())])
                .collect(),
            Self::Operation(operation) => vec![(strings::copy_operation_id(), operation.clone())],
        }
    }
}

/// An ID as a window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortId {
    pub text: SharedString,
    /// How many leading characters name the commit alone, as jj highlights them; none for an
    /// operation's ID and for git's.
    pub unique: Option<usize>,
    /// What the chip's menu copies; no menu without it.
    pub full: Option<FullId>,
}

impl<T: Into<SharedString>> From<T> for ShortId {
    /// An ID without a highlighted prefix or a menu.
    fn from(text: T) -> Self {
        Self { text: text.into(), unique: None, full: None }
    }
}

impl ShortId {
    /// The ID of `kind` that `change` shows, with a menu that copies both of its IDs.
    pub(crate) fn of(change: &ChangeInfo, kind: IdKind) -> Self {
        Self {
            text: change.id(kind).to_owned().into(),
            unique: change.unique(kind),
            full: Some(FullId::of(change)),
        }
    }
}

/// The IDs of a copy of a divergent change, as the list of the copies and the heading of its
/// pane show them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyIds {
    pub offset: usize,
    /// The number that jj gives the copy, `/0`.
    pub number: ShortId,
    pub commit: ShortId,
}

impl CopyIds {
    /// The IDs of `commit`, which jj numbers `offset`.
    pub(crate) fn of(commit: &ChangeInfo, offset: usize) -> Self {
        let text = SharedString::from(format!("/{offset}"));
        let full = FullId::of_copy(commit, offset);
        Self {
            offset,
            number: ShortId { unique: Some(text.len()), text, full: Some(full.clone()) },
            commit: ShortId { full: Some(full), ..ShortId::of(commit, IdKind::Commit) },
        }
    }

    /// The parts of `title` before and after these IDs. None when it does not show them.
    pub(crate) fn split<'a>(&self, title: &'a str) -> Option<(&'a str, &'a str)> {
        let (before, after) =
            title.split_once(&format!("{} {}", self.number.text, self.commit.text))?;
        Some((before.trim_end(), after.trim_start()))
    }
}

/// The element ID of the chip at part `n` of a list row or heading.
#[must_use]
pub fn chip_id(n: usize) -> ElementId {
    ElementId::NamedInteger("id-chip".into(), n as u64)
}

/// A menu row for each ID of `full`. A host whose element has its own right-click menu adds
/// these rows to it.
pub(crate) fn copy_items(full: &FullId) -> impl Iterator<Item = Item> + use<> {
    full.copies().into_iter().map(|(label, id)| Item {
        icon: IconName::Copy,
        label,
        run: Run::Call(Rc::new(move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(id.to_string()));
        })),
        checked: None,
    })
}

/// `chip`, which a right-click opens the compact copy menu of `full` on; `chip` alone without
/// `full`. `id` names the menu's state among the chip's siblings.
pub(crate) fn copyable(
    id: impl Into<SharedString>,
    chip: impl IntoElement,
    full: Option<&FullId>,
) -> AnyElement {
    match full {
        Some(full) => {
            RightClickMenu::new(id, chip, strings::id_menu(), copy_items(full)).into_any_element()
        }
        None => chip.into_any_element(),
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
pub fn install(colours: &Colours, cx: &mut App) {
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

/// The hue of change `slot` of a series that tells changes apart, counted from 0.
fn series_hue(slot: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a rounded hue is still a hue")]
    let hue = HUE_STEP.mul_add(slot as f32, FIRST_HUE);
    hue.fract()
}

/// The fill of change `slot` of the series.
fn series_fill(slot: usize, dark: bool) -> Hsla {
    let (s, l) = if dark { DARK_SERIES } else { LIGHT_SERIES };
    Hsla { h: series_hue(slot), s, l, a: 1. }
}

/// The colour of the line that joins the lines of change `slot` of the series, or of jj's `@`
/// without one.
pub(crate) fn series_line(slot: Option<usize>, dark: bool) -> Hsla {
    let (s, l) = if dark { DARK_LINE } else { LIGHT_LINE };
    Hsla { h: slot.map_or(MARKED_BAND.h, series_hue), s, l, a: 1. }
}

/// `id` on the chip of change `slot` in its series.
pub(crate) fn series_chip(id: &ShortId, slot: usize, cx: &App) -> Div {
    chip_on(id, series_fill(slot, cx.theme().is_dark()), cx)
}

/// `id`, the ID of what `named` says, on its chip.
pub(crate) fn id_chip(id: &ShortId, named: Named, cx: &App) -> Div {
    chip_on(id, fill(named, cx), cx)
}

/// `id`, the short ID of a commit, on its chip, for a view of a host. The first `unique`
/// characters stand out, as those that name the commit alone.
#[must_use]
pub fn short_id_chip(
    id: impl Into<SharedString>,
    unique: Option<usize>,
    kind: IdKind,
    cx: &App,
) -> Div {
    id_chip(&ShortId { unique, ..ShortId::from(id) }, Named::Revision(kind), cx)
}

/// The background of a chip for what `named` says.
fn fill(named: Named, cx: &App) -> Hsla {
    let fills = Fills::of(cx);
    let fill = match named {
        Named::Revision(IdKind::Change) => fills.change,
        Named::Revision(IdKind::Commit) => fills.commit,
        Named::Operation => fills.operation,
    };
    rgb(fill.get(cx.theme().is_dark()).hex()).into()
}

/// The background and the text colour of a commit's chip, for a control that chooses one.
pub(crate) fn commit_colours(cx: &App) -> (Hsla, Hsla) {
    let fill = fill(Named::Revision(IdKind::Commit), cx);
    (fill, text_on(fill))
}

/// `id` on a chip filled with `fill`.
fn chip_on(id: &ShortId, fill: Hsla, cx: &App) -> Div {
    let theme = cx.theme();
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

/// The width of a chip with an ID of `characters` in `text_size`: the text, then the padding on
/// each side.
pub(crate) fn chip_width(characters: usize, text_size: Pixels, cx: &App) -> Pixels {
    let text = cx.text_system();
    let font = text.resolve_font(&gpui_kit::font(cx.theme().mono_font_family.clone()));
    // Each character of a monospace font is as wide as its widest, `m`.
    let advance = text.advance(font, text_size, 'm').map_or_else(
        |error| {
            tracing::warn!(%error, "cannot measure the font of the IDs; its em gives the width");
            text_size
        },
        |advance| advance.width,
    );
    #[expect(clippy::cast_precision_loss, reason = "an ID has at most 128 characters")]
    let characters = characters as f32;
    (advance * characters).ceil() + scale::pixels(PADDING, cx) * 2.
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
    fn an_id_reads_on_every_fill_of_the_series() {
        for (slot, dark) in (0..500).flat_map(|slot| [(slot, false), (slot, true)]) {
            let fill = series_fill(slot, dark);
            let ratio = contrast(text_on(fill).into(), fill.into());
            assert!(ratio >= READABLE, "slot {slot}, dark {dark}: {ratio:.2}");
        }
    }

    #[gpui_kit::test]
    fn the_line_of_a_run_shows_on_the_background_in_both_themes(cx: &mut TestAppContext) {
        /// WCAG's least contrast for a mark.
        const VISIBLE: f32 = 3.;
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                for slot in (0..500).map(Some).chain([None]) {
                    let line = series_line(slot, theme.is_dark());
                    let ratio = contrast(line.into(), theme.background.into());
                    assert!(ratio >= VISIBLE, "{mode:?}, slot {slot:?}: {ratio:.2}");
                }
            });
        }
    }

    #[test]
    fn the_first_changes_of_the_series_have_hues_far_apart() {
        // An eighth of the wheel between any two of five is 45 degrees.
        const FAR: f32 = 0.125;
        let hues = [0, 1, 2, 3, 4].map(|slot| series_fill(slot, false).h);
        for (n, a) in hues.iter().enumerate() {
            for b in &hues[n + 1..] {
                let apart = (a - b).abs();
                assert!(apart.min(1. - apart) >= FAR, "{a} and {b}");
            }
        }
    }

    #[test]
    fn a_jj_revision_copies_its_change_id_then_its_commit_and_git_its_commit_alone() {
        let commit: SharedString = "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".into();
        let change: SharedString = "qpvuntsmwlqtpsluzzsnyyzlmlwvmlnu".into();
        let jj = FullId::Revision { change: Some(change.clone()), commit: commit.clone() };
        assert_eq!(
            jj.copies(),
            [("Copy Change ID".into(), change), ("Copy Commit ID".into(), commit.clone())]
        );
        let git = FullId::Revision { change: None, commit: commit.clone() };
        assert_eq!(git.copies(), [("Copy Commit ID".into(), commit)]);
        let operation: SharedString = "8f1e".repeat(32).into();
        assert_eq!(
            FullId::Operation(operation.clone()).copies(),
            [("Copy Operation ID".into(), operation)]
        );
    }

    #[test]
    fn both_ids_of_a_divergent_copy_copy_the_change_id_with_its_number() {
        let commit = ChangeInfo {
            commit: "1a2b3c4d".to_owned(),
            change_id: Some("qpvuntsm".to_owned()),
            full: vcs::FullIds {
                commit: "1a2b3c4d5e6f".to_owned(),
                change: Some("qpvuntsmwlqt".to_owned()),
            },
            summary: None,
            unique: vcs::UniquePrefixes::default(),
        };
        let full = Some(FullId::Revision {
            change: Some("qpvuntsmwlqt/2".into()),
            commit: "1a2b3c4d5e6f".into(),
        });
        let ids = CopyIds::of(&commit, 2);
        assert_eq!([ids.number.full, ids.commit.full], [full.clone(), full]);
    }

    #[test]
    fn the_unique_prefix_alone_is_highlighted() {
        let id = |unique| ShortId { text: "qpvuntsm".into(), unique, full: None };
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
            crate::apply_theme(
                merge_config::settings::Theme::Light,
                &colours,
                crate::FONT_SIZE,
                cx,
            );
            assert_eq!(fills(cx), want([0xff_f3_b0, 0xc8_f0_d0, 0xdd_dd_dd]));
            crate::apply_theme(merge_config::settings::Theme::Dark, &colours, crate::FONT_SIZE, cx);
            assert_eq!(fills(cx), want([0x14_3d_1f, 0x00_00_00, 0x11_11_11]));
        });
    }
}
