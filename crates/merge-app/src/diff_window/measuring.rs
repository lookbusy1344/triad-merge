//! The `diff-recompute` measurement that `TRIAD_MEASURE` drives (DESIGN.md §A6.7).

use std::time::Instant;

use gpui_kit::{Context, EntityInputHandler as _, Window};
use merge_view::diff::middle_change;

use crate::measure::{Measure, Measurement, Report};
use crate::{ExitCode, strings};

use super::{DiffWindow, SIDES};

/// Frames drawn before the run counts intervals: the first lays out the panes, the second
/// fills the glyph atlas and builds the GPU pipelines (DESIGN.md §A6.7).
const WARM_UP_FRAMES: usize = 2;
/// The character each keystroke types.
const TYPED: &str = "x";

/// A measured run of the diff window and its state between frames.
pub(super) struct Measuring {
    measurement: Measurement,
    /// Frames still to draw before the run counts them.
    warm_up: usize,
    /// Whether a keystroke waits for its recompute to land.
    typed: bool,
}

impl Measuring {
    pub(super) fn new(measure: Option<Measure>) -> Self {
        Self { measurement: Measurement::new(measure), warm_up: WARM_UP_FRAMES, typed: false }
    }
}

impl DiffWindow {
    /// What a measured run reported, once it has ended.
    #[must_use]
    pub fn measured(&self) -> Option<&Report> {
        self.measuring.measurement.report()
    }

    /// Take one step of a measured run: after the warm-up frames, type one character
    /// each time the last one's recompute has landed. Once the frame after the last landing
    /// draws, report and finish with 2, writing nothing.
    pub(super) fn drive_measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.measuring.measurement.running().is_none() {
            return;
        }
        window.request_animation_frame();
        if self.measuring.warm_up > 0 {
            self.measuring.warm_up -= 1;
            return;
        }
        if let Some(report) = self.measuring.measurement.frame(Instant::now()) {
            for line in report.to_string().lines() {
                eprintln!("{}: {line}", strings::MEASURE);
            }
            self.finish.call(ExitCode::Cancelled, cx);
            return;
        }
        if !self.measuring.typed {
            self.measure_keystroke(window, cx);
        }
    }

    /// Type one character into the first side that takes edits, at the middle change on
    /// the first keystroke. With both sides read-only, end the run without a report.
    fn measure_keystroke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = SIDES.into_iter().find(|&side| !self.pane(side).read_only) else {
            eprintln!("{}: both sides are read-only; measuring nothing", strings::MEASURE);
            self.measuring.measurement = Measurement::new(None);
            self.finish.call(ExitCode::Cancelled, cx);
            return;
        };
        let first = self.measuring.measurement.running().is_some_and(|run| run.actions() == 0);
        if first && let Some(region) = middle_change(self.session.document()) {
            self.go_to(region, side, window, cx);
        }
        self.pane(side).editor.update(cx, |state, cx| {
            state.replace_text_in_range(None, TYPED, window, cx);
        });
        // Now, so the recompute starts from this keystroke's text.
        self.send_edits(side, window, cx);
        self.measuring.typed = true;
    }

    /// Note a recompute that installed for the waiting keystroke's text, its work on the UI
    /// thread begun at `began`.
    pub(super) fn measure_landing(&mut self, began: Instant) {
        if !self.measuring.typed {
            return;
        }
        if let Some(run) = self.measuring.measurement.running_mut() {
            run.worked(began.elapsed());
        }
        self.measuring.typed = false;
    }
}
