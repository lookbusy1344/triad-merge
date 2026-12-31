//! The save flow: Save, Save & Exit, Save Copy As, close and their alerts (spec §6.1).

use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext as _, Context, PromptButton, PromptLevel, Window};
use merge_session::SaveError;
use merge_session::ending::{self, After, Closing, Next, Undone};
use merge_session::jj_native::CommitEffect;
use merge_session::session::{CannotSave, SaveJob, Saved};

use crate::closing::{WriteTask, Writing, Written, problem_of};
use crate::notice::{FileDialogError, Work};
use crate::recovery::Journaled as _;
use crate::strings::prompt;
use crate::{ExitCode, Save, SaveAndExit, SaveCopyAs, ignore_closed_view, strings};

use super::{GO_AHEAD, MergeWindow, alert, closing_label, failed_label, undone_title};

/// What the job of a save into a commit did.
enum Previewed {
    /// It wrote, because no conflict of a descendant changes.
    Saved(Box<Written<Saved>>),
    /// It wrote nothing, because the user must first agree to the changes in the descendants.
    Asks(Box<Asks>),
}

/// A save that waits for the answer of the user.
struct Asks {
    changed: Vec<CommitEffect>,
    job: SaveJob,
    writing: Writing,
}

/// Preview `job`, and write it when it changes the conflicts of no descendant.
fn preview_or_write(mut job: SaveJob, writing: Writing) -> Previewed {
    let changed: Vec<CommitEffect> = match job.preview() {
        Some(Ok(rewrite)) => {
            rewrite.rewritten.into_iter().filter(|effect| effect.before != effect.after).collect()
        }
        Some(Err(error)) => {
            // The save meets the same refusal, or an encoding's, and reports it.
            tracing::warn!(%error, "cannot preview the save into the commit");
            Vec::new()
        }
        None => Vec::new(),
    };
    if changed.is_empty() {
        return Previewed::Saved(Box::new(write(job, writing)));
    }
    Previewed::Asks(Box::new(Asks { changed, job, writing }))
}

fn write(job: SaveJob, writing: Writing) -> Written<Saved> {
    writing.run(|| job.run(), |saved| problem_of(saved.outcome()))
}

impl MergeWindow {
    /// Write and record the output, unresolved conflicts as markers, and go on merging
    /// (spec §6.2). Without an output, ask for a path as Save Copy As does.
    pub(super) fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.saving() {
            self.send_edits(window, cx);
        }
        self.step(self.session.save_in_place_requested(), window, cx);
    }

    /// Write the output and finish: with 0 when resolved, or with 1 after the user agrees
    /// to save with conflict markers (spec §6.2).
    pub(super) fn save_and_exit(
        &mut self,
        _: &SaveAndExit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.session.saving() {
            self.send_edits(window, cx);
        }
        self.step(self.session.save_requested(), window, cx);
    }

    /// Carry out the next step of ending the session (spec §6.2).
    pub(super) fn step(&mut self, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        match next {
            Next::Stay => {}
            Next::ConfirmUnresolved { unresolved } => {
                self.confirm_unresolved(unresolved, window, cx);
            }
            Next::ConfirmClose => Self::confirm_close(window, cx),
            Next::SaveAndExit => self.save_and_exit(&SaveAndExit, window, cx),
            Next::Write(after) => self.check_descendants(after, window, cx),
            Next::Record(code, after) => self.record_again(code, after, window, cx),
            Next::SaveCopyAs => self.save_copy_as(&SaveCopyAs, window, cx),
            Next::Failed { undone, error, after } => {
                let detail = crate::error_text::describe(error.error());
                // The save wrote the journal first; a failed write tries again.
                self.write_journal(cx);
                self.save_failed(undone, after, detail, window, cx);
            }
            Next::Saved(_) => {
                let doc = self.session.document();
                self.save_note = Some(if super::selecting(doc) {
                    strings::saved_selection()
                } else {
                    strings::saved(doc.unresolved()).into()
                });
                cx.notify();
            }
            Next::SavedStale { code, after } => {
                Self::offer_update(code, after, None, window, cx);
            }
            Next::SavedLeftAlone { code, after } => self.tell_left_alone(code, after, window, cx),
            Next::SavedUnrecorded { error, .. } => {
                let error = error.error();
                tracing::warn!(%error, "the repository did not record the save");
                // The text says the output is written and why the record failed.
                self.save_note = None;
                self.cards.fail(Work::Record, crate::error_text::describe(error));
                cx.notify();
            }
            Next::Refused { error } => {
                let detail = crate::error_text::describe(&error);
                // Nothing is written and the merge goes on, so its journal does too.
                self.schedule_journal(cx);
                alert(&prompt::cannot_write(), &detail, window, cx);
            }
            Next::Finish { code, journal } => {
                // Answers already queued can each end in a Finish: only the first ends.
                if self.session.ended() {
                    return;
                }
                self.journal.cancel();
                let Some(end) = self.session.finish(journal) else {
                    return self.exit(code, window, cx);
                };
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_spawn(async move { end.run() }).await;
                    ignore_closed_view(
                        this.update_in(cx, |this, window, cx| this.exit(code, window, cx)),
                    );
                })
                .detach();
            }
        }
    }

    /// Ask before writing markers for `unresolved` conflicts.
    pub(super) fn confirm_unresolved(
        &self,
        unresolved: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Warning,
            &prompt::save_unresolved(),
            Some(&prompt::save_unresolved_detail(
                unresolved,
                self.session.document().options().semantics,
            )),
            &[prompt::save_with_conflicts(), prompt::keep_editing()].map(prompt::button),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let next = ending::unresolved_answered(answer.await == Ok(GO_AHEAD));
            ignore_closed_view(this.update_in(cx, |this, window, cx| this.step(next, window, cx)));
        })
        .detach();
    }

    /// Ask for a path, starting in OUTPUT's directory, and write a copy there.
    pub(super) fn save_copy_as(
        &mut self,
        _: &SaveCopyAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.ended() {
            return;
        }
        self.send_edits(window, cx);
        let start = self
            .session
            .output()
            .and_then(Path::parent)
            .map_or_else(PathBuf::new, Path::to_path_buf);
        let picked = cx.prompt_for_new_path(&start, None);
        cx.spawn_in(window, async move |this, cx| {
            // The platform dropped the dialog without an answer: the window is gone.
            let Ok(picked) = picked.await else {
                return;
            };
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.copy_picked(picked.map_err(FileDialogError), window, cx);
            }));
        })
        .detach();
    }

    /// Write a copy to the path that the file dialog gave. A cancel writes nothing.
    pub fn copy_picked(
        &mut self,
        picked: Result<Option<PathBuf>, FileDialogError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cards.clear(Work::FileDialog);
        match picked {
            Ok(Some(path)) => self.save_copy(&path, window, cx),
            Ok(None) => {}
            Err(error) => {
                self.cards.fail(Work::FileDialog, error.text());
            }
        }
        cx.notify();
    }

    /// Write the output to `path` as Save & Exit would, unresolved conflicts as markers,
    /// without a confirmation (`docs/DESIGN.md` §E6), off the UI thread. The window stays open;
    /// OUTPUT, the exit code and the journal are unchanged. A card shows a failure.
    pub fn save_copy(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.send_edits(window, cx);
        // A path picked as the session ended comes too late.
        let Ok((pending, unresolved)) = self.session.copy() else {
            return;
        };
        self.cards.clear(Work::Copy);
        let path = path.to_owned();
        let before = self.copying.take();
        let writing = self.finish.begin_write();
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Some(before) = before {
                before.done().await;
            }
            let written = cx
                .background_spawn(async move { writing.run(|| pending.write(&path), problem_of) })
                .await;
            ignore_closed_view(this.update(cx, |this, cx| {
                written.show(|written| this.copy_written(written, unresolved, cx));
            }));
        });
        self.copying = Some(WriteTask::new(task, cx));
    }

    pub(super) fn copy_written(
        &mut self,
        written: Result<ExitCode, SaveError>,
        unresolved: usize,
        cx: &mut Context<Self>,
    ) {
        match written {
            Ok(_) => {
                self.save_note = Some(if super::selecting(self.session.document()) {
                    strings::copy_saved_selection()
                } else {
                    strings::copy_saved(unresolved).into()
                });
            }
            Err(error) => self.cards.fail(Work::Copy, crate::error_text::describe(&error)),
        }
        cx.notify();
    }

    /// Finish with `code` once the copies being written have landed.
    pub(super) fn exit(&mut self, code: ExitCode, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.ending(code);
        let Some(copying) = self.copying.take() else {
            self.finish.call(code, cx);
            return;
        };
        let finish = self.finish.clone();
        cx.spawn_in(window, async move |_, cx| {
            copying.done().await;
            ignore_closed_view(cx.update(|_, cx| finish.call(code, cx)));
        })
        .detach();
    }

    /// Before a save into a jj commit, preview it off the UI thread, and ask first when it
    /// changes the conflicts of a descendant (spec §7.5.1). Any other save writes at once.
    /// The result stays locked while the preview runs, so the save writes what it showed.
    /// The save then goes on as `after` says. One task does the preview, the question
    /// and the write, because the window can close between them.
    pub(super) fn check_descendants(
        &mut self,
        after: After,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.save_task.is_some() {
            return;
        }
        self.cards.clear(Work::Record);
        self.journal.cancel();
        let job = match self.session.start_save(after) {
            Ok(job) => job,
            Err(CannotSave::NoOutput) => return self.fail(&prompt::no_output(), window, cx),
            Err(CannotSave::Saving | CannotSave::Ended | CannotSave::ReadOnly) => return,
        };
        if self.session.in_commit().is_none() {
            return self.save_in_background(job, window, cx);
        }
        self.set_saving(true, cx);
        let writing = self.finish.begin_write();
        let finish = self.finish.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let previewed =
                cx.background_spawn(async move { preview_or_write(job, writing) }).await;
            let saved = match previewed {
                Previewed::Saved(saved) => *saved,
                Previewed::Asks(asks) => {
                    let Asks { changed, job, writing } = *asks;
                    let question = prompt::descendants_changed(changed.len());
                    let asked = cx.update(|window, cx| {
                        Self::ask_descendants(&question, &changed, window, cx)
                    });
                    let answer = match asked {
                        Ok(answer) => finish.answered(answer).await.flatten(),
                        Err(_) => None,
                    };
                    if answer != Some(GO_AHEAD) {
                        let kept = this.update_in(cx, |this, window, cx| {
                            this.keep_editing(job, window, cx);
                        });
                        if answer.is_none() && kept.is_err() {
                            // The opener gets the reason that nothing is written.
                            writing.refuse(question);
                        }
                        return;
                    }
                    cx.background_spawn(async move { write(job, writing) }).await
                }
            };
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                saved.show(|saved| this.save_done(saved, window, cx));
            }));
        });
        self.save_task = Some(WriteTask::new(task, cx));
    }

    /// Offer to update the working copy a save written with `code` left stale, then go on as
    /// `after` says (spec §7.5.1). `failed` is why the last update failed; none before any.
    /// Not Now keeps the window open with a note.
    fn offer_update(
        code: ExitCode,
        after: After,
        failed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, detail) = match failed {
            Some(error) => (prompt::cannot_update_working_copy(), error),
            None => (prompt::working_copy_stale(), prompt::working_copy_stale_detail().to_string()),
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &[prompt::update_working_copy(), prompt::not_now()].map(prompt::button),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let update = answer.await == Ok(GO_AHEAD);
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                if update {
                    this.update_working_copy(code, after, window, cx);
                } else {
                    this.session.end_update();
                    this.lock_result(cx);
                    this.schedule_journal(cx);
                    this.journal_after_save(window, cx);
                    let unresolved = this.session.document().unresolved();
                    this.save_note = Some(strings::saved_stale(unresolved).into());
                    cx.notify();
                }
            }));
        })
        .detach();
    }

    /// Say that the save is written and git's index left alone: a status note when the merge
    /// goes on, an alert before the session ends.
    fn tell_left_alone(
        &mut self,
        code: ExitCode,
        after: After,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if after == After::Stay {
            let unresolved = self.session.document().unresolved();
            self.save_note = Some(strings::saved_left_alone(unresolved).into());
            cx.notify();
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &prompt::index_left_alone(),
            Some(&prompt::index_left_alone_detail()),
            &[prompt::ok_button()],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            // The one button only closes the alert.
            let _ = answer.await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.step(ending::left_alone_told(code, after), window, cx);
            }));
        })
        .detach();
    }

    /// Update the stale working copy off the UI thread, then go on as a save written with
    /// `code` that checked out would, or offer the update again with why it failed.
    fn update_working_copy(
        &mut self,
        code: ExitCode,
        after: After,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(commit) = self.session.in_commit().cloned() else {
            // Only a save into a commit leaves the working copy stale.
            tracing::warn!("no commit to update the working copy of");
            self.session.end_update();
            self.lock_result(cx);
            self.journal_after_save(window, cx);
            return;
        };
        let writing = self.finish.begin_write();
        cx.spawn_in(window, async move |this, cx| {
            let updated = cx
                .background_spawn(async move {
                    writing.run(|| commit.update_working_copy(), problem_of)
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                updated.show(|updated| match updated {
                    Ok(freshness) => {
                        tracing::info!(?freshness, "updated the working copy");
                        this.session.end_update();
                        this.lock_result(cx);
                        this.step(ending::working_copy_updated(code, after), window, cx);
                        this.journal_after_save(window, cx);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "cannot update the working copy");
                        let detail = crate::error_text::describe(&error);
                        Self::offer_update(code, after, Some(detail), window, cx);
                    }
                })
            }));
        })
        .detach();
    }

    /// Ask before a save that changes the conflicts of the descendants in `changed`.
    fn ask_descendants(
        question: &str,
        changed: &[CommitEffect],
        window: &mut Window,
        cx: &mut App,
    ) -> impl Future<Output = Option<usize>> + use<> {
        let answer = window.prompt(
            PromptLevel::Info,
            question,
            Some(&strings::descendant_effects(changed)),
            &[prompt::save(), prompt::keep_editing()].map(prompt::button),
            cx,
        );
        async move { answer.await.ok() }
    }

    /// Cancel the save of `job` before its write, and go on with the merge.
    fn keep_editing(&mut self, job: SaveJob, window: &mut Window, cx: &mut Context<Self>) {
        self.save_task = None;
        self.session.cancel_save(job);
        self.set_saving(false, cx);
        self.journal_returned(cx);
        self.schedule_journal(cx);
        self.journal_after_save(window, cx);
    }

    /// Record again, off the UI thread, a save whose output is written with `code`, without
    /// writing it again, then go on as `after` says.
    pub(super) fn record_again(
        &mut self,
        code: ExitCode,
        after: After,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(job) = self.session.start_record(code, after) {
            self.save_in_background(job, window, cx);
        }
    }

    /// Run `job` on a background thread with the result locked, then go on or end the
    /// session as it says, or say why it failed.
    pub(super) fn save_in_background(
        &mut self,
        job: SaveJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_saving(true, cx);
        if let Some(watch) = &mut self.output_watch {
            watch.saving();
        }
        let writing = self.finish.begin_write();
        let task = cx.spawn_in(window, async move |this, cx| {
            let saved = cx.background_spawn(async move { write(job, writing) }).await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                saved.show(|saved| this.save_done(saved, window, cx));
            }));
        });
        self.save_task = Some(WriteTask::new(task, cx));
    }

    /// Take the outcome of a save, then go on or end the session as it says.
    fn save_done(&mut self, saved: Saved, window: &mut Window, cx: &mut Context<Self>) {
        self.save_task = None;
        let next = self.session.saved(saved);
        self.journal_returned(cx);
        self.lock_result(cx);
        // The session goes on: OUTPUT may hold the save's write now.
        if !matches!(next, Next::Finish { .. }) {
            self.stamp_output(window, cx);
        }
        self.step(next, window, cx);
        self.journal_after_save(window, cx);
    }

    /// Lock the result while a save writes it, and unlock it after.
    pub(super) fn set_saving(&self, saving: bool, cx: &mut Context<Self>) {
        let locked = saving || self.asking_output;
        self.result.update(cx, |state, cx| state.set_readonly(locked, cx));
    }

    /// Lock the result while a save runs or the question about OUTPUT is open.
    pub(super) fn lock_result(&self, cx: &mut Context<Self>) {
        self.set_saving(self.session.saving(), cx);
    }

    /// Say why a save failed, and offer the answers `undone` allows: try again, which goes
    /// on as `after` says, save a copy, keep editing, or quit with 3 (spec §6.2). The window
    /// stays open until the user saves or quits; the journal holds the work meanwhile.
    pub(super) fn save_failed(
        &self,
        undone: Undone,
        after: After,
        detail: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::error!(detail, "cannot save");
        self.finish.problem_shown(&detail);
        let answers = undone.answers();
        let labels: Vec<PromptButton> =
            answers.iter().map(|&answer| prompt::button(failed_label(answer))).collect();
        let answer =
            window.prompt(PromptLevel::Critical, &undone_title(undone), Some(&detail), &labels, cx);
        let handle = window.window_handle();
        let finish = self.finish.clone();
        cx.spawn(async move |this, cx| {
            let answer = answer.await.ok().and_then(|answer| answers.get(answer).copied());
            let untold = finish.problem_answered(&detail);
            let next = ending::failure_answered(answer, undone, after);
            // Quit, or an alert that closed with its window, ends the session; so does a
            // window gone before the answer could reach it.
            let handled = !matches!(next, Next::Finish { .. })
                && handle
                    .update(cx, |_, window, cx| {
                        this.update(cx, |this, cx| this.step(next, window, cx))
                    })
                    .is_ok_and(|updated| updated.is_ok());
            if !handled {
                cx.update(|cx| {
                    if untold {
                        finish.problem(&detail);
                    }
                    finish.call(ExitCode::Error, cx);
                });
            }
        })
        .detach();
    }

    /// Report an error on stderr and in an alert, then finish with 3.
    pub(super) fn fail(&self, detail: &str, window: &mut Window, cx: &mut Context<Self>) {
        tracing::error!(detail, "cannot save");
        self.finish.problem(detail);
        let answer = window.prompt(
            PromptLevel::Critical,
            &prompt::cannot_write(),
            Some(detail),
            &[prompt::button(prompt::quit())],
            cx,
        );
        let finish = self.finish.clone();
        cx.spawn(async move |_, cx| {
            // Quit, or the alert closing with the window, finishes alike.
            let _ = answer.await;
            cx.update(|cx| finish.call(ExitCode::Error, cx));
        })
        .detach();
    }

    /// Close the window (spec §6.2). With nothing changed since the last Save, finish at
    /// once: with that Save's code, or with 2 before any. After a change, ask: Save & Exit,
    /// Discard (finish as before, writing nothing) or Keep Editing.
    pub(crate) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.saving() {
            self.send_edits(window, cx);
        }
        self.step(self.session.close_requested(), window, cx);
    }

    /// Ask whether to save, discard or keep editing.
    pub(super) fn confirm_close(window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(
            PromptLevel::Warning,
            &prompt::save_changes(),
            Some(&prompt::discard_detail()),
            &Closing::ALL.map(|answer| prompt::button(closing_label(answer))),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.ok().and_then(|answer| Closing::ALL.get(answer).copied());
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                let next = this.session.close_answered(choice);
                this.step(next, window, cx);
            }));
        })
        .detach();
    }
}
