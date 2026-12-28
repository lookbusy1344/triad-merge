//! Scrolling, scroll sync, wrapping and folds of the rows.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Context, IndentAdjustment, LineFragment, Pixels, ScrollEvent, Window, point, px,
};
use merge_view::heights::Heights;
use merge_view::merge_fold::{self, MergeFold};
use merge_view::rows::{RowIx, RowMap};
use merge_view::scroll;
use merge_view::scroll::{Displayed, Geometry, ResultRows};
use merge_view::tabs;

use crate::row_wrap::Fit;
use crate::sideways;
use crate::wrap::Wrap;
use crate::{ToggleCollapseUnchanged, ToggleScrollSync, ToggleSoftWrap, ToggleWhitespace};

use super::{MergeWindow, ResultSpacers, SOFT_WRAP_MAX_LINES, result_heights, result_spacers};

impl MergeWindow {
    /// How far the rows are scrolled down.
    #[must_use]
    pub fn rows_scroll_top(&self) -> Pixels {
        self.scroll.top()
    }

    /// The height of the rows' view.
    #[must_use]
    pub fn rows_view_height(&self) -> Pixels {
        self.scroll.view_height()
    }

    /// Scroll the rows and the result each to its own lines of the region `go_to` set aside,
    /// as [`scroll::reveal_top`] places them (spec §5). Runs in prepaint,
    /// after the rows lay out and before the result does, so the rows' height is known and
    /// the result applies its top this frame. Before the result's first layout it waits a
    /// frame. Returns whether it placed the panes, which then need no sync this frame.
    pub(super) fn apply_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(reveal) = self.scroll.revealing(self.session.document().regions().len()) else {
            return false;
        };
        let region = reveal.region;
        let (line_h, result_view, result_span) = {
            let state = self.result.read(cx);
            let Some(line_h) = state.line_height() else {
                window.refresh();
                return false;
            };
            let result = ResultRows::new(self.session.document(), &self.placeholders);
            let span = result_heights(result, self.scroll.wrap(), state, &self.collapse.folds)
                .span(result.span(region));
            (line_h, state.input_bounds().size.height, span)
        };
        let first = self.rows.first_row(region).get();
        let rows_top = scroll::reveal_top(
            self.scroll.heights().span(first..first + self.rows.rows_in(region)),
            f32::from(self.typography.line_height()),
            f32::from(self.rows_view_height()),
            reveal.rows_top,
        );
        let result_top = scroll::reveal_top(
            result_span,
            f32::from(line_h),
            f32::from(result_view),
            reveal.result_top,
        );
        // The caret sits at the start of a line, so the result goes back to the left edge, as
        // the caret's own scroll would take it.
        self.result.update(cx, |state, cx| {
            state.set_scroll_offset(point(Pixels::ZERO, -px(result_top)), cx);
        });
        self.scroll.revealed(rows_top, result_top, &self.panes.sources());
        // The rows drew this frame already.
        window.refresh();
        true
    }

    /// Copy the scroll position from the pane that moved since the last sync to the other,
    /// mapped by region (spec §5). Runs in prepaint on every frame, so it sees every source
    /// of scrolling: wheel, scrollbar and caret.
    pub(super) fn sync_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.scroll.syncing() {
            return;
        }
        let state = self.result.read(cx);
        let Some(line_h) = state.line_height() else {
            return;
        };
        let geometry = Geometry {
            row_h: f32::from(self.typography.line_height()),
            rows_view: f32::from(self.rows_view_height()),
            line_h: f32::from(line_h),
            result_view: f32::from(state.input_bounds().size.height),
        };
        let result_offset = state.scroll_offset();
        let (rows, result) =
            (&self.rows, ResultRows::new(self.session.document(), &self.placeholders));
        let sources = self.panes.sources();
        let wrap = self.scroll.wrap();
        let folds = &self.collapse.folds;
        // Built only when a pane moved: a wrapped result reads every line's display rows.
        let mapped = |map: fn(&RowMap, ResultRows, Displayed, Geometry, f32) -> f32| {
            move |row_heights: &Heights, top| {
                let displayed = Displayed {
                    rows: row_heights,
                    result: &result_heights(result, wrap, state, folds),
                };
                map(rows, result, displayed, geometry, top)
            }
        };
        let synced = self.scroll.sync(
            f32::from(-result_offset.y),
            f32::from(-result_offset.x),
            mapped(scroll::rows_to_result),
            mapped(scroll::result_to_rows),
            &sources,
        );
        if synced.result_left.is_some() || synced.result_top.is_some() {
            let offset = point(
                synced.result_left.map_or(result_offset.x, |left| -px(left)),
                synced.result_top.map_or(result_offset.y, |top| -px(top)),
            );
            self.result.update(cx, |state, cx| state.set_scroll_offset(offset, cx));
        }
        if synced.rows_moved {
            // The rows drew this frame already.
            window.refresh();
        }
    }

    /// Measure the top panes' columns, wrap their rows to the widths they laid out at while
    /// soft wrap is on, and hold their sideways scroll within those widths. Runs in prepaint,
    /// after the rows lay out.
    pub(super) fn fit_rows(&mut self, window: &mut Window, cx: &App) {
        let font = gpui_kit::font(self.typography.editor_font(cx.theme()));
        self.scroll.sideways_mut().measure(&font, self.typography.size, window);
        let old = if self.scroll.wrap().wraps() {
            self.wrap_rows(font, cx)
        } else {
            self.scroll.unwrap(self.rows.row_count())
        };
        let changed = old.is_some();
        if let Some(old) = old {
            let result_top = f32::from(-self.result.read(cx).scroll_offset().y);
            self.scroll.keep_place(&old, f32::from(self.typography.line_height()), result_top);
        }
        let left = self.scroll.sideways().left();
        if self.scroll.scroll_sideways_to(left, &self.panes.sources()) || changed {
            window.refresh();
        }
    }

    /// Wrap the top panes' rows to the widths their text laid out at in the last frame.
    /// The heights before, when they changed.
    pub(super) fn wrap_rows(&mut self, font: gpui_kit::Font, cx: &App) -> Option<Heights> {
        let panes = self.panes.sources().len();
        let Some(widths) = self.scroll.sideways().views().get(..panes).map(<[Pixels]>::to_vec)
        else {
            // Not laid out yet.
            return None;
        };
        let fit = Fit {
            widths,
            panes: self.panes,
            rows: self.rows.row_count(),
            whitespace: self.whitespace.shown(),
        };
        let (doc, rows, sources) = (self.session.document(), &self.rows, self.panes.sources());
        let drawing = self.drawing();
        let cells = |row: usize| {
            let cells = rows.row(doc, RowIx::new(row)).cells;
            sources
                .iter()
                .zip(cells)
                .map(|(&source, line)| {
                    line.map(|n| {
                        tabs::expand(doc.inputs().text(source).line(n), drawing).into_text()
                    })
                })
                .collect::<Vec<_>>()
        };
        let mut wrapper = cx.text_system().line_wrapper(font, self.typography.size);
        self.scroll.fit(fit, cells, |text, width| {
            if width <= Pixels::ZERO {
                return Vec::new();
            }
            wrapper
                .wrap_line(&[LineFragment::text(text)], width, IndentAdjustment::NoIndent)
                .map(|boundary| boundary.ix)
                .collect()
        })
    }

    /// How far the top panes' text is scrolled right.
    #[must_use]
    pub fn rows_scroll_left(&self) -> Pixels {
        self.scroll.sideways().left()
    }

    /// The top panes' display rows: how many each aligned row takes.
    #[must_use]
    pub fn row_heights(&self) -> &Heights {
        self.scroll.heights()
    }

    /// Scroll the top panes' text sideways by a wheel's horizontal move, unless the move is
    /// mostly vertical, which scrolls the list, or the left edge holds it.
    pub(super) fn wheel_sideways(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = event.delta.pixel_delta(window.line_height());
        let left = self.scroll.sideways_mut().wheel(event.touch_phase, delta);
        if self.scroll.scroll_sideways_to(left, &self.panes.sources()) {
            cx.notify();
        }
    }

    /// Turn soft wrap in the result and the top panes on or off (spec §5, §6.4). Inputs past
    /// [`SOFT_WRAP_MAX_LINES`] never wrap.
    pub(super) fn toggle_soft_wrap(
        &mut self,
        _: &ToggleSoftWrap,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wrap = self.scroll.toggle_wrap();
        if wrap == Wrap::TooLong {
            tracing::info!(max_lines = SOFT_WRAP_MAX_LINES, "the inputs are too long to wrap");
            return;
        }
        self.result.update(cx, |state, cx| state.set_soft_wrap(wrap.wraps(), window, cx));
        // The top panes wrap at the next prepaint.
        cx.notify();
    }

    /// Show or hide the whitespace in every pane (spec §5). The sideways extent counts the
    /// line endings' symbols, so it counts again.
    pub(super) fn toggle_whitespace(
        &mut self,
        _: &ToggleWhitespace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.whitespace = self.whitespace.toggled();
        let shown = self.whitespace.shown();
        self.result.update(cx, |state, cx| state.set_show_whitespaces(shown, window, cx));
        let font = gpui_kit::font(self.typography.editor_font(cx.theme()));
        let in_columns =
            sideways::whitespace_fills_columns(cx.text_system(), &font, self.typography.size);
        self.scroll.sideways_mut().whitespace_toggled(in_columns);
        self.column_measure = Self::measure_columns(self.session.document(), self.drawing(), cx);
        cx.notify();
    }

    /// Collapse every unchanged region, or show them all (spec §5).
    pub(super) fn toggle_collapse_unchanged(
        &mut self,
        _: &ToggleCollapseUnchanged,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.collapse.on = !self.collapse.on;
        self.collapse.opened.clear();
        self.show_folds(cx);
        cx.notify();
    }

    /// Open the region `fold` hides lines of, in every pane.
    pub(super) fn open_fold(&mut self, fold: &MergeFold, cx: &mut Context<Self>) {
        self.collapse.opened.open(self.session.document(), fold);
        self.show_folds(cx);
        cx.notify();
    }

    /// Open the region that hides result line `line`, if one does.
    pub(super) fn open_fold_over_line(&mut self, line: usize, cx: &mut Context<Self>) {
        if let Some(fold) = merge_fold::fold_over_line(&self.collapse.folds, line).cloned() {
            self.open_fold(&fold, cx);
        }
    }

    /// Fold the regions the collapse gives: the result hides their lines behind a spacer row
    /// each, beside the placeholders, and the top panes their rows behind a fold row each.
    pub(super) fn show_folds(&mut self, cx: &mut Context<Self>) {
        let doc = self.session.document();
        let folds = self.collapse.folds(doc, &self.rows);
        let ResultSpacers { spacers, notes, placeholders } = result_spacers(
            doc,
            &self.inherited,
            self.tones(cx),
            &folds,
            cx.theme().muted_foreground,
        );
        self.placeholders = placeholders;
        self.result_notes = notes;
        let notes = self.marked_result_notes(cx);
        let hidden: Vec<_> = folds.iter().map(|fold| fold.result.clone()).collect();
        let changed = folds != self.collapse.folds;
        self.result.update(cx, |state, cx| {
            if changed {
                state.set_hidden_lines(hidden, cx);
            }
            state.set_spacer_notes(notes, cx);
        });
        crate::spacer_rows::set(&self.result, &spacers, cx);
        self.scroll.set_folds(
            folds.iter().map(|fold| fold.rows.clone()).collect(),
            f32::from(self.typography.line_height()),
        );
        self.collapse.folds = folds;
    }

    /// Turn scroll sync off or on (spec §5). Turned on, it brings the top panes to the
    /// result, down and sideways.
    pub(super) fn toggle_scroll_sync(
        &mut self,
        _: &ToggleScrollSync,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.scroll.toggle_sync();
        window.refresh();
    }
}
