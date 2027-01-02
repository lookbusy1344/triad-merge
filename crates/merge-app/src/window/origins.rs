//! Line origins: loading them, the origin column and the result's labels (spec §7.3).

use std::time::Duration;

use gpui_kit::{AppContext as _, Context, Window};
use merge_core::document::MergeDocument;
use merge_core::index::Line;
use merge_core::merge3::Source;
use merge_core::text::Text;
use merge_session::origin;
use merge_view::rows::{self, Row, RowIx};
use vcs::VcsError;

use crate::error_text::describe;
use crate::notice::Lasting;
use crate::origin_column::is_outside_repository;
use crate::origin_column::{Annotated, Described, OriginCell, RevisionChip, RowOrigin, Stem};
use crate::{Finish, ToggleOriginColumn, ignore_closed_view, strings};

use super::{MergeWindow, OriginLookup};

impl MergeWindow {
    /// Find and annotate the inputs off the UI thread; they show their origins when that
    /// finishes. Only a three-way merge has the base, left and right a VCS run names.
    pub(super) fn load_origins(
        lookup: OriginLookup,
        doc: &MergeDocument,
        finish: &Finish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Texts share their content, so the copy is O(1).
        let inputs = doc.inputs().clone();
        let labels = doc.labels().clone();
        let writing = finish.begin_write();
        cx.spawn_in(window, async move |this, cx| {
            let annotations = cx
                .background_spawn(async move {
                    let found = lookup.find(&inputs, &labels);
                    // Only the open of the repository can write, so the end of the request does
                    // not wait for the annotation.
                    drop(writing);
                    let found = found?;
                    let texts: Vec<&Text> = origin::merge_inputs(&inputs).map(|(_, t)| t).collect();
                    Ok::<_, VcsError>((found.annotate(&texts), found.describe()))
                })
                .await;
            ignore_closed_view(this.update(cx, |this, cx| this.loaded_origins(annotations, cx)));
        })
        .detach();
    }

    pub(super) fn loaded_origins(
        &mut self,
        found: Result<(Annotated, Described), VcsError>,
        cx: &mut Context<Self>,
    ) {
        let (annotations, described) = match found {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "cannot find the inputs' line origins; none show");
                if !is_outside_repository(&error) {
                    self.cards.stay(Lasting::Origins, strings::origins_failed(&describe(&error)));
                    cx.notify();
                }
                return;
            }
        };
        let sources = || origin::merge_inputs(self.session.document().inputs()).map(|(s, _)| s);
        let sources: Vec<Source> = sources().collect();
        let mut problems = self.origin_column.described(sources.iter().copied(), described);
        problems.extend(self.origin_column.annotated(sources, annotations));
        self.cards.stay_if_any(Lasting::Origins, &problems, strings::origins_failed);
        self.refresh_result_labels(None, cx);
        cx.notify();
    }

    /// The revision chip of `pane`'s heading: none for a pane whose input shows no commit.
    #[must_use]
    pub fn revision_chip(&self, pane: usize) -> Option<RevisionChip> {
        self.heading_text(pane)?.chip
    }

    /// The origin column of `pane` on `row`: none for a filler row, a row or pane the window
    /// lacks, or a line without an origin.
    #[must_use]
    pub fn origin_cell(&self, pane: usize, row: RowIx) -> Option<OriginCell> {
        let source = *self.panes.sources().get(pane)?;
        let cell = *self.rows.get_row(self.session.document(), row)?.cells.get(pane)?;
        self.origin_column.cell(source, cell)
    }

    /// The origin column's cells of one row, pane by pane; none while the column is hidden.
    pub(super) fn row_origins(
        &self,
        cells: &[Option<usize>],
    ) -> Option<std::vec::IntoIter<Option<RowOrigin>>> {
        self.origin_column.shown().then(|| {
            self.panes
                .sources()
                .into_iter()
                .zip(cells)
                .map(|(source, &line)| self.origin_column.row(source, line))
                .collect::<Vec<_>>()
                .into_iter()
        })
    }

    /// The line of the origin column on aligned row `row`, pane by pane, for the last of its
    /// display rows when `last`. A run that goes on after filler rows has its line on them.
    pub(super) fn row_stems(&self, row: &Row, last: bool) -> Vec<Option<Stem>> {
        let region = self.session.document().region(row.region);
        let stem = |(source, &cell): (Source, &Option<usize>)| {
            // Filler rows are after a region's lines, so the line over them is its last.
            let line = cell.or_else(|| rows::range(region, source).end.checked_sub(1))?;
            let stem = self.origin_column.stem(source, line)?;
            (cell.is_some() || !stem.ends).then_some(Stem { ends: stem.ends && last, ..stem })
        };
        self.panes.sources().into_iter().zip(&row.cells).map(stem).collect()
    }

    /// The origin of result line `line`, as its gutter shows it; none for a line without one.
    #[must_use]
    pub fn result_origin(&self, line: usize) -> Option<OriginCell> {
        let doc = self.session.document();
        let origins = self.origin_column.origins();
        let origin = origins.result_line(doc, Line::new(line))?;
        let kind = self.origin_column.kind();
        Some(self.origin_column.origin_cell(origin, origins.result_label(doc, line, kind)))
    }

    /// Give the result pane's gutter the origins of the current result after `delay`, while
    /// the column shows. Finding them visits every line, 240 ms at 1M, so it runs off the UI
    /// thread on a snapshot; a newer call cancels it. Without the column the gutter clears
    /// at once.
    pub(super) fn refresh_result_labels(
        &mut self,
        delay: Option<Duration>,
        cx: &mut Context<Self>,
    ) {
        if !self.origin_column.shown() {
            self.result_labels = None;
            self.result.update(cx, |state, cx| state.set_line_labels(None, cx));
            return;
        }
        self.result_labels = Some(cx.spawn(async move |this, cx| {
            if let Some(delay) = delay {
                cx.background_executor().timer(delay).await;
            }
            let Ok((doc, origins)) = this.update(cx, |this, _| {
                (this.session.document().snapshot(), this.origin_column.shared())
            }) else {
                return;
            };
            let runs = cx.background_spawn(async move { origins.result_runs(&doc) }).await;
            ignore_closed_view(this.update(cx, |this, cx| {
                this.result_labels = None;
                let size = this.origin_column.size(this.typography.size, cx);
                let labels = this.origin_column.run_labels(runs, size);
                this.result.update(cx, |state, cx| state.set_line_labels(labels, cx));
            }));
        }));
    }

    /// Whether the panes show the origin column: it is turned on and the origins have
    /// loaded. A window without origins draws no empty column (spec §7.3).
    #[must_use]
    pub fn origin_column(&self) -> bool {
        self.origin_column.shown()
    }

    pub(super) fn toggle_origin_column(
        &mut self,
        _: &ToggleOriginColumn,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.origin_column.toggle();
        self.refresh_result_labels(None, cx);
        cx.notify();
    }
}
