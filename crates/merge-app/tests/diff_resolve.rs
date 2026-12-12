//! Headless tests of conflict markers in the diff window (spec §6.1): the banners, and
//! Resolve, which opens the working-copy file's conflict in the merge window and comes back.

use std::path::Path;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::diff_window::{
    DiffWindow, RESOLVE_FAILED_ID, RESOLVE_ID, SHOW_MERGE_ID, markers_banner_id,
};
use merge_app::dir_window::{self, DirStart, DirWindow, Source, file_id};
use merge_app::window::pick_id;
use merge_app::{ExitCode, MergeWindow, WindowSettings};
use merge_core::diff::DiffOptions;
use merge_core::diff2::Side;
use merge_core::merge3::Semantics;
use merge_session::repository::Discovery;
use merge_view::rows::RowIx;
use vcs::testing::Entry;
use vcs_jj::config::ConfigEnv;

use crate::common::{
    Started, act, click_and_wait as click, label, only_window, press_and_wait as press, windows,
};
use gpui_kit::test::TestWindowExt as _;

const BASE: &[u8] = b"a\n";
const LEFT: &[u8] = b"left\n";
const RIGHT: &[u8] = b"right\n";
const MARKERS: &[u8] = b"<<<<<<< ours\nleft\n||||||| base\na\n=======\nright\n>>>>>>> theirs\n";
const FILE_BANNER: &str =
    "This file holds conflict markers. Resolve opens its sides in the merge window.";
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

/// The directory window on the changes against `rev` in the repository at `root`, with its
/// one file open in the diff window.
fn open(
    cx: &mut TestAppContext,
    root: &Path,
    rev: Option<String>,
) -> (Started<DirWindow>, AnyWindowHandle, Entity<DiffWindow>) {
    let start = DirStart {
        cwd: root.to_owned(),
        source: Source::Changes { rev },
        discovery: Discovery::new(ConfigEnv::default()),
        title: None,
        diff: DiffOptions::default(),
        listed: None,
        settings: WindowSettings::default(),
        watch: false,
    };
    let started = crate::common::start_tool(cx, start, dir_window::start);
    click(cx, started.window, file_id(0));
    let (diff, view) = only_window::<DiffWindow>(cx);
    (started, diff, view)
}

fn shows(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str) -> bool {
    act(cx, window, |window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
}

fn right_text(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> String {
    cx.read(|cx| view.read(cx).document().text(Side::Right).to_string())
}

/// Resolve the conflict of `root`'s one changed file for the left, from the diff window, and
/// check what each step leaves.
fn resolve_left(cx: &mut TestAppContext, root: &Path, rev: Option<String>, semantics: Semantics) {
    let (started, diff, view) = open(cx, root, rev);
    let banner = markers_banner_id(Side::Right);
    assert_eq!(label(cx, diff, banner), FILE_BANNER);
    assert!(!shows(cx, diff, markers_banner_id(Side::Left)), "the left side is whole");

    click(cx, diff, RESOLVE_ID);
    let (merge, merging) = only_window::<MergeWindow>(cx);
    let found = cx.read(|cx| merging.read(cx).document().options().semantics);
    assert_eq!(found, semantics);
    // Neither key ends the diff window while the merge window is open.
    press(cx, diff, "secondary-w");
    press(cx, diff, "secondary-q");
    assert_eq!(windows::<DiffWindow>(cx).len(), 1);
    assert_eq!(windows::<MergeWindow>(cx).len(), 1);

    click(cx, merge, pick_id(LEFT_PANE, FIRST_ROW));
    press(cx, merge, "secondary-q");
    crate::common::wait(cx, merge_app::diff_window::DIFF_DEBOUNCE);
    assert_eq!(std::fs::read(root.join("a.txt")).expect("a.txt reads"), LEFT);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    assert_eq!(right_text(cx, &view), "left\n", "the diff window reads the result");
    assert!(!shows(cx, diff, banner), "no conflict is left");

    // The diff window's own end goes to the directory window again.
    press(cx, diff, "secondary-w");
    assert_eq!(windows::<DiffWindow>(cx).len(), 0);
    assert_eq!(started.finished.codes(), []);
    press(cx, started.window, "escape");
    assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn resolve_opens_git_s_conflict_and_comes_back_to_the_diff(cx: &mut TestAppContext) {
    let fixture = stopped();
    resolve_left(cx, fixture.root().as_std_path(), None, Semantics::Git);
}

#[gpui_kit::test]
fn a_cancelled_merge_leaves_the_conflict_and_its_banner(cx: &mut TestAppContext) {
    let fixture = stopped();
    let (_started, diff, view) = open(cx, fixture.root().as_std_path(), None);
    click(cx, diff, RESOLVE_ID);
    let (merge, _) = only_window::<MergeWindow>(cx);
    press(cx, merge, "secondary-w");
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    assert_eq!(right_text(cx, &view).as_bytes(), MARKERS);
    assert!(shows(cx, diff, markers_banner_id(Side::Right)));
    // It opens again.
    click(cx, diff, RESOLVE_ID);
    assert_eq!(windows::<MergeWindow>(cx).len(), 1);
}

#[gpui_kit::test]
fn a_conflict_that_cannot_open_says_why_in_the_diff_window(cx: &mut TestAppContext) {
    let fixture = stopped();
    let root = fixture.root().as_std_path();
    let (_started, diff, _) = open(cx, root, None);
    // Another program resolved it since.
    std::fs::write(root.join("a.txt"), LEFT).expect("a.txt is written");
    click(cx, diff, RESOLVE_ID);
    assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    assert_eq!(
        label(cx, diff, RESOLVE_FAILED_ID),
        "a.txt has no conflict markers left in the working tree, so it looks resolved; mark it \
         resolved, or put its markers back to merge it again"
    );
    // The diff window still closes.
    press(cx, diff, "secondary-w");
    assert_eq!(windows::<DiffWindow>(cx).len(), 0);
}

#[gpui_kit::test]
fn a_file_without_markers_shows_no_banner(cx: &mut TestAppContext) {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", BASE)]);
    fixture.stage(&[("a.txt", BASE)]);
    fixture.write("a.txt", LEFT);
    let (_started, diff, _) = open(cx, fixture.root().as_std_path(), None);
    assert!(!shows(cx, diff, markers_banner_id(Side::Right)));
    assert!(!shows(cx, diff, RESOLVE_ID));
}

mod jj {
    use super::*;
    use vcs_jj::testing::Fixture;

    #[gpui_kit::test]
    fn resolve_opens_jj_s_conflict_and_comes_back_to_the_diff(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [base, _, _] = fixture.three_way("a.txt", [BASE, LEFT, RIGHT]);
        fixture.check_out_to_disk();
        let root = fixture.root().as_std_path();
        resolve_left(cx, root, Some(base.commit), Semantics::Jj);
        let held = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
        assert_eq!(vcs::Repository::conflicts(&held).expect("the conflicts"), [""; 0]);
    }

    /// A merge working copy whose parents conflict at `a.txt`, one conflict between
    /// unchanged lines, the file on disk resolved as `a\nLR\nc\n`; the diff window on it
    /// from the listing against the parents.
    fn resolved_on_disk(
        cx: &mut TestAppContext,
        fixture: &Fixture,
    ) -> (Started<DirWindow>, AnyWindowHandle, Entity<DiffWindow>) {
        fixture.three_way("a.txt", [b"a\nb\nc\n", b"a\nL\nc\n", b"a\nR\nc\n"]);
        fixture.check_out_to_disk();
        fixture.write("a.txt", b"a\nLR\nc\n");
        open(cx, fixture.root().as_std_path(), None)
    }

    fn merged_text(cx: &mut TestAppContext) -> (AnyWindowHandle, String) {
        let (merge, view) = only_window::<MergeWindow>(cx);
        let text = cx.read(|cx| view.read(cx).document().text());
        (merge, text)
    }

    #[gpui_kit::test]
    fn a_conflict_at_the_revision_shows_as_a_merge_of_the_working_copy_file(
        cx: &mut TestAppContext,
    ) {
        let fixture = Fixture::new();
        let (started, diff, view) = resolved_on_disk(cx, &fixture);
        let titles =
            cx.read(|cx| [Side::Left, Side::Right].map(|s| view.read(cx).title(s).clone()));
        assert!(!shows(cx, diff, RESOLVE_ID), "the right side holds no markers");
        click(cx, diff, SHOW_MERGE_ID);
        let (merge, text) = merged_text(cx);
        assert_eq!(text, "a\nLR\nc\n");
        assert_eq!(
            label(cx, merge, merge_app::window::NOTICE_BANNER_ID),
            format!("Read-only: the conflict in {}, as {} resolved it.", titles[0], titles[1])
        );
        press(cx, merge, "secondary-w");
        assert_eq!(windows::<MergeWindow>(cx).len(), 0);
        assert_eq!(right_text(cx, &view), "a\nLR\nc\n");
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn show_as_merge_takes_the_right_pane_s_unsaved_edits(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let (_started, diff, view) = resolved_on_disk(cx, &fixture);
        act(cx, diff, |window, cx| {
            view.read(cx).editor(Side::Right).clone().update(cx, |state, cx| {
                state.focus(window, cx);
                state.set_search_query("LR", false, cx);
                state.replace_all_search_matches("MINE", window, cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(right_text(cx, &view), "a\nMINE\nc\n");
        click(cx, diff, SHOW_MERGE_ID);
        assert_eq!(merged_text(cx).1, "a\nMINE\nc\n");
        assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("a.txt"), b"a\nLR\nc\n");
    }

    #[gpui_kit::test]
    fn a_file_at_the_revision_offers_no_merge_though_it_holds_markers(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        fixture.commit("markers", &[("a.txt", MARKERS)]);
        fixture.check_out_to_disk();
        fixture.write("a.txt", b"resolved\n");
        let (_started, diff, _) = open(cx, fixture.root().as_std_path(), None);
        assert!(shows(cx, diff, markers_banner_id(Side::Left)), "the left side holds markers");
        assert!(!shows(cx, diff, SHOW_MERGE_ID), "they are text, not a conflict jj stores");
    }
}
