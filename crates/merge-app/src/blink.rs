//! The blink after a step: a jump to a region or a difference, or a step through search
//! matches (spec §5, §6.3). [`Flash`] runs the blink of every window; its state is
//! [`merge_view::blink::Blink`]. [`SearchSteps`] tells a step through an editor's matches from
//! a new search.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::input::SearchSession;
use gpui_kit::component::input::{
    RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
};
use gpui_kit::{App, Context, Hsla, Pixels, Task, px, transparent_black};
use merge_view::blink::{AtRest, Blink, STEPS};

use crate::ignore_closed_view;

/// How long each step of a blink lasts: 500 ms for the blink.
pub(crate) const STEP: Duration = Duration::from_millis(100);
/// The width of a jump's frame around the current region.
pub(crate) const BORDER: Pixels = px(1.);

/// A blink of a target `T` and the timers that step it.
pub(crate) struct Flash<T> {
    blink: Blink<T>,
    /// One timer per step after the first; replacing them cancels a running blink.
    timers: Vec<Task<()>>,
}

impl<T> Default for Flash<T> {
    fn default() -> Self {
        Self { blink: Blink::default(), timers: Vec::new() }
    }
}

impl<T: Copy + 'static> Flash<T> {
    /// Blink `target` in `view`, in place of any running blink. `flash` finds this flash in
    /// the view, and `repaint` paints the view's targets: now, at step 0, and as each timer
    /// fires, step `n` `n * STEP` in. The last timer ends the blink.
    pub(crate) fn start<V: 'static>(
        view: &mut V,
        target: T,
        flash: fn(&mut V) -> &mut Self,
        repaint: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) {
        let timers = (1..=STEPS)
            .map(|step| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(STEP * step).await;
                    ignore_closed_view(this.update(cx, |this, cx| {
                        flash(this).blink.step((step < STEPS).then_some(step));
                        repaint(this, cx);
                    }));
                })
            })
            .collect();
        let this = flash(view);
        this.blink.start(target);
        this.timers = timers;
        repaint(view, cx);
    }

    #[must_use]
    pub(crate) fn running(&self) -> bool {
        self.blink.running()
    }

    /// Whether the target shows now, for a target that shows `at_rest`.
    #[must_use]
    pub(crate) fn shows(&self, at_rest: AtRest) -> bool {
        self.blink.shows(at_rest)
    }

    /// The target of the running blink while it shows, for a target hidden at rest.
    #[must_use]
    pub(crate) fn lit(&self) -> Option<T> {
        self.blink.target().filter(|_| self.blink.shows(AtRest::Hidden))
    }
}

/// The frame a jump blinks around a region's lines.
pub(crate) fn region_frame(bytes: Range<usize>, colour: Hsla) -> RangeDecoration {
    RangeDecoration::new(bytes)
        .with_style(RangeDecorationStyle::FullLine)
        .with_color(transparent_black())
        .with_border(colour)
        .with_border_width(BORDER)
}

/// The result's mark on the current region: the frame, and a strip at the editor's left
/// edge, as the top panes mark the region's rows.
pub(crate) fn result_region_mark(bytes: Range<usize>, colour: Hsla) -> RangeDecoration {
    region_frame(bytes, colour).with_edge(colour)
}

/// A bar at an editor's left edge beside `bytes`' lines, with no fill or frame.
pub(crate) fn edge_bar(bytes: Range<usize>, colour: Hsla) -> RangeDecoration {
    RangeDecoration::new(bytes)
        .with_style(RangeDecorationStyle::FullLine)
        .with_color(transparent_black())
        .with_edge(colour)
}

/// An editor's edge bar beside one range, the current region's. It sets the editor's
/// decorations only when the range or its colour changes, since it follows every redraw.
pub(crate) struct EdgeBar {
    collection: RangeDecorationCollection,
    shown: Option<(Range<usize>, Hsla)>,
}

impl EdgeBar {
    pub(crate) fn new(collection: RangeDecorationCollection) -> Self {
        Self { collection, shown: None }
    }

    /// Show the bar beside `bytes` in `colour`, or none. An empty range shows none.
    pub(crate) fn show(&mut self, bytes: Option<Range<usize>>, colour: Hsla, cx: &mut App) {
        let wanted = bytes.filter(|bytes| !bytes.is_empty()).map(|bytes| (bytes, colour));
        if wanted != self.shown {
            let bars = wanted.iter().map(|(bytes, colour)| edge_bar(bytes.clone(), *colour));
            self.collection.set(bars.collect(), cx);
            self.shown = wanted;
        }
    }

    /// The byte ranges beside which the editor draws the bar.
    pub(crate) fn ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.collection.get_ranges(cx)
    }
}

/// The fill a search step blinks over the match it reached in an editor, as an input pane
/// fills its current match in that colour. The editor paints it under its translucent
/// search fill, so it shows through.
pub(crate) fn match_flash(bytes: Range<usize>, colour: Hsla) -> RangeDecoration {
    RangeDecoration::new(bytes).with_style(RangeDecorationStyle::Fill).with_color(colour)
}

/// An editor's search matches, shared with its matcher until it finds them again.
type Matches = Rc<Vec<Range<usize>>>;

/// Tells the steps an editor's search takes from the rest of its changes. A step moves the
/// current match over the same matches; typing a query or editing the text finds the matches
/// again, which is no step.
#[derive(Default)]
pub(crate) struct SearchSteps {
    /// The matches last seen, shared with the matcher until it finds them again, and the
    /// current one among them.
    seen: Option<(Matches, Option<usize>)>,
}

impl SearchSteps {
    /// The match `session` stepped to since the last call, if it stepped.
    pub(crate) fn stepped(&mut self, session: &SearchSession) -> Option<Range<usize>> {
        if !session.is_active() {
            self.seen = None;
            return None;
        }
        let matches = session.matcher.matched_ranges();
        let current = session.matcher.current();
        let stepped = self
            .seen
            .as_ref()
            .is_some_and(|(seen, was)| Rc::ptr_eq(seen, &matches) && *was != current);
        let reached = current.filter(|_| stepped).and_then(|ix| matches.get(ix).cloned());
        self.seen = Some((matches, current));
        reached
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::hsla;

    #[test]
    fn a_match_blinks_as_a_fill_of_its_bytes_in_the_given_colour() {
        let lime = hsla(0.25, 0.85, 0.4, 1.);
        let flash = match_flash(2..5, lime);
        assert_eq!(flash.range(), &(2..5));
        assert_eq!(flash.style(), RangeDecorationStyle::Fill);
        assert_eq!(flash.color(), Some(lime));
    }

    #[test]
    fn the_current_region_frame_is_one_pixel_of_its_colour() {
        // Spec §5: a 1 px frame, so it reads as an outline beside the blocks' own borders.
        let lime = hsla(0.25, 0.85, 0.4, 1.);
        let frame = region_frame(2..5, lime);
        assert_eq!(frame.style(), RangeDecorationStyle::FullLine);
        assert_eq!(frame.border_width(), px(1.));
    }

    #[test]
    fn an_edge_bar_draws_neither_fill_nor_frame() {
        let lime = hsla(0.25, 0.85, 0.4, 1.);
        let bar = edge_bar(2..5, lime);
        assert_eq!(bar.range(), &(2..5));
        assert_eq!(bar.edge(), Some(lime));
        assert_eq!(bar.color(), Some(transparent_black()));
        assert_eq!(bar.border(), None);
    }

    #[test]
    fn the_results_current_region_takes_the_top_panes_edge_strip_beside_its_frame() {
        // Spec §5: the result marks the current region as the top panes do, with a strip at
        // its left edge, and keeps the frame around the region's lines.
        let lime = hsla(0.25, 0.85, 0.4, 1.);
        let mark = result_region_mark(2..5, lime);
        assert_eq!(mark.range(), &(2..5));
        assert_eq!(mark.edge(), Some(lime));
        assert_eq!(mark.style(), RangeDecorationStyle::FullLine);
        assert_eq!(mark.border(), Some(lime));
        assert_eq!(mark.border_width(), px(1.));
    }
}
