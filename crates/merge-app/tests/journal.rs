//! Headless tests of the recovery journal (spec §6.2; DESIGN.md §A6.4).

use crate::common;
use merge_core::index::RegionIx;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Finished, act, crash, open_with, press, set_caret, wait};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::window::{JOURNAL_DEBOUNCE, JOURNAL_OFF_ID};
use merge_app::{ExitCode, MergeWindow, WindowSettings};
use merge_core::diff::{DiffOptions, Whitespace};
use merge_core::document::{Command, Labels, MergeDocument, MergeOptions, Resolution};
use merge_core::journal::{JOURNAL_VERSION, Journal};
use merge_core::merge3::{Inputs, Source};
use merge_core::testing::three;
use tempfile::TempDir;

const RESTORE: &str = "Restore";
const START_OVER: &str = "Start Over";
const RESTORE_SESSION: &str = "Restore the previous session?";
const DISCARD: &str = "Discard";
const SAVE_AND_EXIT: &str = "Save & Exit";
const OK: &str = "OK";
const SAVE_WITH_CONFLICTS: &str = "Save with Conflicts";
const JUST_BEFORE: Duration = Duration::from_millis(499);
const ONE_MS: Duration = Duration::from_millis(1);

fn inputs() -> Inputs {
    three("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n")
}

/// One conflict, region 1.
fn conflict(options: MergeOptions) -> MergeDocument {
    MergeDocument::new(inputs(), options, Labels::none()).expect("no labels")
}

struct Session {
    dir: TempDir,
}

impl Session {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().expect("tempdir") }
    }

    fn output(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    fn settings(&self) -> WindowSettings {
        WindowSettings {
            destination: Some(merge_session::resolve::Destination::file_at(self.output())),
            journal_dir: Some(self.dir.path().join("journal")),
            ..WindowSettings::default()
        }
    }

    fn journal_path(&self) -> PathBuf {
        self.journal_path_for(&self.output())
    }

    fn journal_path_for(&self, output: &Path) -> PathBuf {
        self.dir
            .path()
            .join("journal")
            .join(Journal::new(&conflict(MergeOptions::default())).file_name(Some(output)))
    }

    fn journal(&self) -> Option<Journal> {
        self.journal_for(&self.output())
    }

    fn journal_for(&self, output: &Path) -> Option<Journal> {
        let bytes = std::fs::read(self.journal_path_for(output)).ok()?;
        Some(Journal::parse(&bytes).expect("the journal parses"))
    }

    /// Open a window and let it hash its inputs, which offers any restore.
    fn open(
        &self,
        cx: &mut TestAppContext,
        doc: MergeDocument,
    ) -> (AnyWindowHandle, Entity<MergeWindow>, Finished) {
        let opened = open_with(cx, doc, &self.settings());
        cx.run_until_parked();
        opened
    }
}

/// Pick right in the conflict, then type at the start: two commands.
fn work(cx: &mut TestAppContext, window: AnyWindowHandle, view: &Entity<MergeWindow>) {
    press(cx, window, "secondary-alt-down");
    press(cx, window, "secondary-3");
    set_caret(cx, view, 0);
    act(cx, window, |window, cx| window.input("x", cx));
}

fn output(cx: &mut TestAppContext, view: &Entity<MergeWindow>) -> (String, String) {
    cx.read(|cx| {
        let view = view.read(cx);
        (view.document().text(), view.result_editor().read(cx).text().to_string())
    })
}

#[gpui_kit::test]
fn the_journal_waits_for_a_pause(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, _view, _) = session.open(cx, conflict(MergeOptions::default()));
    press(cx, window, "secondary-alt-down");
    press(cx, window, "secondary-3");
    wait(cx, JUST_BEFORE);
    assert_eq!(session.journal(), None, "not before 500 ms");
    // A second command restarts the wait.
    press(cx, window, "secondary-1");
    wait(cx, JUST_BEFORE);
    assert_eq!(session.journal(), None, "500 ms from the last command");
    wait(cx, ONE_MS);
    let journal = session.journal().expect("written after the pause");
    assert_eq!(journal.commands().len(), 2);
}

/// The commands of `--commands` go into the journal as the user's own do (spec §6.1, §6.2).
#[gpui_kit::test]
fn proposed_commands_go_into_the_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let pick = Command::Pick { region: RegionIx::new(1), sources: vec![Source::Side(1)] };
    let settings = WindowSettings { proposed: vec![pick.clone()], ..session.settings() };
    let _opened = open_with(cx, conflict(MergeOptions::default()), &settings);
    wait(cx, JOURNAL_DEBOUNCE);
    let journal = session.journal().expect("written after the pause");
    assert_eq!(journal.commands(), [pick]);
}

#[gpui_kit::test]
fn a_session_restores_after_a_crash(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    let expected = output(cx, &view);
    assert_eq!(expected.0, "xa\nR\nc\n");
    crash(cx, window, view);
    // The first window never finishes: a crash. The same inputs open again.
    let (again, after, _) = session.open(cx, conflict(MergeOptions::default()));
    assert!(cx.has_pending_prompt(), "a restore is offered");
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    assert_eq!(output(cx, &after), expected);
    let resolution = cx.read(|cx| after.read(cx).document().resolutions()[1].clone());
    assert_eq!(resolution, Resolution::Pick(vec![Source::Side(1)]));
    // Later commands add to the restored journal, so a second crash loses nothing.
    press(cx, again, "secondary-alt-down");
    press(cx, again, "secondary-1");
    wait(cx, JOURNAL_DEBOUNCE);
    let journal = session.journal().expect("written");
    assert_eq!(journal.commands().len(), 3);
}

#[gpui_kit::test]
fn the_restore_is_offered_once_the_inputs_are_hashed(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    crash(cx, window, view);
    // The inputs hash off the UI thread, so the window shows before the offer.
    let _ = open_with(cx, conflict(MergeOptions::default()), &session.settings());
    assert!(!cx.has_pending_prompt(), "not before the inputs are hashed");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "a restore is offered");
}

#[gpui_kit::test]
fn commands_before_the_inputs_are_hashed_are_journalled(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = open_with(cx, conflict(MergeOptions::default()), &session.settings());
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    let journal = session.journal().expect("written after the pause");
    assert_eq!(journal.commands().len(), 2);
}

#[gpui_kit::test]
fn ending_before_the_inputs_are_hashed_still_keeps_the_latest_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let output = session.dir.path().join("no-such-dir").join("out");
    let settings = WindowSettings {
        destination: Some(merge_session::resolve::Destination::file_at(output.clone())),
        ..session.settings()
    };
    let (window, view, _) = open_with(cx, conflict(MergeOptions::default()), &settings);
    work(cx, window, &view);
    // The save fails. Its job writes the journal first, hashing the inputs itself.
    press(cx, window, "secondary-q");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "the save failed");
    let journal = session.journal_for(&output).expect("written before the alert");
    assert_eq!(journal.commands().len(), 2);
}

#[gpui_kit::test]
fn start_over_discards_the_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    crash(cx, window, view);
    let (_, after, _) = session.open(cx, conflict(MergeOptions::default()));
    cx.simulate_prompt_answer(START_OVER);
    cx.run_until_parked();
    assert_eq!(session.journal(), None);
    let (core, editor) = output(cx, &after);
    assert_eq!(core, "a\nL\nR\nc\n");
    assert_eq!(editor, core);
}

#[gpui_kit::test]
fn commands_while_the_offer_is_open_keep_the_crashed_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    crash(cx, window, view);
    let (again, after, _) = session.open(cx, conflict(MergeOptions::default()));
    assert!(cx.has_pending_prompt(), "a restore is offered");
    set_caret(cx, &after, 0);
    act(cx, again, |window, cx| window.input("y", cx));
    wait(cx, JOURNAL_DEBOUNCE);
    let kept = session.journal().expect("the crashed journal");
    assert_eq!(kept.commands().len(), 2, "a crash now still finds the first session");
}

/// A window whose save fails, open on the journal of a crashed session with one command. The
/// offer of its restore is open, and the window has resolved its conflict with two commands.
struct Offered {
    session: Session,
    output: PathBuf,
    window: AnyWindowHandle,
    view: Entity<MergeWindow>,
}

impl Offered {
    fn new(cx: &mut TestAppContext) -> Self {
        let offered = Self::before_the_offer(cx);
        cx.run_until_parked();
        assert!(cx.has_pending_prompt(), "a restore is offered");
        work(cx, offered.window, &offered.view);
        offered
    }

    /// The window as it shows, before its inputs are hashed and the restore is offered.
    fn before_the_offer(cx: &mut TestAppContext) -> Self {
        let session = Session::new();
        let output = session.dir.path().join("no-such-dir").join("out");
        let settings = WindowSettings {
            destination: Some(merge_session::resolve::Destination::file_at(output.clone())),
            ..session.settings()
        };
        let (window, view, _) = open_with(cx, conflict(MergeOptions::default()), &settings);
        cx.run_until_parked();
        set_caret(cx, &view, 0);
        act(cx, window, |window, cx| window.input("crashed", cx));
        wait(cx, JOURNAL_DEBOUNCE);
        crash(cx, window, view);
        let (window, view, _) = open_with(cx, conflict(MergeOptions::default()), &settings);
        Self { session, output, window, view }
    }

    /// Make a save that fails before the inputs are hashed, then give `answer` to the offer.
    fn save_before_the_offer(cx: &mut TestAppContext, answer: &str) -> Self {
        let offered = Self::before_the_offer(cx);
        work(cx, offered.window, &offered.view);
        press(cx, offered.window, "secondary-q");
        cx.run_until_parked();
        assert_eq!(offered.journalled(), 1, "a crash now still finds the first session");
        let mut offers = 0;
        // The alert of the save and the offer come in either order.
        while let Some((message, _)) = cx.pending_prompt() {
            let is_offer = message == RESTORE_SESSION;
            offers += usize::from(is_offer);
            cx.simulate_prompt_answer(if is_offer { answer } else { "Keep Editing" });
            cx.run_until_parked();
        }
        assert_eq!(offers, 1);
        offered
    }

    fn journalled(&self) -> usize {
        self.session.journal_for(&self.output).expect("a journal").commands().len()
    }

    /// Give `answer` to the offer once a save runs. The save then fails.
    fn answer_during_a_save(&self, cx: &mut TestAppContext, answer: &str) {
        cx.simulate_prompt_answer(answer);
        press(cx, self.window, "secondary-q");
        cx.run_until_parked();
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
    }
}

/// Each iteration orders the save and the search for a journal in its own way.
#[gpui_kit::test(iterations = 20)]
fn a_save_before_the_offer_keeps_the_crashed_journal_for_a_restore(cx: &mut TestAppContext) {
    let offered = Offered::save_before_the_offer(cx, RESTORE);
    assert_eq!(output(cx, &offered.view).0, "crasheda\nL\nR\nc\n");
}

/// Each iteration orders the save and the search for a journal in its own way.
#[gpui_kit::test(iterations = 20)]
fn start_over_after_a_save_before_the_offer_journals_this_session(cx: &mut TestAppContext) {
    let offered = Offered::save_before_the_offer(cx, START_OVER);
    assert_eq!(offered.journalled(), 2, "only this session's commands");
}

#[gpui_kit::test]
fn a_save_while_the_offer_is_open_keeps_the_crashed_journal(cx: &mut TestAppContext) {
    let offered = Offered::new(cx);
    press(cx, offered.window, "secondary-q");
    cx.run_until_parked();
    assert_eq!(offered.journalled(), 1, "a crash now still finds the first session");
}

#[gpui_kit::test]
fn start_over_during_a_save_that_fails_journals_this_session(cx: &mut TestAppContext) {
    let offered = Offered::new(cx);
    offered.answer_during_a_save(cx, START_OVER);
    assert_eq!(offered.journalled(), 2, "only this session's commands");
}

/// Each iteration orders the save and the replay in its own way.
#[gpui_kit::test(iterations = 10)]
fn a_restore_during_a_save_that_fails_comes_after_it(cx: &mut TestAppContext) {
    let offered = Offered::new(cx);
    offered.answer_during_a_save(cx, RESTORE);
    assert_eq!(output(cx, &offered.view).0, "crasheda\nL\nR\nc\n");
    set_caret(cx, &offered.view, 0);
    act(cx, offered.window, |window, cx| window.input("y", cx));
    wait(cx, JOURNAL_DEBOUNCE);
    assert_eq!(offered.journalled(), 2, "the crashed session's command and the new one");
}

#[gpui_kit::test]
fn start_over_journals_the_commands_made_while_the_offer_was_open(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    assert_eq!(session.journal().expect("written").commands().len(), 2);
    crash(cx, window, view);
    let (again, after, _) = session.open(cx, conflict(MergeOptions::default()));
    assert!(cx.has_pending_prompt(), "a restore is offered");
    set_caret(cx, &after, 0);
    act(cx, again, |window, cx| window.input("x", cx));
    // The answer comes before the pause ends, so the removal starts the write.
    cx.simulate_prompt_answer(START_OVER);
    cx.run_until_parked();
    let journal = session.journal().expect("written after the removal");
    assert_eq!(journal.commands().len(), 1, "only this session's command");
}

#[gpui_kit::test]
fn restore_uses_the_journals_options_over_the_current_ones(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    crash(cx, window, view);
    let all = MergeOptions {
        diff: DiffOptions { whitespace: Whitespace::All, ..DiffOptions::default() },
        ..MergeOptions::default()
    };
    let (_, after, _) = session.open(cx, conflict(all));
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    let options = cx.read(|cx| after.read(cx).document().options().clone());
    assert_eq!(options, MergeOptions::default());
    assert_eq!(output(cx, &after).0, "xa\nR\nc\n");
}

#[gpui_kit::test]
fn a_new_session_offers_nothing(cx: &mut TestAppContext) {
    let session = Session::new();
    let _ = session.open(cx, conflict(MergeOptions::default()));
    assert!(!cx.has_pending_prompt());
}

#[gpui_kit::test]
fn save_and_exit_deletes_the_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, finished) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    assert!(session.journal().is_some());
    press(cx, window, "secondary-q");
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Resolved]);
    assert_eq!(session.journal(), None);
}

/// `git mergetool` puts back its own file after a save with conflicts (spec §6.2), so the
/// journal is the only copy of the session's work.
#[gpui_kit::test]
fn a_save_with_conflicts_keeps_the_journal_for_a_restore(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, finished) = session.open(cx, conflict(MergeOptions::default()));
    set_caret(cx, &view, 0);
    act(cx, window, |window, cx| window.input("x", cx));
    // No wait: the session ends before the journal's pause.
    press(cx, window, "secondary-q");
    cx.simulate_prompt_answer(SAVE_WITH_CONFLICTS);
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Conflicts]);
    let journal = session.journal().expect("written at once and kept");
    assert_eq!(journal.commands().len(), 1);
    let expected = output(cx, &view);
    assert_eq!(expected.0, "xa\nL\nR\nc\n");
    let (_, after, _) = session.open(cx, conflict(MergeOptions::default()));
    assert!(cx.has_pending_prompt(), "a restore is offered");
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    assert_eq!(output(cx, &after), expected);
}

#[gpui_kit::test]
fn a_restored_session_puts_the_caret_on_its_first_conflict(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    set_caret(cx, &view, 0);
    act(cx, window, |window, cx| window.input("x", cx));
    wait(cx, JOURNAL_DEBOUNCE);
    crash(cx, window, view);
    let (again, after, _) = session.open(cx, conflict(MergeOptions::default()));
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    // "xa\n" comes before the conflict.
    assert_eq!(common::caret(cx, &after), 3);
    press(cx, again, "secondary-1");
    assert_eq!(output(cx, &after).0, "xa\nL\nc\n");
}

#[gpui_kit::test]
fn cancel_deletes_the_journal_and_a_waiting_write(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, finished) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    press(cx, window, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
    wait(cx, JOURNAL_DEBOUNCE);
    assert_eq!(session.journal(), None, "the waiting write never lands");
}

#[gpui_kit::test]
fn a_write_failure_keeps_the_latest_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let output = session.dir.path().join("no-such-dir").join("out");
    let settings = WindowSettings {
        destination: Some(merge_session::resolve::Destination::file_at(output.clone())),
        ..session.settings()
    };
    let (window, view, finished) = open_with(cx, conflict(MergeOptions::default()), &settings);
    work(cx, window, &view);
    press(cx, window, "secondary-q");
    cx.run_until_parked();
    cx.simulate_prompt_answer("Quit");
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Error]);
    let journal = session.journal_for(&output).expect("written at once, without the wait");
    assert_eq!(journal.commands().len(), 2);
}

#[gpui_kit::test]
fn without_a_journal_directory_nothing_is_written(cx: &mut TestAppContext) {
    let session = Session::new();
    let settings = WindowSettings { journal_dir: None, ..session.settings() };
    let (window, view, _) = open_with(cx, conflict(MergeOptions::default()), &settings);
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    assert!(!session.dir.path().join("journal").exists());
}

#[gpui_kit::test]
fn later_writes_append_to_the_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    let first = std::fs::read(session.journal_path()).expect("written");
    // The caret is still after the typed "x", in region 0.
    press(cx, window, "secondary-1");
    wait(cx, JOURNAL_DEBOUNCE);
    let second = std::fs::read(session.journal_path()).expect("written");
    assert_eq!(&second[..first.len()], first.as_slice());
    assert_eq!(&second[first.len()..], b"{\"Toggle\":{\"region\":0,\"source\":{\"Side\":0}}}\n");
}

#[cfg(unix)]
#[gpui_kit::test]
fn an_append_keeps_the_journal_file(cx: &mut TestAppContext) {
    use std::os::unix::fs::MetadataExt as _;
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    let inode =
        |session: &Session| std::fs::metadata(session.journal_path()).expect("written").ino();
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    let first = inode(&session);
    press(cx, window, "secondary-1");
    wait(cx, JOURNAL_DEBOUNCE);
    assert_eq!(inode(&session), first, "appended in place, not replaced");
}

#[gpui_kit::test]
fn a_journal_removed_between_writes_is_written_whole(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    std::fs::remove_file(session.journal_path()).expect("removed");
    press(cx, window, "secondary-1");
    wait(cx, JOURNAL_DEBOUNCE);
    let journal = session.journal().expect("written again");
    assert_eq!(journal.commands().len(), 3);
}

#[gpui_kit::test]
fn a_restored_journal_with_a_torn_line_is_written_whole(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    crash(cx, window, view);
    // The crash cut the last write short.
    let mut torn = std::fs::read(session.journal_path()).expect("written");
    torn.extend_from_slice(b"{\"Clear\":{\"reg");
    std::fs::write(session.journal_path(), torn).expect("rewritten");
    let (again, _after, _) = session.open(cx, conflict(MergeOptions::default()));
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    press(cx, again, "secondary-alt-down");
    press(cx, again, "secondary-1");
    wait(cx, JOURNAL_DEBOUNCE);
    // Every line is whole: the file reads back and writes out as the same bytes.
    let bytes = std::fs::read(session.journal_path()).expect("written");
    let journal = Journal::parse(&bytes).expect("parses");
    assert_eq!(journal.to_lines().expect("serialises"), bytes);
    assert_eq!(journal.commands().len(), 3);
}

#[gpui_kit::test]
fn another_output_has_its_own_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    let other = session.dir.path().join("other-out");
    let settings = WindowSettings {
        destination: Some(merge_session::resolve::Destination::file_at(other.clone())),
        ..session.settings()
    };
    let _ = open_with(cx, conflict(MergeOptions::default()), &settings);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "nothing to restore for this output");
    assert!(session.journal().is_some(), "the first session's journal stays");
    assert!(!session.journal_path_for(&other).exists());
}

/// Write `journal` where a session on the conflict looks for it, with `version`.
fn plant(session: &Session, journal: &Journal, version: u32) {
    let lines = String::from_utf8(journal.to_lines().expect("serialises")).expect("JSON is UTF-8");
    let planted = lines.replacen(
        &format!(r#"{{"version":{JOURNAL_VERSION},"#),
        &format!(r#"{{"version":{version},"#),
        1,
    );
    let path = session.journal_path();
    std::fs::create_dir_all(path.parent().expect("in the journal directory")).expect("created");
    std::fs::write(&path, planted).expect("written");
}

#[gpui_kit::test]
fn a_journal_of_another_format_offers_no_restore(cx: &mut TestAppContext) {
    let session = Session::new();
    let mut journal = Journal::new(&conflict(MergeOptions::default()));
    journal.record(Command::Clear { region: RegionIx::new(1) });
    plant(&session, &journal, JOURNAL_VERSION - 1);
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    assert!(!cx.has_pending_prompt(), "it could not be restored");
    // This session's first write replaces the file with the current format.
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    let replaced = session.journal().expect("written");
    assert!(replaced.is_current());
    assert_eq!(replaced.commands().len(), 2);
}

#[gpui_kit::test]
fn a_restore_that_fails_says_so_and_the_session_goes_on(cx: &mut TestAppContext) {
    let session = Session::new();
    let mut journal = Journal::new(&conflict(MergeOptions::default()));
    journal.record(Command::Clear { region: RegionIx::new(99) });
    plant(&session, &journal, JOURNAL_VERSION);
    let (window, view, _) = session.open(cx, conflict(MergeOptions::default()));
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "an alert says the restore failed");
    cx.simulate_prompt_answer(OK);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    wait(cx, JOURNAL_DEBOUNCE);
    assert!(!session.journal_path().exists(), "the next open offers nothing");
    work(cx, window, &view);
    assert_eq!(output(cx, &view).0, "xa\nR\nc\n");
    wait(cx, JOURNAL_DEBOUNCE);
    let written = session.journal().expect("written");
    assert!(written.is_current());
    assert_eq!(written.commands().len(), 2, "only this session's commands");
}

#[gpui_kit::test]
fn a_journal_whose_markers_pass_the_limit_is_kept_for_a_run_with_a_higher_limit(
    cx: &mut TestAppContext,
) {
    // A run with wider markers: four lines of 300_000 take past 1 MiB.
    const WIDE: usize = 300_000;
    let session = Session::new();
    let wide = MergeOptions { marker_length: WIDE, ..MergeOptions::default() };
    let mut journal = Journal::new(&conflict(wide));
    journal.record(Command::Pick { region: RegionIx::new(1), sources: vec![Source::Side(1)] });
    plant(&session, &journal, JOURNAL_VERSION);
    let settings = WindowSettings {
        limit: merge_content::ByteLimit::from_mib(1).expect("1 MiB is a limit"),
        ..session.settings()
    };
    let (window, view, _) = open_with(cx, conflict(MergeOptions::default()), &settings);
    cx.run_until_parked();
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    let (_, detail) = cx.pending_prompt().expect("an alert says the restore failed");
    assert!(detail.starts_with("conflict markers 300000 characters wide would take "), "{detail}");
    cx.simulate_prompt_answer(OK);
    cx.run_until_parked();
    let length = cx.read(|cx| view.read(cx).document().marker_length());
    assert_eq!(length, merge_core::document::DEFAULT_MARKER_LENGTH);
    assert!(shows_journal_off(cx, window), "this session keeps no journal of its own");
    // This session's commands neither replace nor delete the kept journal.
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    assert_eq!(session.journal().expect("kept").commands(), journal.commands());
    crash(cx, window, view);
    // A run under the default limit restores it.
    let (_, after, _) = session.open(cx, conflict(MergeOptions::default()));
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "the restore succeeds");
    assert_eq!(cx.read(|cx| after.read(cx).document().marker_length()), WIDE);
    assert_eq!(output(cx, &after).0, "a\nR\nc\n");
}

#[gpui_kit::test]
fn opening_a_window_deletes_journals_past_their_age(cx: &mut TestAppContext) {
    const DAY: Duration = Duration::from_hours(24);
    let session = Session::new();
    let dir = session.dir.path().join("journal");
    std::fs::create_dir_all(&dir).expect("created");
    let now = std::time::SystemTime::now();
    let written_at = |name: &str, age: Duration| {
        let path = dir.join(name);
        let file = std::fs::File::create(&path).expect("created");
        file.set_modified(now - age).expect("set");
        path
    };
    let old = written_at("old.jsonl", 31 * DAY);
    let recent = written_at("recent.jsonl", 29 * DAY);
    session.open(cx, conflict(MergeOptions::default()));
    assert!(!old.exists());
    assert!(recent.exists());
}

#[gpui_kit::test]
fn a_journal_name_survives_a_new_temporary_output(cx: &mut TestAppContext) {
    let session = Session::new();
    let named = |temp: &str| WindowSettings {
        destination: Some(merge_session::resolve::Destination::file_at(
            session.dir.path().join(temp).join("output"),
        )),
        journal_name: Some(PathBuf::from("/repo/a.txt")),
        ..session.settings()
    };
    let (window, view, _) =
        open_with(cx, conflict(MergeOptions::default()), &named("jj-resolve-A"));
    cx.run_until_parked();
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    let expected = output(cx, &view);
    crash(cx, window, view);
    let (_, after, _) = open_with(cx, conflict(MergeOptions::default()), &named("jj-resolve-B"));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "a restore is offered");
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    assert_eq!(output(cx, &after), expected);
    let saves_to = cx.read(|cx| after.read(cx).output().map(Path::to_path_buf));
    assert_eq!(saves_to.as_deref(), named("jj-resolve-B").output(), "this run's output");
}

#[gpui_kit::test]
fn a_journal_that_does_not_replay_leaves_the_session_as_opened(cx: &mut TestAppContext) {
    let session = Session::new();
    let mut journal = Journal::new(&conflict(MergeOptions::default()));
    journal.record(Command::Clear { region: RegionIx::new(99) });
    let path = session.journal_path();
    std::fs::create_dir_all(path.parent().expect("in the journal directory")).expect("created");
    std::fs::write(&path, journal.to_lines().expect("serialises")).expect("written");
    let (_, view, _) = session.open(cx, conflict(MergeOptions::default()));
    assert!(cx.has_pending_prompt(), "a restore is offered");
    cx.simulate_prompt_answer(RESTORE);
    cx.run_until_parked();
    let (core, editor) = output(cx, &view);
    assert_eq!(core, "a\nL\nR\nc\n");
    assert_eq!(editor, core);
    assert_eq!(
        cx.read(|cx| view.read(cx).document().resolutions()[1].clone()),
        Resolution::Unresolved
    );
}

fn shows_journal_off(cx: &mut TestAppContext, window: AnyWindowHandle) -> bool {
    let mut shown = false;
    act(cx, window, |window, _| {
        shown = window.try_find(JOURNAL_OFF_ID).is_some();
    });
    shown
}

/// Two windows on one merge: the second keeps no journal, so neither replaces nor deletes
/// the first's.
#[gpui_kit::test]
fn a_second_window_on_the_same_merge_leaves_the_first_windows_journal(cx: &mut TestAppContext) {
    let session = Session::new();
    let (first, first_view, _) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, first, &first_view);
    wait(cx, JOURNAL_DEBOUNCE);
    let (second, _view, finished) = session.open(cx, conflict(MergeOptions::default()));
    assert!(!cx.has_pending_prompt(), "the first window's journal is no crash");
    assert!(shows_journal_off(cx, second));
    assert!(!shows_journal_off(cx, first));
    press(cx, second, "secondary-alt-down");
    press(cx, second, "secondary-1");
    wait(cx, JOURNAL_DEBOUNCE);
    press(cx, second, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
    assert_eq!(session.journal().expect("kept").commands().len(), 2);
    press(cx, first, "secondary-1");
    wait(cx, JOURNAL_DEBOUNCE);
    assert_eq!(session.journal().expect("written").commands().len(), 3);
}

/// Closing removes the journal off the UI thread and exits once it is gone. A second close
/// asked for meanwhile ends nothing twice.
#[gpui_kit::test]
fn a_second_close_while_the_journal_ends_exits_once(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, finished) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    wait(cx, JOURNAL_DEBOUNCE);
    press(cx, window, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    press(cx, window, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
    assert_eq!(session.journal(), None);
}

/// A Save & Exit answered after Discard comes too late: the session has ended, so OUTPUT
/// stays as it was.
#[gpui_kit::test]
fn a_save_answered_after_discard_writes_nothing(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, finished) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    press(cx, window, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    press(cx, window, "secondary-w");
    cx.simulate_prompt_answer(SAVE_AND_EXIT);
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
    assert!(!session.output().exists(), "the save never starts");
    assert_eq!(session.journal(), None);
}

/// A Discard answered while a Save & Exit writes comes too late: the save ends the session.
#[gpui_kit::test]
fn a_discard_answered_while_a_save_runs_does_nothing(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, finished) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    press(cx, window, "secondary-w");
    press(cx, window, "secondary-q");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Resolved]);
    assert_eq!(std::fs::read(session.output()).expect("written"), b"xa\nR\nc\n");
}

/// Save Copy As after the session ends neither asks for a path nor writes one it was given.
#[gpui_kit::test]
fn a_copy_asked_for_after_the_session_ends_writes_nothing(cx: &mut TestAppContext) {
    let session = Session::new();
    let (window, view, finished) = session.open(cx, conflict(MergeOptions::default()));
    work(cx, window, &view);
    press(cx, window, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
    press(cx, window, "secondary-shift-s");
    assert!(!cx.did_prompt_for_new_path());
    let copy = session.dir.path().join("copy");
    act(cx, window, |window, cx| view.update(cx, |view, cx| view.save_copy(&copy, window, cx)));
    cx.run_until_parked();
    assert!(!copy.exists());
}
