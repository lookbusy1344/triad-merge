//! The window of `stage`, `unstage` and `discard` (spec §7.6): what it shows of git's
//! versions, and what its save writes. `edit_tree` covers the window itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::tree_window::{self, COUNT_ID, INSTRUCTIONS_ID, TreeWindow, file_id, keep_id};
use merge_app::window::{JOURNAL_DEBOUNCE, page_version_id, pick_id};
use merge_app::{ExitCode, WindowSettings};
use merge_content::ByteLimit;
use merge_core::document::Command;
use merge_session::git_select::{self, Action, Selection};
use merge_session::invocation::Select;
use merge_session::replay::PathReplay;
use merge_session::repository::Discovery;
use merge_view::rows::RowIx;
use vcs::testing::Entry;
use vcs::{Repository as _, RevSpec};
use vcs_git::testing::Fixture;

use crate::common::{self, act, click_and_wait as click, label, press_and_wait as press};

const OLD: &[u8] = b"a\nb\nc\nd\ne\n";
const NEW: &[u8] = b"a\nB\nc\nD\ne\n";
/// The file without its first change.
const SECOND: &[u8] = b"a\nb\nc\nD\ne\n";
/// The file without its second change.
const FIRST_ONLY: &[u8] = b"a\nB\nc\nd\ne\n";
const A: usize = 0;
const BIN: usize = 1;
const PARENT: usize = 0;
/// The row of `a.txt`'s first change.
const FIRST: RowIx = RowIx::new(1);
const STAGE_NOTE: &str = "Kept changes go into the index, and your files stay as they are";

struct Opened {
    window: AnyWindowHandle,
    view: Entity<TreeWindow>,
    finished: common::Finished,
    /// The directory of the copies of git's versions.
    copies: PathBuf,
}

/// `a.txt` with two changes on disk, and `c.bin` with one.
fn changed() -> Fixture {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("a.txt", OLD), ("c.bin", b"1\0")];
    fixture.commit("one", files);
    fixture.stage(files);
    fixture.write("a.txt", NEW);
    fixture.write("c.bin", b"2\0\0");
    fixture
}

fn open(cx: &mut TestAppContext, fixture: &Fixture, action: Action) -> Opened {
    open_with(cx, fixture, action, WindowSettings::default())
}

fn open_with(
    cx: &mut TestAppContext,
    fixture: &Fixture,
    action: Action,
    settings: WindowSettings,
) -> Opened {
    open_proposed(cx, fixture, action, settings, BTreeMap::new())
}

fn open_proposed(
    cx: &mut TestAppContext,
    fixture: &Fixture,
    action: Action,
    settings: WindowSettings,
    commands: BTreeMap<usize, Vec<Command>>,
) -> Opened {
    let root = fixture.root().as_std_path();
    let mut repo = Discovery::default().find([root]);
    let select = Select { action, paths: Vec::new() };
    let selection = git_select::open(root, &select, &mut repo).expect("opens");
    let replayed = |(ix, commands): (usize, Vec<Command>)| {
        let mut document = selection.tree.document(ix, ByteLimit::DEFAULT).expect("a document");
        for command in &commands {
            document.apply(command.clone()).expect("applies");
        }
        (ix, PathReplay { document, commands })
    };
    let proposed = commands.into_iter().map(replayed).collect();
    let selection = Selection { proposed, ..selection };
    let copies = selection.tree.copies().expect("git's versions are copied").to_owned();
    let start = tree_window::git_start(action, selection, &repo, settings, Vec::new());
    let finished = cx.update(|cx| {
        common::init(cx);
        common::Finished::install(cx)
    });
    let (window, view) = common::open_rendered(cx, |cx| tree_window::start(start, cx));
    cx.run_until_parked();
    Opened { window, view, finished, copies }
}

fn staged(fixture: &Fixture, path: &str) -> Option<Vec<u8>> {
    fixture.open().file_at(path.as_ref(), &RevSpec::Index).expect("read")
}

fn on_disk(fixture: &Fixture, path: &str) -> Vec<u8> {
    std::fs::read(fixture.root().join(path)).expect("read")
}

fn titles(cx: &mut TestAppContext, opened: &Opened) -> Vec<String> {
    cx.read(|cx| {
        opened.view.read(cx).page().read(cx).pane_titles().map(ToString::to_string).collect()
    })
}

#[gpui_kit::test]
fn the_panes_carry_the_names_of_gits_versions(cx: &mut TestAppContext) {
    let fixture = changed();
    let opened = open(cx, &fixture, Action::Stage);
    assert_eq!(label(cx, opened.window, COUNT_ID), "Stage changes · 2 files");
    assert_eq!(label(cx, opened.window, INSTRUCTIONS_ID), STAGE_NOTE);
    assert_eq!(titles(cx, &opened), ["Index", "Working tree"]);
    click(cx, opened.window, file_id(BIN));
    let versions = [0, 1].map(|side| label(cx, opened.window, page_version_id(side)));
    assert!(versions[0].starts_with("Index"), "{versions:?}");
    assert!(versions[1].starts_with("Working tree"), "{versions:?}");
    fixture.stage(&[("a.txt", NEW), ("c.bin", b"1\0")]);
    let opened = open(cx, &fixture, Action::Unstage);
    assert_eq!(titles(cx, &opened), ["HEAD", "Index"]);
}

#[gpui_kit::test]
fn a_save_stages_what_is_kept_and_a_later_one_goes_on_from_it(cx: &mut TestAppContext) {
    let fixture = changed();
    let opened = open(cx, &fixture, Action::Stage);
    click(cx, opened.window, pick_id(PARENT, FIRST));
    click(cx, opened.window, keep_id(BIN));
    press(cx, opened.window, "secondary-s");
    assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(SECOND));
    assert_eq!(staged(&fixture, "c.bin").as_deref(), Some(&b"1\0"[..]));
    click(cx, opened.window, keep_id(BIN));
    press(cx, opened.window, "secondary-q");
    assert_eq!(staged(&fixture, "c.bin").as_deref(), Some(&b"2\0\0"[..]));
    assert_eq!(on_disk(&fixture, "a.txt"), NEW);
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
}

/// The process ends without running destructors, so the window removes the copies itself.
#[gpui_kit::test]
fn each_ending_removes_the_copies_of_gits_versions(cx: &mut TestAppContext) {
    let fixture = changed();
    for (key, code) in [("secondary-q", ExitCode::Resolved), ("secondary-w", ExitCode::Cancelled)] {
        let opened = open(cx, &fixture, Action::Discard);
        assert!(opened.copies.is_dir());
        press(cx, opened.window, key);
        assert_eq!(opened.finished.codes(), [code]);
        assert!(!opened.copies.exists(), "{key} leaves them");
    }
}

#[gpui_kit::test]
fn cancel_leaves_the_index_and_the_files(cx: &mut TestAppContext) {
    for action in [Action::Stage, Action::Discard] {
        let fixture = changed();
        let opened = open(cx, &fixture, action);
        click(cx, opened.window, keep_id(A));
        press(cx, opened.window, "secondary-w");
        cx.simulate_prompt_answer("Discard");
        cx.run_until_parked();
        assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
        assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(OLD));
        assert_eq!(on_disk(&fixture, "a.txt"), NEW);
    }
}

#[gpui_kit::test]
fn an_index_another_program_changed_is_not_written(cx: &mut TestAppContext) {
    let fixture = changed();
    let opened = open(cx, &fixture, Action::Stage);
    fixture.stage(&[("a.txt", b"theirs\n"), ("c.bin", b"1\0")]);
    press(cx, opened.window, "secondary-q");
    let (_, detail) = cx.pending_prompt().expect("an alert");
    assert_eq!(detail, "a.txt changed in git's index since triad read it; nothing is written");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(&b"theirs\n"[..]));
    assert_eq!(staged(&fixture, "c.bin").as_deref(), Some(&b"1\0"[..]), "no other path either");
    assert_eq!(opened.finished.codes(), []);
}

#[gpui_kit::test]
fn a_discard_writes_over_no_edit_made_meanwhile(cx: &mut TestAppContext) {
    let fixture = changed();
    let opened = open(cx, &fixture, Action::Discard);
    click(cx, opened.window, keep_id(A));
    click(cx, opened.window, keep_id(BIN));
    fixture.write("c.bin", b"3\0\0");
    press(cx, opened.window, "secondary-q");
    let (_, detail) = cx.pending_prompt().expect("an alert");
    assert_eq!(detail, "c.bin changed on disk since triad read it; nothing is written");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(on_disk(&fixture, "a.txt"), NEW, "no other file either");
    assert_eq!(on_disk(&fixture, "c.bin"), b"3\0\0");
}

#[gpui_kit::test]
fn a_discard_saves_again_over_its_own_save(cx: &mut TestAppContext) {
    let fixture = changed();
    let opened = open(cx, &fixture, Action::Discard);
    click(cx, opened.window, keep_id(A));
    press(cx, opened.window, "secondary-s");
    assert_eq!(on_disk(&fixture, "a.txt"), OLD);
    click(cx, opened.window, keep_id(A));
    press(cx, opened.window, "secondary-q");
    assert_eq!(on_disk(&fixture, "a.txt"), NEW);
    assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn the_note_names_the_paths_left_out(cx: &mut TestAppContext) {
    let fixture = changed();
    let sides = [OLD, b"l\n", b"r\n"].map(|bytes| Some(Entry::File(bytes)));
    fixture.stage_conflicts(&[("a.txt", OLD)], &[("x.txt", sides)]);
    fixture.write("x.txt", b"<<<<<<<\n");
    let opened = open(cx, &fixture, Action::Stage);
    let note = label(cx, opened.window, INSTRUCTIONS_ID);
    let left = "x.txt is left out: it has a conflict, which triad-merge resolve takes";
    assert!(note.starts_with(STAGE_NOTE) && note.ends_with(left), "{note}");
}

/// jj reads a selection's markers back, so its window warns of them. git takes the bytes.
#[gpui_kit::test]
fn a_file_that_shows_conflict_markers_gets_no_warning(cx: &mut TestAppContext) {
    let fixture = changed();
    fixture.write("a.txt", b"a\n<<<<<<< l\nb\n=======\nB\n>>>>>>> r\nc\nd\ne\n");
    let opened = open(cx, &fixture, Action::Stage);
    let notice = cx.read(|cx| opened.view.read(cx).page().read(cx).notice().cloned());
    assert_eq!(notice, None);
}

/// Every run copies git's versions to a new directory, so the journal goes by the repository
/// and the command.
#[gpui_kit::test]
fn a_crash_restores_the_choices_to_the_same_command_only(cx: &mut TestAppContext) {
    let fixture = changed();
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = |dir: &Path| WindowSettings {
        journal_dir: Some(dir.to_owned()),
        ..WindowSettings::default()
    };
    let opened = open_with(cx, &fixture, Action::Stage, settings(dir.path()));
    click(cx, opened.window, keep_id(A));
    cx.executor().advance_clock(JOURNAL_DEBOUNCE);
    cx.run_until_parked();
    act(cx, opened.window, |window, _| window.remove_window());
    drop(opened);
    cx.run_until_parked();
    let other = open_with(cx, &fixture, Action::Discard, settings(dir.path()));
    assert!(!cx.has_pending_prompt(), "a discard is another choice");
    act(cx, other.window, |window, _| window.remove_window());
    let opened = open_with(cx, &fixture, Action::Stage, settings(dir.path()));
    cx.simulate_prompt_answer("Restore");
    cx.run_until_parked();
    assert_eq!(label(cx, opened.window, keep_id(A)), "Keep a.txt, dropped");
}

/// Files before the one edited are written, so the code of the save before no longer holds. The
/// staged version of `c.bin` comes through a named pipe, which holds the save there until
/// another program has edited `e.bin`.
#[cfg(unix)]
#[gpui_kit::test]
fn a_discard_stopped_by_an_edit_takes_back_the_code_of_the_save_before(cx: &mut TestAppContext) {
    const E: usize = 2;
    let fixture = changed();
    fixture.stage(&[("a.txt", OLD), ("c.bin", b"1\0"), ("e.bin", b"1\0")]);
    fixture.write("e.bin", b"2\0\0");
    let opened = open(cx, &fixture, Action::Discard);
    press(cx, opened.window, "secondary-s");
    click(cx, opened.window, keep_id(BIN));
    click(cx, opened.window, keep_id(E));
    let copy = opened.copies.join("left").join("c.bin");
    let spare = copy.with_extension("spare");
    std::fs::rename(&copy, &spare).expect("moved");
    let edited = fixture.root().join("e.bin");
    let made = std::process::Command::new("mkfifo").arg(&copy).status().expect("runs");
    assert!(made.success());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut pipe = std::fs::OpenOptions::new().write(true).open(&copy).expect("opens");
            std::fs::rename(&spare, &copy).expect("moved back");
            std::fs::write(&edited, b"3\0\0").expect("written");
            std::io::Write::write_all(&mut pipe, b"1\0").expect("written");
        });
        press(cx, opened.window, "secondary-s");
    });
    let (_, detail) = cx.pending_prompt().expect("an alert");
    assert_eq!(
        detail,
        "e.bin changed on disk during the save and is not written; files before it are"
    );
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(on_disk(&fixture, "c.bin"), b"1\0");
    assert_eq!(on_disk(&fixture, "e.bin"), b"3\0\0");
    press(cx, opened.window, "secondary-w");
    cx.simulate_prompt_answer("Discard");
    cx.run_until_parked();
    assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
}

/// `--commands` with `--listed-at` (spec §7.6): the window opens with the proposal of an agent.
mod proposal {
    use merge_core::document::PickScope;
    use merge_core::index::RegionIx;
    use merge_core::merge3::{LEFT, Source};

    use super::*;

    const FIRST_CHANGE: usize = 1;
    const SECOND_CHANGE: usize = 3;

    fn drop_change(region: usize) -> Command {
        Command::Pick { region: RegionIx::new(region), sources: vec![Source::Side(LEFT)] }
    }

    /// Drops both changes of `a.txt`, one command for each, and `c.bin` whole.
    fn proposal() -> BTreeMap<usize, Vec<Command>> {
        let whole = Command::PickAll { scope: PickScope::All, sources: vec![Source::Side(LEFT)] };
        BTreeMap::from([
            (A, vec![drop_change(SECOND_CHANGE), drop_change(FIRST_CHANGE)]),
            (BIN, vec![whole]),
        ])
    }

    fn propose(cx: &mut TestAppContext, fixture: &Fixture, settings: WindowSettings) -> Opened {
        open_proposed(cx, fixture, Action::Stage, settings, proposal())
    }

    fn kept(cx: &mut TestAppContext, opened: &Opened) -> [String; 2] {
        [A, BIN].map(|ix| label(cx, opened.window, keep_id(ix)))
    }

    #[gpui_kit::test]
    fn the_window_opens_with_the_proposed_changes_dropped_and_a_save_writes_them(
        cx: &mut TestAppContext,
    ) {
        let fixture = changed();
        let opened = propose(cx, &fixture, WindowSettings::default());
        assert_eq!(kept(cx, &opened), ["Keep a.txt, dropped", "Keep c.bin, dropped"]);
        assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(OLD), "only a save writes");
        click(cx, opened.window, keep_id(BIN));
        press(cx, opened.window, "secondary-q");
        assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(OLD));
        assert_eq!(staged(&fixture, "c.bin").as_deref(), Some(&b"2\0\0"[..]));
        assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn each_proposed_command_is_one_step_of_undo(cx: &mut TestAppContext) {
        let fixture = changed();
        let opened = propose(cx, &fixture, WindowSettings::default());
        press(cx, opened.window, "secondary-z");
        press(cx, opened.window, "secondary-s");
        assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(FIRST_ONLY));
        press(cx, opened.window, "secondary-z");
        press(cx, opened.window, "secondary-s");
        assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(NEW));
    }

    /// To refuse a proposal, the user closes the window.
    #[gpui_kit::test]
    fn a_close_asks_only_when_the_user_changed_the_proposal(cx: &mut TestAppContext) {
        let fixture = changed();
        let opened = propose(cx, &fixture, WindowSettings::default());
        press(cx, opened.window, "secondary-w");
        assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
        let opened = propose(cx, &fixture, WindowSettings::default());
        click(cx, opened.window, keep_id(BIN));
        press(cx, opened.window, "secondary-w");
        assert!(cx.has_pending_prompt(), "the choice of the user would be lost");
        assert_eq!(staged(&fixture, "a.txt").as_deref(), Some(OLD));
    }

    /// The next run has the same proposal, and the restored session takes its place.
    #[gpui_kit::test]
    fn a_crash_restores_the_proposal(cx: &mut TestAppContext) {
        let fixture = changed();
        let dir = tempfile::tempdir().expect("tempdir");
        let settings = || WindowSettings {
            journal_dir: Some(dir.path().to_owned()),
            ..WindowSettings::default()
        };
        let opened = propose(cx, &fixture, settings());
        cx.executor().advance_clock(JOURNAL_DEBOUNCE);
        cx.run_until_parked();
        act(cx, opened.window, |window, _| window.remove_window());
        drop(opened);
        cx.run_until_parked();
        let opened = propose(cx, &fixture, settings());
        cx.simulate_prompt_answer("Restore");
        cx.run_until_parked();
        assert_eq!(kept(cx, &opened), ["Keep a.txt, dropped", "Keep c.bin, dropped"]);
        press(cx, opened.window, "secondary-w");
        assert!(cx.has_pending_prompt(), "a restored session has choices to lose");
    }
}
