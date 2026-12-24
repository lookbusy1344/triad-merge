//! The recovery journal: writing it, hashing the inputs and offering a restore (spec §6.2).

use std::path::Path;
use std::time::SystemTime;

use gpui_kit::{AppContext as _, Context, PromptButton, PromptLevel, Window};
use merge_core::boundaries::Boundaries;
use merge_core::document::{Command, MergeDocument};
use merge_core::journal::{Journal, RestoreError};
use merge_session::recovery::{FoundJournal, Locator, Recovery, prune};
use merge_session::session::Refused;
use merge_syntax::boundaries::SyntaxBoundaries;
use merge_view::cancelled::Cancelled;
use merge_view::highlight::Highlights;
use merge_view::moves;
use merge_view::rows::RowMap;

use crate::ignore_closed_view;
use crate::recovery::{JournalTasks, Journaled};
use crate::strings::prompt;

use super::{GO_AHEAD, MergeWindow, RebuildError, WindowSettings, with_rows};

impl Journaled for MergeWindow {
    type Line = Command;

    fn tasks(&mut self) -> &mut JournalTasks {
        &mut self.journal
    }

    fn journal(&mut self) -> Option<(&mut Recovery, &mut JournalTasks)> {
        Some((self.session.recovery_mut()?, &mut self.journal))
    }
}

impl MergeWindow {
    /// The recovery journal `settings` asks for, with the inputs' hashes computing.
    pub(super) fn journaling(
        doc: &MergeDocument,
        settings: &WindowSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Recovery> {
        settings.journal_dir.clone().map(|dir| {
            let name =
                settings.journal_name.clone().or_else(|| settings.output().map(Path::to_path_buf));
            let recovery = Recovery::new(dir, name).with_limit(settings.limit.for_own_files());
            Self::hash_inputs(doc, recovery.locator(), window, cx);
            recovery
        })
    }

    /// Off the UI thread, delete old journals, hash the inputs and read the journal they
    /// name; then name this session's journal and offer any restore.
    pub(super) fn hash_inputs(
        doc: &MergeDocument,
        locator: Locator,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Texts share their content, so the copy is O(1).
        let inputs = doc.inputs().clone();
        let start = doc.start();
        cx.spawn_in(window, async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    prune(locator.dir(), SystemTime::now());
                    locator.find(&inputs, &start)
                })
                .await;
            ignore_closed_view(
                this.update_in(cx, |this, window, cx| this.hashed(found, window, cx)),
            );
        })
        .detach();
    }

    pub(super) fn hashed(
        &mut self,
        found: FoundJournal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self.session.document().start();
        let saving = self.session.saving();
        let Some(recovery) = self.session.recovery_mut() else {
            // A save carries the journal and gives it back.
            self.found_due = saving.then_some(found);
            return;
        };
        // A save that hashed the inputs itself has written the journal, unless it found one to
        // offer.
        if !recovery.hashed(found.hashes, start) && !recovery.awaits_offer() {
            return;
        }
        // The status bar says when another session holds the journal.
        cx.notify();
        if !self.offer_restore(found.saved, window, cx) {
            self.write_journal(cx);
        }
    }

    /// Offer `saved`, the journal a crashed session left for these inputs. Returns whether it
    /// asked.
    pub(super) fn offer_restore(
        &mut self,
        saved: Option<Journal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(journal) = self.session.recovery_mut().and_then(|r| r.offer(saved)) else {
            return false;
        };
        let answer = window.prompt(
            PromptLevel::Info,
            &prompt::restore_session(),
            Some(&prompt::restore_detail()),
            &[PromptButton::new(prompt::restore()), PromptButton::new(prompt::start_over())],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let restore = answer.await == Ok(GO_AHEAD);
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                if restore {
                    this.restore(journal, window, cx);
                } else {
                    this.discard_journal(cx);
                }
            }));
        })
        .detach();
        true
    }

    /// Replay `journal` off the UI thread, then switch the session to it.
    pub(super) fn restore(
        &mut self,
        journal: Journal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Texts share their content and line index, so the copy is O(1).
        let inputs = self.session.document().inputs().clone();
        let labels = self.session.document().labels().clone();
        let boundaries = self.colouring.detected().map(SyntaxBoundaries::new);
        // The writes stay held while the replay runs, so a crash keeps the journal.
        cx.spawn_in(window, async move |this, cx| {
            let (journal, replayed) = cx
                .background_spawn(async move {
                    let boundaries = boundaries.as_ref().map(|b| b as &dyn Boundaries);
                    let replayed = journal.restore_bounded(inputs, labels, boundaries);
                    (journal, replayed)
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.replayed(journal, replayed, window, cx);
            }));
        })
        .detach();
    }

    /// Do the offer or the restore that came during a save, once the session takes commands
    /// again.
    pub(super) fn journal_after_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.accepts().is_err() {
            return;
        }
        if let Some(found) = self.found_due.take() {
            self.hashed(found, window, cx);
        }
        if let Some(journal) = self.restore_due.take() {
            self.restore(journal, window, cx);
        }
    }

    /// Switch the session to `replayed`, the replay of `journal`, or say why it cannot.
    pub(super) fn replayed(
        &mut self,
        journal: Journal,
        replayed: Result<MergeDocument, RestoreError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.session.accepts() {
            Ok(()) => {}
            Err(Refused::Saving) => {
                self.restore_due = Some(journal);
                return;
            }
            Err(refused) => {
                tracing::info!(%refused, "the restore came too late and is dropped");
                return;
            }
        }
        // The journal recorded its run's options, whose markers may be wider than this
        // run's limit allows.
        let restored = replayed
            .map_err(RebuildError::from)
            .and_then(|doc| Ok(merge_session::check_markers(&doc, self.limit).map(|()| doc)?))
            .and_then(|doc| with_rows(doc, self.panes));
        let (doc, rows) = match restored {
            Ok(restored) => restored,
            Err(error) => {
                tracing::warn!(%error, "cannot restore the journal");
                // A run with a higher limit can restore it.
                let kept = matches!(error, RebuildError::Markers(_));
                let detail = error.describe();
                let answer = window.prompt(
                    PromptLevel::Warning,
                    &prompt::cannot_restore(),
                    Some(&detail),
                    &[prompt::ok_button()],
                    cx,
                );
                cx.spawn(async move |_, _| {
                    // The alert's one button only closes it.
                    let _ = answer.await;
                })
                .detach();
                if kept {
                    self.journal.cancel();
                    if let Some(recovery) = self.session.recovery_mut() {
                        recovery.keep_offered();
                    }
                    cx.notify();
                } else {
                    // It would fail the same way on the next open.
                    self.discard_journal(cx);
                }
                return;
            }
        };
        self.journal.cancel();
        if let Err(refused) = self.session.restore(doc, journal) {
            tracing::warn!(%refused, "the session refused the restore");
            return;
        }
        self.show_restored(rows, window, cx);
        self.open_on_first_target(window, cx);
    }

    /// Show the session's restored document, laid out in `rows`.
    pub(super) fn show_restored(
        &mut self,
        rows: RowMap,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rows = rows;
        self.cancelled = Cancelled::find(self.session.document());
        self.move_ends = moves::move_ends(self.session.document(), &self.rows);
        self.scroll.rows_changed(self.rows.row_count());
        self.highlights = Highlights::new(self.panes);
        self.pinned = None;
        self.reload_result(window, cx);
        self.search_inputs_again(cx);
    }
}
