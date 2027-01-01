//! Headless tests of the evolog window (spec §7.5.4): a change's versions, newest first, over
//! the change's edits since the selected version, each opening in the diff window, and the
//! exit code.

pub(crate) mod jj_repo {

    use crate::common::tool_window::{Kind, ROW_PADDING, assert_frame, assert_refresh};
    use crate::common::{
        act, bounds, click_and_wait as click, label, only_window, press_and_wait as press, windows,
    };
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use merge_app::ExitCode;
    use merge_app::diff_window::DiffWindow;
    use merge_app::dir_window::DirWindow;
    use merge_app::evolog_window::{
        self, EvologStart, EvologWindow, FILES_NOTE_ID, FILES_SUMMARY_ID, REFRESH_ID, SUMMARY_ID,
        file_id, version_id,
    };
    use merge_app::{MergeWindow, chip_id};
    use merge_core::diff::DiffOptions;
    use merge_core::diff2::Side;
    use merge_session::dir_diff::{Change, Content};
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture};

    /// The characters of an ID jj shows in a small repository: its shortest unique prefix,
    /// at least 8.
    const SHORT: usize = 8;

    /// `parent` holding `a.txt`, `child` on it adding `b.txt` as `x\n`; `parent` rewritten,
    /// which rebases `child`; then `child` edited to hold `b.txt` as `y\n`. Gives the child's
    /// versions, oldest first.
    pub(crate) fn edited_after_a_rebase(fixture: &Fixture) -> [Committed; 3] {
        let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
        let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"1\n"), ("b.txt", b"x\n")]);
        fixture.amend(&parent, &[("a.txt", b"0\n")]);
        let rebased = fixture.latest(&child);
        let edited = fixture.amend(&rebased, &[("a.txt", b"0\n"), ("b.txt", b"y\n")]);
        [child, rebased, edited]
    }

    pub(crate) type Started = crate::common::Started<EvologWindow>;

    /// The evolog window on `change`, recording the codes it exits with, once its list has
    /// landed.
    pub(crate) fn start(cx: &mut TestAppContext, fixture: &Fixture, change: &str) -> Started {
        let start = EvologStart {
            cwd: fixture.root().as_std_path().to_owned(),
            rev: Some(change.to_owned()),
            limit: None,
            listed: None,
            diff: DiffOptions::default(),
            settings: crate::common::settings(),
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
        // Selected, it says so where its files would be.
        click(cx, started.window, version_id(1));
        assert_eq!(label(cx, started.window, FILES_NOTE_ID), NO_DIFFERENCE);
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
    fn the_ids_of_all_the_versions_start_in_one_column(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        let mut lefts = Vec::new();
        act(cx, started.window, |window, cx| {
            window.render_frame(cx);
            lefts = (0..3)
                .map(|v| window.within(version_id(v)).find(chip_id(0)).bounds().left())
                .collect();
        });
        assert_eq!(lefts, [lefts[0]; 3]);
        // The mark of the current version is before the column.
        let row = bounds(cx, started.window, version_id(0));
        assert!(lefts[0] > row.left() + ROW_PADDING, "{lefts:?} in {row:?}");
    }

    const NO_DIFFERENCE: &str = "No difference from the current version";

    /// The files listed under the selected version: path, change and content.
    fn files(
        cx: &mut TestAppContext,
        view: &Entity<EvologWindow>,
    ) -> Vec<(String, Change, Content)> {
        cx.read(|cx| {
            view.read(cx)
                .files()
                .iter()
                .map(|f| (f.display_path(), f.change.clone(), f.content))
                .collect()
        })
    }

    #[gpui_kit::test]
    fn a_version_lists_the_change_s_own_edits_since_it_below(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        assert_eq!(
            label(cx, started.window, FILES_NOTE_ID),
            "Select a version to see what the change edited since"
        );
        // The oldest version: the rebase's edit to `a.txt` is taken out.
        click(cx, started.window, version_id(2));
        assert_eq!(
            files(cx, &started.view),
            [("b.txt".to_owned(), Change::Modified, Content::Text)]
        );
        let since = &child.commit[..SHORT];
        assert_eq!(label(cx, started.window, FILES_SUMMARY_ID), format!("1 file since {since}"));
        assert_eq!(windows::<DirWindow>(cx).len() + windows::<DiffWindow>(cx).len(), 0);
        assert_eq!(note(cx, &started.view), None);
    }

    /// The rows' marks are against the version listed on top, and the files must be too.
    #[gpui_kit::test]
    fn a_version_s_files_are_against_the_listed_current_version_after_it_moves(
        cx: &mut TestAppContext,
    ) {
        let fixture = Fixture::new();
        let [child, _, edited] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        fixture.amend(&edited, &[("a.txt", b"0\n"), ("b.txt", b"y\n"), ("c.txt", b"c\n")]);
        click(cx, started.window, version_id(2));
        assert_eq!(
            files(cx, &started.view),
            [("b.txt".to_owned(), Change::Modified, Content::Text)]
        );
    }

    #[gpui_kit::test]
    fn the_current_version_lists_no_files_and_says_so(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(0));
        assert_eq!(files(cx, &started.view), []);
        assert_eq!(label(cx, started.window, FILES_NOTE_ID), NO_DIFFERENCE);
    }

    #[gpui_kit::test]
    fn a_file_opens_both_versions_in_the_diff_window(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(2));
        click(cx, started.window, file_id(0));
        let (_, diff) = only_window::<DiffWindow>(cx);
        let texts = [Side::Left, Side::Right]
            .map(|side| cx.read(|cx| diff.read(cx).document().text(side).to_string()));
        assert_eq!(texts, ["x\n", "y\n"]);
        // A second file, or the same, brings it forward.
        click(cx, started.window, file_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 1);
    }

    /// `parent` holding `a.txt` as `1\n`, `child` on it as `2\n`; `parent` rewritten as
    /// `3\n`, which leaves `child` conflicted; the conflict resolved as `4\n`. Gives the
    /// child's versions, oldest first.
    fn resolved_after_a_rebase(fixture: &Fixture) -> [Committed; 3] {
        let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
        let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"2\n")]);
        fixture.amend(&parent, &[("a.txt", b"3\n")]);
        let conflicted = fixture.latest(&child);
        let resolved = fixture.amend(&conflicted, &[("a.txt", b"4\n")]);
        [child, conflicted, resolved]
    }

    #[gpui_kit::test]
    fn a_conflicted_version_opens_as_a_read_only_merge_of_its_resolution(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = resolved_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(1));
        click(cx, started.window, file_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0, "the merge window stands for the diff");
        let (merge, merging) = only_window::<MergeWindow>(cx);
        let sides: Vec<String> = cx.read(|cx| {
            let doc = merging.read(cx).document();
            doc.inputs().sides().iter().map(|side| side.content().to_owned()).collect()
        });
        assert_eq!(sides, ["3\n", "2\n"], "the conflict's sides");
        assert_eq!(crate::common::texts(cx, &merging), ("4\n".to_owned(), "4\n".to_owned()));
        press(cx, merge, "secondary-w");
        assert_eq!(windows::<MergeWindow>(cx).len() + windows::<DiffWindow>(cx).len(), 0);
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn enter_moves_to_the_files_and_escape_back(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, rebased, _] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        for _ in 0..3 {
            press(cx, started.window, "down");
        }
        press(cx, started.window, "enter");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0, "Enter on a version opens no window");
        press(cx, started.window, "enter");
        let (diff, _) = only_window::<DiffWindow>(cx);
        press(cx, diff, "secondary-w");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        assert_eq!(started.finished.codes(), [], "the run goes on");
        // Escape in the files goes back to the versions, where it closes the window.
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), []);
        // ↑ moves among the versions again.
        press(cx, started.window, "up");
        let since = &rebased.commit[..SHORT];
        assert_eq!(label(cx, started.window, FILES_SUMMARY_ID), format!("1 file since {since}"));
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_refresh_lists_each_version_s_files_against_the_new_current_one(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, _, edited] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(2));
        assert_eq!(
            files(cx, &started.view),
            [("b.txt".to_owned(), Change::Modified, Content::Text)]
        );
        // The change goes back to the oldest version's b.txt.
        fixture.amend(&edited, &[("a.txt", b"0\n"), ("b.txt", b"x\n")]);
        click(cx, started.window, REFRESH_ID);
        assert_eq!(commits(cx, &started.view).len(), 4);
        click(cx, started.window, version_id(3));
        assert_eq!(files(cx, &started.view), []);
        assert_eq!(label(cx, started.window, FILES_NOTE_ID), NO_DIFFERENCE);
    }

    #[gpui_kit::test]
    fn closing_the_diff_window_lets_another_file_open(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(2));
        click(cx, started.window, file_id(0));
        let (diff, _) = only_window::<DiffWindow>(cx);
        press(cx, diff, "secondary-w");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        click(cx, started.window, file_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn the_window_stays_open_while_its_diff_window_is(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let [child, ..] = edited_after_a_rebase(&fixture);
        let started = start(cx, &fixture, &child.change_id);
        click(cx, started.window, version_id(2));
        click(cx, started.window, file_id(0));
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
        assert_frame(cx, started.window, SUMMARY_ID, (REFRESH_ID, Kind::Icon), version_id(0));
        assert_refresh(cx, started.window, REFRESH_ID);
    }
}
