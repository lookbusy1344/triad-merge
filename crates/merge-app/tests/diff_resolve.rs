//! Headless tests of conflicts in triad's own diff windows (spec §6.1, §7.5.4): a file whose
//! conflict the working copy holds opens in the merge window in place of the diff window,
//! Show as diff opens the diff it stands for, and a conflict that cannot open falls back to
//! the diff window with its markers and the reason.

use std::path::Path;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::diff_window::{DiffWindow, RESOLVE_ID, SHOW_MERGE_ID, markers_banner_id};
use merge_app::dir_window::{self, DirStart, DirWindow, Source, file_id};
use merge_app::notice::Work;
use merge_app::window::{NOTICE_BANNER_ID, SHOW_DIFF_ID, pick_id};
use merge_app::{ExitCode, MergeWindow, WindowSettings};
use merge_core::diff::DiffOptions;
use merge_core::diff2::Side;
use merge_core::merge3::Semantics;
use merge_session::repository::Discovery;
use merge_view::rows::RowIx;
use vcs::testing::Entry;
use vcs_jj::config::ConfigEnv;

use crate::common::{
    Started, act, click_and_wait as click, label, only_window, press_and_wait as press, shows,
    windows,
};
use gpui_kit::test::TestWindowExt as _;

const BASE: &[u8] = b"a\n";
const LEFT: &[u8] = b"left\n";
const RIGHT: &[u8] = b"right\n";
const MARKERS: &[u8] = b"<<<<<<< ours\nleft\n||||||| base\na\n=======\nright\n>>>>>>> theirs\n";
const RESOLVE_HERE: &str = "a.txt holds a conflict, so it opens here to resolve";
const SIDE_BANNER: &str = " holds a conflict, shown here as its markers";
const LEFT_PANE: usize = 0;
const FIRST_ROW: RowIx = RowIx::new(0);

/// A git merge stopped on a conflict in `a.txt`, its markers on disk.
fn stopped() -> vcs_git::testing::Fixture {
    let fixture = vcs_git::testing::Fixture::new();
    let one = fixture.commit("one", &[("a.txt", BASE)]);
    fixture.commit("left", &[("a.txt", LEFT)]);
    let theirs = fixture.commit_on(&[one], "right", &[("a.txt", RIGHT)]);
    let terms = [BASE, LEFT, RIGHT].map(|term| Some(Entry::File(term)));
    fixture.stage_conflicts(&[], &[("a.txt", terms)]);
    fixture.write_pseudo_ref("MERGE_HEAD", theirs);
    fixture.write("a.txt", MARKERS);
    fixture
}

/// The directory window on the changes against `rev` in the repository at `root`, its one
/// file clicked.
fn open(cx: &mut TestAppContext, root: &Path, rev: Option<String>) -> Started<DirWindow> {
    let start = DirStart {
        cwd: root.to_owned(),
        source: Source::Changes { rev, read_only: false },
        discovery: Discovery::new(ConfigEnv::default()),
        title: None,
        diff: DiffOptions::default(),
        listed: None,
        settings: WindowSettings::default(),
        watch: false,
    };
    let started = crate::common::start_tool(cx, start, dir_window::start);
    click(cx, started.window, file_id(0));
    started
}

fn text(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> String {
    cx.read(|cx| view.read(cx).document().text(side).to_string())
}

fn read_only(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [bool; 2] {
    [Side::Left, Side::Right]
        .map(|side| cx.read(|cx| view.read(cx).editor(side).read(cx).presentation().is_readonly()))
}

/// Open `root`'s one changed file, which the working copy holds conflicted, from the
/// listing: it opens in the merge window, under `semantics`, with no diff window. Resolve it
/// for the left and check what each step leaves.
fn resolve_left(cx: &mut TestAppContext, root: &Path, rev: Option<String>, semantics: Semantics) {
    let started = open(cx, root, rev);
    assert_eq!(windows::<DiffWindow>(cx).len(), 0, "the merge window stands for the diff");
    let (merge, merging) = only_window::<MergeWindow>(cx);
    let found = cx.read(|cx| merging.read(cx).document().options().semantics);
    assert_eq!(found, semantics);
    assert_eq!(label(cx, merge, NOTICE_BANNER_ID), RESOLVE_HERE);

    click(cx, merge, pick_id(LEFT_PANE, FIRST_ROW));
    press(cx, merge, "secondary-q");
    assert_eq!(std::fs::read(root.join("a.txt")).expect("a.txt reads"), LEFT);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    // The merge window's end goes to the directory window, as the diff window's would.
    assert_eq!(started.finished.codes(), []);
    press(cx, started.window, "escape");
    assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn git_s_conflict_opens_in_the_merge_window_and_saves(cx: &mut TestAppContext) {
    let fixture = stopped();
    resolve_left(cx, fixture.root().as_std_path(), None, Semantics::Git);
}

#[gpui_kit::test]
fn a_cancelled_merge_leaves_the_conflict_and_goes_back_to_the_list(cx: &mut TestAppContext) {
    let fixture = stopped();
    let root = fixture.root().as_std_path();
    let started = open(cx, root, None);
    let (merge, _) = only_window::<MergeWindow>(cx);
    press(cx, merge, "secondary-w");
    assert_eq!(windows::<MergeWindow>(cx).len() + windows::<DiffWindow>(cx).len(), 0);
    assert_eq!(std::fs::read(root.join("a.txt")).expect("a.txt reads"), MARKERS);
    assert_eq!(started.finished.codes(), []);
    // It opens again.
    click(cx, started.window, file_id(0));
    assert_eq!(windows::<MergeWindow>(cx).len(), 1);
}

#[gpui_kit::test]
fn show_as_diff_and_show_as_merge_swap_the_views_in_one_window(cx: &mut TestAppContext) {
    let fixture = stopped();
    let started = open(cx, fixture.root().as_std_path(), None);
    let (merge, _) = only_window::<MergeWindow>(cx);
    click(cx, merge, SHOW_DIFF_ID);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0, "the diff takes the merge's place");
    let (diff, view) = only_window::<DiffWindow>(cx);
    assert_eq!(diff, merge, "one window");
    assert_eq!(text(cx, &view, Side::Right).as_bytes(), MARKERS);
    assert_eq!(read_only(cx, &view), [true, true], "the merge view owns the file");
    let title = cx.read(|cx| view.read(cx).title(Side::Right).clone());
    assert_eq!(label(cx, diff, markers_banner_id(Side::Right)), format!("{title}{SIDE_BANNER}"));
    assert!(!shows(cx, diff, RESOLVE_ID), "the merge view resolves it");

    click(cx, diff, SHOW_MERGE_ID);
    assert_eq!(windows::<DiffWindow>(cx).len(), 0);
    let (back, _) = only_window::<MergeWindow>(cx);
    assert_eq!(back, merge);
    assert_eq!(label(cx, merge, NOTICE_BANNER_ID), RESOLVE_HERE);
    // Each swap keeps the other view: the diff comes back as it was.
    click(cx, merge, SHOW_DIFF_ID);
    assert_eq!(only_window::<DiffWindow>(cx).1, view);
    assert_eq!(started.finished.codes(), []);
}

#[gpui_kit::test]
fn show_as_diff_compares_the_files_off_the_ui_thread(cx: &mut TestAppContext) {
    let fixture = stopped();
    open(cx, fixture.root().as_std_path(), None);
    let (merge, _) = only_window::<MergeWindow>(cx);
    act(cx, merge, |window, cx| {
        window.render_frame(cx);
        window.click(SHOW_DIFF_ID, cx);
        window.click(SHOW_DIFF_ID, cx);
    });
    assert_eq!(windows::<DiffWindow>(cx).len(), 0, "not compared yet");
    assert_eq!(windows::<MergeWindow>(cx).len(), 1, "the merge stays until then");
    cx.run_until_parked();
    assert_eq!(only_window::<DiffWindow>(cx).0, merge);
}

#[gpui_kit::test]
fn closing_the_diff_closes_the_window_as_the_merge_view_would(cx: &mut TestAppContext) {
    let fixture = stopped();
    let root = fixture.root().as_std_path();
    let started = open(cx, root, None);
    let (merge, _) = only_window::<MergeWindow>(cx);
    click(cx, merge, SHOW_DIFF_ID);
    press(cx, merge, "secondary-w");
    assert_eq!(windows::<MergeWindow>(cx).len() + windows::<DiffWindow>(cx).len(), 0);
    assert_eq!(std::fs::read(root.join("a.txt")).expect("a.txt reads"), MARKERS);
    assert_eq!(started.finished.codes(), [], "the list window comes back");
}

#[gpui_kit::test]
fn closing_the_diff_over_unsaved_picks_asks_in_the_merge_view(cx: &mut TestAppContext) {
    let fixture = stopped();
    open(cx, fixture.root().as_std_path(), None);
    let (merge, _) = only_window::<MergeWindow>(cx);
    click(cx, merge, pick_id(LEFT_PANE, FIRST_ROW));
    click(cx, merge, SHOW_DIFF_ID);
    press(cx, merge, "secondary-w");
    assert!(cx.has_pending_prompt(), "the pick is unsaved");
    assert_eq!(windows::<DiffWindow>(cx).len(), 0, "the merge view asks");
    assert_eq!(windows::<MergeWindow>(cx).len(), 1);
}

#[gpui_kit::test]
fn a_conflict_that_cannot_open_shows_its_markers_and_says_why(cx: &mut TestAppContext) {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", BASE)]);
    // Markers that git holds no stages for, and that do not parse.
    fixture.write("a.txt", b"<<<<<<< ours\nleft\n");
    let started = open(cx, fixture.root().as_std_path(), None);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    let (diff, _) = only_window::<DiffWindow>(cx);
    assert_eq!(
        label(cx, diff, Work::Resolve.ids().text),
        "a.txt: line 1: the conflict is not closed"
    );
    assert!(shows(cx, diff, RESOLVE_ID), "Resolve tries again");
    press(cx, diff, "secondary-w");
    assert_eq!(windows::<DiffWindow>(cx).len(), 0);
    assert_eq!(started.finished.codes(), []);
}

/// Save `merge`'s conflict for the left while another git command holds the index of
/// `fixture`, quit from the alert, and give the reason it showed.
fn quit_unrecorded(
    cx: &mut TestAppContext,
    fixture: &vcs_git::testing::Fixture,
    merge: AnyWindowHandle,
) -> String {
    fixture.write(".git/index.lock", b"");
    click(cx, merge, pick_id(LEFT_PANE, FIRST_ROW));
    press(cx, merge, "secondary-q");
    let (_, reason) = cx.pending_prompt().expect("an alert says why");
    assert!(
        reason.starts_with("a.txt is written, but the repository did not record the save: "),
        "{reason}"
    );
    cx.simulate_prompt_answer("Quit");
    cx.run_until_parked();
    reason
}

/// Spec §6.2: Quit prints the reason on stderr.
#[gpui_kit::test]
fn a_merge_from_the_list_that_fails_tells_the_opener_of_the_list_why(cx: &mut TestAppContext) {
    let fixture = stopped();
    let started = open(cx, fixture.root().as_std_path(), None);
    let (merge, _) = only_window::<MergeWindow>(cx);
    let reason = quit_unrecorded(cx, &fixture, merge);
    assert_eq!(started.finished.problems(), [reason]);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    assert_eq!(started.finished.codes(), [], "the list stays open");
}

#[gpui_kit::test]
fn a_merge_from_the_resolve_button_that_fails_tells_the_opener_of_the_list_why(
    cx: &mut TestAppContext,
) {
    let fixture = stopped();
    fixture.write("a.txt", b"<<<<<<< ours\nleft\n");
    let started = open(cx, fixture.root().as_std_path(), None);
    let (diff, _) = only_window::<DiffWindow>(cx);
    fixture.write("a.txt", MARKERS);
    click(cx, diff, RESOLVE_ID);
    let (merge, _) = only_window::<MergeWindow>(cx);
    let reason = quit_unrecorded(cx, &fixture, merge);
    assert_eq!(started.finished.problems(), [reason]);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    assert_eq!(windows::<DiffWindow>(cx).len(), 1);
}

/// How the diff window goes while the merge window that it opened saves.
#[derive(Clone, Copy, Debug)]
enum Goes {
    /// The host removes the diff window.
    Removed,
    /// The host removes the merge window, then the user closes the diff window.
    Closed,
}

fn remove(cx: &mut TestAppContext, window: AnyWindowHandle) {
    window.update(cx, |_, window, _| window.remove_window()).expect("the window is open");
}

/// The save of the merge makes the file the same as `HEAD`, so the list has no file after it.
#[gpui_kit::test(iterations = 2)]
fn a_list_shows_the_save_of_a_merge_that_opened_from_a_diff(cx: &mut TestAppContext) {
    for goes in [Goes::Removed, Goes::Closed] {
        for steps in 0.. {
            let fixture = stopped();
            let root = fixture.root().as_std_path();
            fixture.write("a.txt", b"<<<<<<< ours\nleft\n");
            let started = open(cx, root, None);
            let (diff, _) = only_window::<DiffWindow>(cx);
            fixture.write("a.txt", MARKERS);
            click(cx, diff, RESOLVE_ID);
            let (merge, _) = only_window::<MergeWindow>(cx);
            click(cx, merge, pick_id(LEFT_PANE, FIRST_ROW));
            act(cx, merge, |window, cx| {
                window.render_frame(cx);
                window.press("secondary-s", cx);
            });
            let saving = (0..steps).all(|_| cx.executor().tick());
            match goes {
                Goes::Removed => remove(cx, diff),
                Goes::Closed => {
                    remove(cx, merge);
                    act(cx, diff, |window, cx| window.press("secondary-w", cx));
                }
            }
            cx.run_until_parked();
            assert_eq!(std::fs::read(root.join("a.txt")).expect("a.txt reads"), LEFT);
            assert_eq!(cx.windows(), [started.window], "{goes:?}, after {steps} steps");
            let listed = act(cx, started.window, |window, cx| {
                window.render_frame(cx);
                window.try_find(file_id(0)).is_some()
            });
            assert!(!listed, "{goes:?}, after {steps} steps");
            press(cx, started.window, "escape");
            assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
            if !saving {
                break;
            }
        }
    }
}

#[gpui_kit::test]
fn the_resolve_button_opens_a_merge_again_after_a_removal_of_the_first(cx: &mut TestAppContext) {
    let fixture = stopped();
    fixture.write("a.txt", b"<<<<<<< ours\nleft\n");
    let started = open(cx, fixture.root().as_std_path(), None);
    let (diff, _) = only_window::<DiffWindow>(cx);
    fixture.write("a.txt", MARKERS);
    for _ in 0..2 {
        click(cx, diff, RESOLVE_ID);
        let (merge, _) = only_window::<MergeWindow>(cx);
        merge.update(cx, |_, window, _| window.remove_window()).expect("the merge is open");
        cx.run_until_parked();
        assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    }
    press(cx, diff, "secondary-w");
    assert_eq!(windows::<DiffWindow>(cx).len(), 0);
    press(cx, started.window, "escape");
    assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn a_file_without_markers_opens_in_the_diff_window(cx: &mut TestAppContext) {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", BASE)]);
    fixture.stage(&[("a.txt", BASE)]);
    fixture.write("a.txt", LEFT);
    open(cx, fixture.root().as_std_path(), None);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    let (diff, _) = only_window::<DiffWindow>(cx);
    assert!(!shows(cx, diff, markers_banner_id(Side::Right)));
    assert!(!shows(cx, diff, RESOLVE_ID));
}

mod jj_repo {
    use super::*;
    use vcs_jj::testing::Fixture;

    #[gpui_kit::test]
    fn jj_s_conflict_opens_in_the_merge_window_and_saves(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [base, _, _] = fixture.three_way("a.txt", [BASE, LEFT, RIGHT]);
        fixture.check_out_to_disk();
        let root = fixture.root().as_std_path();
        resolve_left(cx, root, Some(base.commit), Semantics::Jj);
        let held = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
        assert_eq!(vcs::Repository::conflicts(&held).expect("the conflicts"), [""; 0]);
    }

    /// A merge working copy whose parents conflict at `a.txt`, one conflict between
    /// unchanged lines, the file on disk resolved as `a\nLR\nc\n`; the listing against the
    /// parents, its file clicked.
    fn resolved_on_disk(cx: &mut TestAppContext, fixture: &Fixture) -> Started<DirWindow> {
        fixture.three_way("a.txt", [b"a\nb\nc\n", b"a\nL\nc\n", b"a\nR\nc\n"]);
        fixture.check_out_to_disk();
        fixture.write("a.txt", b"a\nLR\nc\n");
        open(cx, fixture.root().as_std_path(), None)
    }

    #[gpui_kit::test]
    fn a_conflict_at_the_revision_opens_as_a_merge_of_the_working_copy_file(
        cx: &mut TestAppContext,
    ) {
        let fixture = Fixture::new();
        let started = resolved_on_disk(cx, &fixture);
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        let (merge, merging) = only_window::<MergeWindow>(cx);
        assert_eq!(
            crate::common::texts(cx, &merging),
            ("a\nLR\nc\n".to_owned(), "a\nLR\nc\n".to_owned())
        );
        // The diff it stands for names the sides.
        click(cx, merge, SHOW_DIFF_ID);
        let (diff, view) = only_window::<DiffWindow>(cx);
        let titles =
            cx.read(|cx| [Side::Left, Side::Right].map(|s| view.read(cx).title(s).clone()));
        assert_eq!(read_only(cx, &view), [true, true]);
        click(cx, diff, SHOW_MERGE_ID);
        assert_eq!(
            label(cx, merge, NOTICE_BANNER_ID),
            format!("Read-only: the conflict in {}, as {} resolved it", titles[0], titles[1])
        );
        press(cx, merge, "secondary-w");
        assert_eq!(windows::<MergeWindow>(cx).len(), 0);
        assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("a.txt"), b"a\nLR\nc\n");
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn markers_committed_as_text_open_in_the_diff_window(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        fixture.commit("markers", &[("a.txt", MARKERS)]);
        fixture.check_out_to_disk();
        fixture.write("a.txt", b"resolved\n");
        open(cx, fixture.root().as_std_path(), None);
        assert_eq!(windows::<MergeWindow>(cx).len(), 0, "they are text, not a conflict jj stores");
        let (diff, _) = only_window::<DiffWindow>(cx);
        assert!(shows(cx, diff, markers_banner_id(Side::Left)), "the left side holds markers");
    }
}
