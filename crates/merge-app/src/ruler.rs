//! The overview ruler's strip (`docs/DESIGN.md` §E4): the marks of
//! [`merge_view::ruler`], painted down a narrow strip, with the pane's vertical scrollbar
//! thumb over them. A click on a mark goes to its region; a click elsewhere scrolls there; a
//! drag of the thumb scrolls the pane.

use merge_core::index::RegionIx;
use std::cell::Cell;
use std::rc::Rc;

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::input::EditorState;
use gpui_kit::{
    App, Bounds, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Styled as _, TestSupportExt as _,
    Window, canvas, div, fill, point, px, size,
};
use merge_view::marks::Tone;
use merge_view::ruler::{RulerMark, Style, drag_offset, line_at, mark_at, painted, thumb};

use crate::scrollbars::Feed;
use crate::tones::Tones;

/// The strip's width.
const RULER_WIDTH: Rems = at_base(12.);
/// The shortest a mark paints, so a one-line region shows in a long file.
const RULER_MIN_MARK: Rems = at_base(2.);
/// The shortest the thumb paints, so a long file leaves it something to grab.
const MIN_THUMB: Rems = at_base(16.);
/// How much of the foreground the thumb takes.
const THUMB_OPACITY: f32 = 0.18;
/// How much of the foreground the thumb takes while dragged.
const DRAGGED_THUMB_OPACITY: f32 = 0.3;
/// A resolved conflict paints the conflict tone over this share of the width.
const RESOLVED_SHARE: f32 = 0.5;
/// How much of its tone a change's mark takes, so conflicts, at full strength, stand out.
const SOFT_MARK: f32 = 0.6;
/// The conflict-tone outline round a duplicate's mark, on each side (spec §5).
const DUPLICATE_OUTLINE: Rems = at_base(2.);

/// What a click on the strip asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Click {
    /// Make the region current and scroll to it.
    Region(RegionIx),
    /// Scroll the line into view.
    Line(usize),
}

/// The scroll top that centres a ruler click on a buffer line.
pub(crate) fn line_top(editor: &EditorState, line: usize) -> Option<Pixels> {
    let height = editor.line_height()?;
    let view = editor.input_bounds().size.height;
    let row = editor.display_map().buffer_line_to_display_row(line);
    Some(px(merge_view::ruler::centred_top(row, f32::from(height), f32::from(view))))
}

/// What the strip shows: the marks, the lines they share, the colours of their
/// [`Style::Tinted`] runs, and the pane's scroll, whose thumb is the pane's vertical
/// scrollbar.
pub(crate) struct Strip {
    pub(crate) marks: Rc<[RulerMark]>,
    pub(crate) total: usize,
    pub(crate) tints: Rc<[Hsla]>,
    pub(crate) feed: Feed,
}

impl Strip {
    /// The colour across the mark that paints over `line`: that of the last mark that holds
    /// it, since later marks paint over earlier ones.
    pub(crate) fn colour_at(&self, line: usize, tones: &Tones) -> Option<Hsla> {
        let mark = self.marks.iter().rev().find(|mark| mark.lines.contains(&line))?;
        Some(colours(mark.style, Colouring { tones, tints: &self.tints }).0)
    }
}

/// A press on the thumb, held until the button goes up.
#[derive(Debug, Clone, Copy)]
struct Grab {
    /// How far down the thumb it took hold.
    at: f32,
    /// Where in the window the button went down.
    from: Pixels,
    moved: bool,
    /// What letting go without a move asks for.
    click: Option<Click>,
}

/// The thumb's drag, kept from frame to frame.
#[derive(Clone, Default)]
pub(crate) struct Dragging(Rc<Cell<Option<Grab>>>);

/// The strip, `id`ed for tests. A left click calls `on_click` with what it asks for; a drag
/// of the thumb calls `on_scroll` with the pane's new scroll offset.
pub(crate) fn strip(
    id: &'static str,
    shown: Strip,
    dragging: Dragging,
    tones: Tones,
    foreground: Hsla,
    on_click: impl Fn(Click, &mut Window, &mut App) + 'static,
    on_scroll: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let Strip { marks, total, tints, feed } = shown;
    let on_click = Rc::new(on_click);
    let laid_out: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
    let press = {
        let (marks, feed, at, dragging, on_click) = (
            Rc::clone(&marks),
            feed.clone(),
            Rc::clone(&laid_out),
            dragging.clone(),
            Rc::clone(&on_click),
        );
        move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            let Some(bounds) = at.get() else {
                return;
            };
            let height = f32::from(bounds.size.height);
            let y = f32::from(event.position.y - bounds.origin.y);
            let least = drawn(RULER_MIN_MARK, window);
            let mark = mark_at(&marks, y, total, height, least).map(Click::Region);
            let Some(scrolled) = feed.scrolled() else {
                on_click(mark.unwrap_or(Click::Line(line_at(y, total, height))), window, cx);
                return;
            };
            let held = thumb(scrolled, height, drawn(MIN_THUMB, window));
            if held.contains(&y) {
                let at = y - held.start;
                let from = event.position.y;
                dragging.0.set(Some(Grab { at, from, moved: false, click: mark }));
                // The thumb takes its dragged tint.
                window.refresh();
            } else if let Some(mark) = mark {
                on_click(mark, window, cx);
            } else {
                on_click(Click::Line(line_at(y, total, height)), window, cx);
                // The thumb now centres on the press; a drag goes on from there.
                let at = (held.end - held.start) / 2.;
                let from = event.position.y;
                dragging.0.set(Some(Grab { at, from, moved: true, click: None }));
            }
        }
    };
    div()
        .id(id)
        .test_support()
        .flex_none()
        .w(RULER_WIDTH)
        .h_full()
        .on_mouse_down(MouseButton::Left, press)
        .child(
            canvas(
                {
                    let laid_out = Rc::clone(&laid_out);
                    move |bounds, _, _| laid_out.set(Some(bounds))
                },
                move |bounds, (), window, _| {
                    let height = f32::from(bounds.size.height);
                    let scrolled = feed.scrolled();
                    let least = drawn(MIN_THUMB, window);
                    let held = scrolled.map(|scrolled| thumb(scrolled, height, least));
                    let dragged = dragging.0.get().is_some();
                    let colouring = Colouring { tones: &tones, tints: &tints };
                    paint(window, bounds, &marks, total, held, dragged, colouring, foreground);
                    window.on_mouse_event({
                        let dragging = dragging.clone();
                        move |event: &MouseMoveEvent, _, window, cx| {
                            let Some(mut grab) = dragging.0.get() else {
                                return;
                            };
                            if event.pressed_button != Some(MouseButton::Left) {
                                // The button went up where the strip did not see it.
                                dragging.0.set(None);
                                return;
                            }
                            let Some(scrolled) = scrolled else { return };
                            grab.moved |= event.position.y != grab.from;
                            dragging.0.set(Some(grab));
                            if grab.moved {
                                let y = f32::from(event.position.y - bounds.origin.y);
                                let top = drag_offset(y - grab.at, scrolled, height, least);
                                on_scroll(top, window, cx);
                            }
                        }
                    });
                    window.on_mouse_event({
                        let (dragging, on_click) = (dragging.clone(), Rc::clone(&on_click));
                        move |event: &MouseUpEvent, _, window, cx| {
                            if event.button != MouseButton::Left {
                                return;
                            }
                            let Some(grab) = dragging.0.take() else {
                                return;
                            };
                            if let (false, Some(click)) = (grab.moved, grab.click) {
                                on_click(click, window, cx);
                            }
                            window.refresh();
                        }
                    });
                },
            )
            .size_full(),
        )
}

/// Where a mark's colours come from: the tones, and the colours of the tinted runs.
#[derive(Clone, Copy)]
struct Colouring<'a> {
    tones: &'a Tones,
    tints: &'a [Hsla],
}

/// The colours of a run of `style`: across the whole mark, and the resolution's half of a
/// resolved conflict or the inside of a duplicate's outline. A tint, soft as a change is,
/// stands in the place of its side's tone. A run with no colour in `tints` is a defect, which
/// shows in the conflict tone.
fn colours(style: Style, Colouring { tones, tints }: Colouring<'_>) -> (Hsla, Option<Hsla>) {
    let conflict = tones.mark(Tone::Conflict);
    match style {
        Style::Plain(tone) => (tones.mark(tone).opacity(SOFT_MARK), None),
        Style::Tinted(run) => {
            (tints.get(run).map_or(conflict, |tint| tint.opacity(SOFT_MARK)), None)
        }
        Style::Unresolved => (conflict, None),
        Style::Inherited => (tones.mark(Tone::Inherited), None),
        Style::Resolved(tone) | Style::Duplicate(tone) => {
            (conflict, Some(tones.mark(tone).opacity(SOFT_MARK)))
        }
    }
}

/// `length` in the pixels of `window`, as the calculations of the marks take it.
fn drawn(length: Rems, window: &Window) -> f32 {
    f32::from(length.to_pixels(window.rem_size()))
}

#[expect(clippy::too_many_arguments, reason = "the strip's parts, borrowed for one paint")]
fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    marks: &[RulerMark],
    total: usize,
    held: Option<std::ops::Range<f32>>,
    dragged: bool,
    colouring: Colouring<'_>,
    foreground: Hsla,
) {
    let height = f32::from(bounds.size.height);
    let width = bounds.size.width;
    let band = |from: f32, to: f32, left: Pixels, wide: Pixels| {
        Bounds::new(
            point(bounds.origin.x + left, bounds.origin.y + px(from)),
            size(wide, px(to - from)),
        )
    };
    for run in painted(marks, total, height, drawn(RULER_MIN_MARK, window)) {
        let (from, to) = (run.px.start, run.px.end);
        let (whole, part) = colours(run.style, colouring);
        match (run.style, part) {
            (Style::Resolved(_), Some(part)) => {
                let split = width * RESOLVED_SHARE;
                window.paint_quad(fill(band(from, to, px(0.), split), whole));
                window.paint_quad(fill(band(from, to, split, width - split), part));
            }
            (Style::Duplicate(_), Some(part)) => {
                window.paint_quad(fill(band(from, to, px(0.), width), whole));
                // A mark too short for an outline above and below shows the outline alone.
                let outline = DUPLICATE_OUTLINE.to_pixels(window.rem_size());
                let inset = f32::from(outline);
                if to - from > inset + inset {
                    let inner = band(from + inset, to - inset, outline, width - outline - outline);
                    window.paint_quad(fill(inner, part));
                }
            }
            _ => window.paint_quad(fill(band(from, to, px(0.), width), whole)),
        }
    }
    if let Some(held) = held {
        let mut tint = foreground;
        tint.a *= if dragged { DRAGGED_THUMB_OPACITY } else { THUMB_OPACITY };
        window.paint_quad(fill(band(held.start, held.end, px(0.), width), tint));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tones::Palette;

    #[test]
    fn a_change_paints_soft_and_a_conflict_at_full_strength() {
        let palette = Palette::default();
        let tones = palette.tones(false);
        let tones = Colouring { tones, tints: &[] };
        let soft = |tone| tones.tones.mark(tone).opacity(0.6);
        let conflict = tones.tones.mark(Tone::Conflict);
        assert_eq!(colours(Style::Plain(Tone::Left), tones), (soft(Tone::Left), None));
        assert_eq!(colours(Style::Unresolved, tones), (conflict, None));
        assert_eq!(colours(Style::Inherited, tones), (tones.tones.mark(Tone::Inherited), None));
        assert_eq!(
            colours(Style::Resolved(Tone::Right), tones),
            (conflict, Some(soft(Tone::Right)))
        );
        assert_eq!(
            colours(Style::Duplicate(Tone::Left), tones),
            (conflict, Some(soft(Tone::Left)))
        );
    }

    #[test]
    fn a_tinted_run_paints_its_colour_soft_as_a_change() {
        let palette = Palette::default();
        let tints = [gpui_kit::hsla(0.1, 0.5, 0.5, 1.), gpui_kit::hsla(0.6, 0.5, 0.5, 1.)];
        let colouring = Colouring { tones: palette.tones(false), tints: &tints };
        assert_eq!(colours(Style::Tinted(1), colouring), (tints[1].opacity(0.6), None));
        assert_eq!(colours(Style::Tinted(0), colouring), (tints[0].opacity(0.6), None));
    }
}
