//! The tasks that write the session's recovery journal, [`merge_session::recovery::Recovery`],
//! which [`merge_session::session::Session`] holds.

use std::io;

use gpui_kit::{AppContext as _, Context, Task};
use merge_session::recovery::{Line, Recovery, WriteMode, Written};

use crate::ignore_closed_view;
use crate::window::JOURNAL_DEBOUNCE;

/// A view whose session keeps a recovery journal, written on background threads.
pub(crate) trait Journaled: Sized + 'static {
    /// What the journal holds a line of.
    type Line: Line + Send + Sync + 'static;

    fn tasks(&mut self) -> &mut JournalTasks;

    /// The journal and the tasks that write it; none without a journal, or while a save
    /// carries it.
    fn journal(&mut self) -> Option<(&mut Recovery<Self::Line>, &mut JournalTasks)>;

    /// The journal ended because it grew past its limit: show that.
    fn journal_full(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// Write the journal once commands pause for [`JOURNAL_DEBOUNCE`].
    fn schedule_journal(&mut self, cx: &mut Context<Self>) {
        if self.journal().is_none() {
            return;
        }
        // Replacing the task drops the one waiting, which cancels it.
        self.tasks().waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(JOURNAL_DEBOUNCE).await;
            ignore_closed_view(this.update(cx, Self::write_journal));
        }));
    }

    /// Start the next write on a background thread. While one runs, it starts the next when
    /// it ends.
    fn write_journal(&mut self, cx: &mut Context<Self>) {
        self.tasks().waiting = None;
        if self.tasks().running.is_some() {
            return;
        }
        let Some((write, upto)) = self.journal().and_then(|(journal, _)| journal.next_write())
        else {
            return;
        };
        self.tasks().running = Some(cx.spawn(async move |this, cx| {
            let mode = write.mode;
            let result = cx.background_spawn(async move { write.run() }).await;
            ignore_closed_view(
                this.update(cx, |this, cx| this.journal_written(mode, upto, result, cx)),
            );
        }));
    }

    /// Take the result of a write that leaves the file with `upto` commands.
    fn journal_written(
        &mut self,
        mode: WriteMode,
        upto: usize,
        result: io::Result<Written>,
        cx: &mut Context<Self>,
    ) {
        let full = matches!(result, Ok(Written::Full));
        if let Some((journal, tasks)) = self.journal()
            && tasks.written(journal, mode, upto, result)
        {
            self.write_journal(cx);
        }
        if full {
            self.journal_full(cx);
        }
    }

    /// Delete the journal's file on a background thread; then commands made since start a
    /// new one. While a save carries the journal, wait for [`Journaled::journal_returned`].
    fn discard_journal(&mut self, cx: &mut Context<Self>) {
        self.tasks().cancel();
        if self.journal().is_none() {
            self.tasks().discard_due = true;
            return;
        }
        let Some(removal) = self.journal().and_then(|(journal, _)| journal.discard()) else {
            self.write_journal(cx);
            return;
        };
        self.tasks().running = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { removal.run() }).await;
            ignore_closed_view(this.update(cx, |this, cx| this.journal_removed(result, cx)));
        }));
    }

    /// A save gave the journal back: do the discard that came while it ran.
    fn journal_returned(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.tasks().discard_due) {
            self.discard_journal(cx);
        }
    }

    /// Take the result of the journal's removal.
    fn journal_removed(&mut self, result: io::Result<Written>, cx: &mut Context<Self>) {
        if let Some((journal, tasks)) = self.journal()
            && tasks.removed(journal, result)
        {
            self.write_journal(cx);
        }
    }
}

/// The tasks that write a journal.
#[derive(Default)]
pub(crate) struct JournalTasks {
    /// The write waiting for a pause. Replacing it cancels it.
    pub(crate) waiting: Option<Task<()>>,
    /// The write or removal running on a background thread. One runs at a time.
    pub(crate) running: Option<Task<()>>,
    /// A discard came while a save carried the journal.
    discard_due: bool,
}

impl JournalTasks {
    /// Take the result of the running write into `journal`. Returns whether to start the
    /// next write now; a write waiting for a pause starts it itself.
    pub(crate) fn written<C: Line>(
        &mut self,
        journal: &mut Recovery<C>,
        mode: WriteMode,
        upto: usize,
        result: io::Result<Written>,
    ) -> bool {
        self.running = None;
        journal.written(mode, upto, result) && self.waiting.is_none()
    }

    /// Take the result of the running removal into `journal`. Returns whether to start the
    /// next write now, as [`JournalTasks::written`] does.
    pub(crate) fn removed<C: Line>(
        &mut self,
        journal: &mut Recovery<C>,
        result: io::Result<Written>,
    ) -> bool {
        self.running = None;
        journal.removed(result) && self.waiting.is_none()
    }

    /// Drop the tasks, which cancels them. A write already on its background thread runs
    /// to its end; the journal's gate waits for it. Call before the journal is flushed,
    /// discarded or restored.
    pub(crate) fn cancel(&mut self) {
        self.waiting = None;
        self.running = None;
    }
}

#[cfg(test)]
mod tests {
    use merge_core::document::{Command, Labels, MergeDocument, MergeOptions};
    use merge_core::index::RegionIx;
    use merge_core::journal::input_hashes;
    use merge_core::testing::three;

    use super::*;

    fn ready(dir: &std::path::Path) -> Recovery {
        let mut journal = Recovery::new(dir.to_owned(), None);
        journal.record(Command::Clear { region: RegionIx::new(0) });
        let inputs = three("b\n", "l\n", "r\n");
        let hashes = input_hashes(&inputs);
        let start = MergeDocument::new(inputs, MergeOptions::default(), Labels::none())
            .expect("no labels")
            .start();
        journal.hashed(hashes, start);
        journal
    }

    #[test]
    fn a_write_waiting_for_a_pause_starts_the_next_itself() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut journal = ready(dir.path());
        let mut tasks = JournalTasks {
            waiting: Some(Task::ready(())),
            running: None,
            ..JournalTasks::default()
        };
        assert!(!tasks.written(&mut journal, WriteMode::Whole, 1, Ok(Written::Done)));
        assert!(journal.next_write().is_none());
    }

    #[test]
    fn without_a_waiting_write_a_lagging_file_starts_the_next_now() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut journal = ready(dir.path());
        journal.record(Command::Clear { region: RegionIx::new(1) });
        let mut tasks = JournalTasks {
            waiting: None,
            running: Some(Task::ready(())),
            ..JournalTasks::default()
        };
        assert!(tasks.written(&mut journal, WriteMode::Whole, 1, Ok(Written::Done)));
        assert!(tasks.running.is_none());
    }

    #[test]
    fn a_removal_starts_the_next_write_unless_one_waits_for_a_pause() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut journal = ready(dir.path());
        let removal = journal.discard().expect("a named journal");
        let mut tasks = JournalTasks {
            waiting: None,
            running: Some(Task::ready(())),
            ..JournalTasks::default()
        };
        assert!(tasks.removed(&mut journal, removal.run()));
        assert!(tasks.running.is_none());
        let removal = journal.discard().expect("a named journal");
        let mut tasks = JournalTasks {
            waiting: Some(Task::ready(())),
            running: None,
            ..JournalTasks::default()
        };
        assert!(!tasks.removed(&mut journal, removal.run()));
        assert!(journal.next_write().is_some(), "the waiting write carries it");
    }

    #[test]
    fn cancel_drops_both_tasks() {
        let mut tasks = JournalTasks {
            waiting: Some(Task::ready(())),
            running: Some(Task::ready(())),
            ..JournalTasks::default()
        };
        tasks.cancel();
        assert!(tasks.waiting.is_none() && tasks.running.is_none());
    }
}
