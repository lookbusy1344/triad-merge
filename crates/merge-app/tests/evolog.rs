//! Headless tests of the evolog window (spec §7.5.4): a change's versions, newest first, each
//! opening the directory window on the change's edits since that version, and the exit code.

mod jj {

    use crate::common::tool_window::assert_frame;
    use crate::common::{act, click_and_wait as click, label, only_window, windows};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use merge_app::dir_window::{DirWindow, SUMMARY_ID as DIR_SUMMARY};
    use merge_app::evolog_window::{
        self, EvologStart, EvologWindow, NOTE_ID, REFRESH_ID, SUMMARY_ID, version_id,
    };
    use merge_app::{ExitCode, WindowSettings};
    use merge_core::diff::DiffOptions;
    use merge_session::dir_diff::{Change, Content};
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture};

    /// The characters of an ID jj shows in a small repository: its shortest unique prefix,
    /// at least 8.
    const SHORT: usize = 8;

    /// `parent` holding `a.txt`, `child` on it adding `b.txt` as `x\n`; `parent` rewritten,
    /// which rebases `child`; then `child` edited to hold `b.txt` as `y\n`. Gives the child's
    /// versions, oldest first.
    fn edited_after_a_rebase(fixture: &Fixture) -> [Committed; 3] {
        let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
        let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"1\n"), ("b.txt", b"x\n")]);
        fixture.amend(&parent, &[("a.txt", b"0\n")]);
        let rebased = fixture.latest(&child);
        let edited = fixture.amend(&rebased, &[("a.txt", b"0\n"), ("b.txt", b"y\n")]);
        [child, rebased, edited]
    }

    type Started = crate::common::Started<EvologWindow>;

    /// The evolog window on `change`, recording the codes it exits with, once its list has
    /// landed.
    fn start(cx: &mut TestAppContext, fixture: &Fixture, change: &str) -> Started {
        let start = EvologStart {
            cwd: fixture.root().as_std_path().to_owned(),
            rev: Some(change.to_owned()),
            limit: None,
            listed: None,
            diff: DiffOptions::default(),
            settings: WindowSettings::default(),
            discovery: merge_session::repository::Discovery::new(ConfigEnv::default()),
            watch: false,
        };
        crate::common::start_tool(cx, start, evolog_window::start)
    }

    fn commits(cx: &mut TestAppContext, view: &Entity<EvologWindow>) -> Vec<String> {
        cx.read(|cx| {
            view.read(cx).versions().iter().map(|v| v.commit.as_str().to_owned()).collect()
        })
    }

    fn note(cx: &mut TestAppContext, view: &Entity<EvologWindow>) -> Option<String> {
        cx.read(|cx| view.read(cx).note().map(str::to_owned))
    }

    #[gpui_kit::test]
    fn the_window_lists_the_change_s_versions_newest_first(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, rebased, edited] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        assert_eq!(commits(cx, &started.view), [edited.commit, rebased.commit, child.commit]);
        assert_eq!(label(cx, started.window, SUMMARY_ID), "3 versions");
        assert_eq!(windows::<DirWindow>(cx).len(), 0);
        assert_eq!(note(cx, &started.view), None);
    }

    /// The accessible name of each row, newest first.
    fn row_labels(cx: &mut TestAppContext, started: &Started) -> Vec<String> {
        let rows = commits(cx, &started.view).len();
        (0..rows).map(|v| label(cx, started.window, version_id(v))).collect()
    }

    #[gpui_kit::test]
    fn a_version_that_differs_in_no_file_is_muted_after_the_check(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, _, edited] = edited_after_a_rebase(&fixture);
        // A new description changes no file.
        let _ = fixture.describe_without_git_export(&edited, "edited");
        let started = start(cx, &fixture, &child.change_id);
        let unchanged: Vec<bool> =
            (0..4).map(|v| cx.read(|cx| started.view.read(cx).unchanged(v))).collect();
        assert_eq!(unchanged, [false, true, false, false]);
        let labels = row_labels(cx, &started);
        let marked: Vec<bool> = labels.iter().map(|l| l.ends_with(" (no changes)")).collect();
        assert_eq!(marked, [false, true, false, false], "{labels:?}");
        // Opening it still says why nothing opens.
        click(cx, started.window, version_id(1));
        assert_eq!(windows::<DirWindow>(cx).len(), 0);
        assert_eq!(
            note(cx, &started.view).as_deref(),
            Some("No difference from the current version.")
        );
    }

    #[gpui_kit::test]
    fn the_current_version_is_marked_current_or_at_for_the_working_copy(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        let labels = row_labels(cx, &started);
        assert!(labels[0].starts_with("current "), "{labels:?}");
        assert!(labels[1..].iter().all(|l| !l.starts_with("current ")), "{labels:?}");

        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), b"c\n").expect("c.txt is written");
        let at = start(cx, &fixture, "@");
        let labels = row_labels(cx, &at);
        assert!(labels[0].starts_with("working copy "), "{labels:?}");
        assert!(labels[1..].iter().all(|l| !l.starts_with("working copy ")), "{labels:?}");
    }

    #[gpui_kit::test]
    fn a_version_opens_the_change_s_own_edits_since_it(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        // The oldest version: the rebase's edit to `a.txt` is taken out.
        click(cx, started.window, version_id(2));
        let (window, dir) = &only_window::<DirWindow>(cx);
        let files: Vec<_> = cx.read(|cx| {
            dir.read(cx)
                .files()
                .iter()
                .map(|f| (f.display_path(), f.change.clone(), f.content))
                .collect()
        });
        assert_eq!(files, [("b.txt".to_owned(), Change::Modified, Content::Text)]);
        let since = &child.commit[..SHORT];
        assert_eq!(label(cx, *window, DIR_SUMMARY), format!("1 file since {since}"));
        assert_eq!(note(cx, &started.view), None);
    }

    #[gpui_kit::test]
    fn the_current_version_opens_no_window_and_says_so(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(0));
        assert_eq!(windows::<DirWindow>(cx).len(), 0);
        let shown = note(cx, &started.view);
        assert_eq!(shown.as_deref(), Some("No difference from the current version."));
        assert_eq!(label(cx, started.window, NOTE_ID), "No difference from the current version.");
    }

    #[gpui_kit::test]
    fn a_second_version_brings_the_open_directory_window_forward(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(2));
        click(cx, started.window, version_id(1));
        assert_eq!(windows::<DirWindow>(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn closing_the_directory_window_lets_another_version_open(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(2));
        let (dir, _) = only_window::<DirWindow>(cx);
        act(cx, dir, |window, cx| window.press("escape", cx));
        cx.run_until_parked();
        assert_eq!(windows::<DirWindow>(cx).len(), 0);
        assert_eq!(started.finished.codes(), [], "the run goes on");
        click(cx, started.window, version_id(1));
        assert_eq!(windows::<DirWindow>(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn the_window_stays_open_while_its_directory_window_is(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(2));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn closing_the_window_ends_the_run_with_0(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        assert!(VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_revision_naming_no_commit_shows_the_error(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, "none()");
        assert_eq!(commits(cx, &started.view), Vec::<String>::new());
        let shown = note(cx, &started.view).expect("an error");
        assert!(shown.contains("none()"), "{shown}");
    }

    #[gpui_kit::test]
    fn the_window_has_the_tool_window_frame(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        assert_frame(cx, started.window, SUMMARY_ID, REFRESH_ID, version_id(0));
    }
}
