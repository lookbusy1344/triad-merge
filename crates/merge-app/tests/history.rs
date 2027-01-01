//! Headless tests of the history window (spec §7.5.2): a file's versions across jj's
//! operation log, each opening in the diff window against the version it replaced or the
//! working-copy file, a refresh
//! after the diff window closes, and the exit code.

pub(crate) mod jj_repo {

    use crate::common::tool_window::{
        FIRST_ROW, Kind, LIST_INSET, ROW_HEIGHT, assert_frame, assert_refresh,
        assert_row_icon_button,
    };
    use crate::common::{
        act, bounds, click_and_wait as click, is_selected, label, only_window,
        press_and_wait as press, tab_to, type_key, viewport_width, windows,
    };
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use merge_app::MergeWindow;
    use merge_app::diff_window::{DiffWindow, RESOLVE_ID, copy_id, markers_banner_id};
    use merge_app::history_window::{
        self, EMPTY_ID, HistoryStart, HistoryWindow, REFRESH_ID, SUMMARY_ID, compare_id, version_id,
    };
    use merge_app::window::{NOTICE_BANNER_ID, SHOW_DIFF_ID};
    use merge_app::{ExitCode, WindowSettings};
    use merge_core::diff2::Side;
    use merge_core::index::RegionIx;
    use merge_session::jj_native::VersionState;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::Fixture;

    const SHORT: usize = vcs_jj::SHORT_ID;

    /// A working copy on disk whose `a.txt` was snapshotted as `1\n`, then as `2\n`. Gives
    /// the two snapshots' operations, oldest first.
    pub(crate) fn edited() -> (Fixture, [String; 2]) {
        let fixture = Fixture::new();
        fixture.check_out_to_disk();
        let ops = [&b"1\n"[..], b"2\n"].map(|bytes| {
            std::fs::write(fixture.root().join("a.txt"), bytes).expect("a.txt is written");
            let mut repo = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
            vcs::Repository::snapshot(&mut repo).expect("the snapshot");
            fixture.operation_ids()[0].clone()
        });
        (fixture, ops)
    }

    pub(crate) type Started = crate::common::Started<HistoryWindow>;

    /// The history window on `a.txt` at `fixture`'s root, recording the codes it exits with,
    /// once its list has landed.
    pub(crate) fn start(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        limit: Option<usize>,
    ) -> Started {
        let start = HistoryStart {
            cwd: fixture.root().as_std_path().to_owned(),
            path: "a.txt".into(),
            limit,
            listed: None,
            settings: crate::common::settings(),
            discovery: merge_session::repository::Discovery::new(ConfigEnv::default()),
            watch: false,
        };
        crate::common::start_tool(cx, start, history_window::start)
    }

    /// `side`'s text and title in `view`.
    fn side(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> (String, String) {
        cx.read(|cx| {
            let view = view.read(cx);
            (view.document().text(side).to_string(), view.title(side).to_string())
        })
    }

    /// The listed versions' operations and states.
    fn listed(
        cx: &mut TestAppContext,
        view: &Entity<HistoryWindow>,
    ) -> Vec<(String, VersionState)> {
        cx.read(|cx| {
            view.read(cx).versions().iter().map(|v| (v.operation.clone(), v.state)).collect()
        })
    }

    fn note(cx: &mut TestAppContext, view: &Entity<HistoryWindow>) -> Option<String> {
        cx.read(|cx| view.read(cx).note().map(str::to_owned))
    }

    #[gpui_kit::test]
    fn a_listing_made_before_the_window_opens_shows_at_once_and_is_not_made_again(
        cx: &mut TestAppContext,
    ) {
        const NEWEST: Option<usize> = Some(1);
        let (fixture, _) = edited();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        // A tighter limit than the window's own, so a second listing would show.
        let listed = merge_session::jj_native::file_history(
            root,
            std::path::Path::new("a.txt"),
            NEWEST,
            &discovery,
        )
        .expect("the newest version lists");
        assert_eq!(listed.versions.len(), 1, "the newest version alone");
        let start = HistoryStart {
            cwd: root.to_owned(),
            path: "a.txt".into(),
            limit: None,
            listed: Some(listed.clone()),
            settings: WindowSettings::default(),
            discovery,
            watch: false,
        };
        let opening = cx.update(|cx| {
            crate::common::init(cx);
            history_window::start(start, crate::common::unrecorded(), cx)
        });
        let (_, view) = crate::common::opened(cx, opening);
        let shown =
            |cx: &mut TestAppContext| view.read_with(cx, |view, _| view.versions().to_vec());
        assert_eq!(shown(cx), listed.versions, "shown before any job runs");
        cx.run_until_parked();
        assert_eq!(shown(cx), listed.versions, "not listed again");
    }

    #[gpui_kit::test]
    fn the_window_lists_each_version_newest_first(cx: &mut TestAppContext) {
        let (fixture, [first, second]) = edited();
        let started = start(cx, &fixture, None);
        let versions = listed(cx, &started.view);
        let states: Vec<_> = versions.iter().map(|(_, state)| *state).collect();
        assert_eq!(states, [VersionState::File, VersionState::File, VersionState::Absent]);
        let ops: Vec<_> = versions.iter().take(2).map(|(op, _)| op.clone()).collect();
        assert_eq!(ops, [second, first]);
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        assert_eq!(note(cx, &started.view), None);
    }

    #[gpui_kit::test]
    fn a_limit_lists_the_newest_versions(cx: &mut TestAppContext) {
        let (fixture, [_, second]) = edited();
        let started = start(cx, &fixture, Some(1));
        assert_eq!(listed(cx, &started.view), [(second, VersionState::File)]);
    }

    #[gpui_kit::test]
    fn a_version_opens_on_what_it_changed_both_sides_read_only(cx: &mut TestAppContext) {
        let (fixture, [first, second]) = edited();
        // The file on disk plays no part.
        std::fs::remove_file(fixture.root().join("a.txt")).expect("a.txt is removed");
        let started = start(cx, &fixture, None);
        // The removal is the newest version.
        click(cx, started.window, version_id(1));
        let (diff, view) = &only_window::<DiffWindow>(cx);
        let title = |op: &str| format!("@ at operation {}", &op[..SHORT]);
        assert_eq!(side(cx, view, Side::Left), ("1\n".to_owned(), title(&first)));
        assert_eq!(side(cx, view, Side::Right), ("2\n".to_owned(), title(&second)));
        let read_only = [Side::Left, Side::Right].map(|side| {
            cx.read(|cx| view.read(cx).editor(side).read(cx).presentation().is_readonly())
        });
        assert_eq!(read_only, [true, true]);
        act(cx, *diff, |window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(RESOLVE_ID).is_none());
        });
    }

    #[gpui_kit::test]
    fn the_oldest_version_under_a_limit_opens_on_what_it_changed(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, Some(1));
        click(cx, started.window, version_id(0));
        let (_, view) = &only_window::<DiffWindow>(cx);
        assert_eq!(side(cx, view, Side::Left).0, "1\n");
        assert_eq!(side(cx, view, Side::Right).0, "2\n");
    }

    #[gpui_kit::test]
    fn compare_opens_a_version_against_the_working_copy(cx: &mut TestAppContext) {
        let (fixture, [first, _]) = edited();
        let started = start(cx, &fixture, None);
        click(cx, started.window, compare_id(1));
        assert!(is_selected(cx, started.window, version_id(1)));
        let (_, view) = &only_window::<DiffWindow>(cx);
        let title = format!("@ at operation {}", &first[..SHORT]);
        assert_eq!(side(cx, view, Side::Left), ("1\n".to_owned(), title));
        assert_eq!(side(cx, view, Side::Right).0, "2\n");
        let saves =
            cx.read(|cx| !view.read(cx).editor(Side::Right).read(cx).presentation().is_readonly());
        assert!(saves, "lines copied back save");
    }

    #[gpui_kit::test]
    fn space_compares_the_selected_version_with_the_working_copy(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        std::fs::write(fixture.root().join("a.txt"), b"3\n").expect("a.txt is written");
        let started = start(cx, &fixture, None);
        press(cx, started.window, "space");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0, "nothing is selected");
        for _ in 0..3 {
            press(cx, started.window, "down");
        }
        press(cx, started.window, "space");
        let (_, view) = &only_window::<DiffWindow>(cx);
        assert_eq!(side(cx, view, Side::Left).0, "1\n");
        assert_eq!(side(cx, view, Side::Right).0, "3\n");
    }

    /// `a.txt` conflicted in the working copy, one conflict between unchanged lines, then
    /// snapshotted as `resolved`.
    fn conflict_then(resolved: &[u8]) -> Fixture {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"a\nb\nc\n", b"a\nL\nc\n", b"a\nR\nc\n"]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), resolved).expect("a.txt is written");
        let mut repo = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
        vcs::Repository::snapshot(&mut repo).expect("the snapshot");
        fixture
    }

    /// The title of the version an operation wrote.
    fn title(op: &str) -> String {
        format!("@ at operation {}", &op[..SHORT])
    }

    #[gpui_kit::test]
    fn a_conflict_beside_the_version_that_resolved_it_opens_as_a_read_only_merge(
        cx: &mut TestAppContext,
    ) {
        let fixture = conflict_then(b"a\nLR\nc\n");
        let started = start(cx, &fixture, None);
        let ops: Vec<String> = listed(cx, &started.view).into_iter().map(|v| v.0).collect();
        click(cx, started.window, version_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0, "the merge window stands for the diff");
        let (merge, merging) = only_window::<MergeWindow>(cx);
        assert_eq!(
            crate::common::texts(cx, &merging),
            ("a\nLR\nc\n".to_owned(), "a\nLR\nc\n".to_owned())
        );
        let (conflicted, resolved) = (title(&ops[1]), title(&ops[0]));
        assert_eq!(
            label(cx, merge, NOTICE_BANNER_ID),
            format!("Read-only: the conflict in {conflicted}, as {resolved} resolved it")
        );
        // It closes at once, back to the history window.
        press(cx, merge, "secondary-w");
        assert_eq!(windows::<MergeWindow>(cx).len() + windows::<DiffWindow>(cx).len(), 0);
        assert_eq!(started.finished.codes(), []);
        // The list comes back, and another version opens.
        click(cx, started.window, version_id(0));
        assert_eq!(windows::<MergeWindow>(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn a_conflicted_version_compared_with_the_file_opens_as_a_merge_of_it(cx: &mut TestAppContext) {
        let fixture = conflict_then(b"a\nLR\nc\n");
        let started = start(cx, &fixture, None);
        let states: Vec<VersionState> =
            listed(cx, &started.view).into_iter().map(|v| v.1).collect();
        assert_eq!(states[..2], [VersionState::File, VersionState::Conflict]);
        click(cx, started.window, compare_id(1));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        let (_, merging) = only_window::<MergeWindow>(cx);
        assert_eq!(
            crate::common::texts(cx, &merging),
            ("a\nLR\nc\n".to_owned(), "a\nLR\nc\n".to_owned())
        );
    }

    #[gpui_kit::test]
    fn a_conflict_whose_neighbour_the_resolution_changed_stays_marked_and_says_why(
        cx: &mut TestAppContext,
    ) {
        let fixture = conflict_then(b"A\nLR\nc\n");
        let started = start(cx, &fixture, None);
        let ops: Vec<String> = listed(cx, &started.view).into_iter().map(|v| v.0).collect();
        click(cx, started.window, version_id(0));
        let (merge, merging) = only_window::<MergeWindow>(cx);
        assert_eq!(cx.read(|cx| merging.read(cx).document().unresolved()), 1);
        let (conflicted, resolved) = (title(&ops[1]), title(&ops[0]));
        assert_eq!(
            label(cx, merge, NOTICE_BANNER_ID),
            format!(
                "Read-only: the conflict in {conflicted}, as {resolved} resolved it, except \
                 conflicts with changed neighbouring lines"
            )
        );
    }

    #[gpui_kit::test]
    fn a_conflict_beside_a_later_conflict_opens_the_later_one(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"a\nb\nc\n", b"a\nL\nc\n", b"a\nR\nc\n"]);
        fixture.check_out_to_disk();
        // An edit inside the markers keeps the conflict, with another right side.
        let path = fixture.root().join("a.txt");
        let markers = std::fs::read_to_string(&path).expect("a.txt reads");
        assert!(markers.contains("\nR\n"), "{markers}");
        std::fs::write(&path, markers.replacen("\nR\n", "\nRR\n", 1)).expect("a.txt is written");
        let mut repo = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
        vcs::Repository::snapshot(&mut repo).expect("the snapshot");
        let started = start(cx, &fixture, None);
        let listed = listed(cx, &started.view);
        assert_eq!(
            listed[..2].iter().map(|v| v.1).collect::<Vec<_>>(),
            [VersionState::Conflict; 2]
        );
        click(cx, started.window, version_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        let (merge, merging) = only_window::<MergeWindow>(cx);
        let sides: Vec<String> = cx.read(|cx| {
            let doc = merging.read(cx).document();
            doc.inputs().sides().iter().map(|side| side.content().to_owned()).collect()
        });
        assert_eq!(sides, ["a\nL\nc\n", "a\nRR\nc\n"], "the later version's conflict");
        assert_eq!(cx.read(|cx| merging.read(cx).document().unresolved()), 1);
        assert_eq!(
            label(cx, merge, NOTICE_BANNER_ID),
            format!("Read-only: the conflict in {}", title(&listed[0].0))
        );
    }

    #[gpui_kit::test]
    fn a_conflicted_version_opens_as_a_merge_that_shows_its_diff(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        let started = start(cx, &fixture, None);
        assert_eq!(listed(cx, &started.view)[0].1, VersionState::Conflict);
        // The oldest version replaced none; it opens as a merge all the same.
        click(cx, started.window, version_id(0));
        let (merge, _) = only_window::<MergeWindow>(cx);
        click(cx, merge, SHOW_DIFF_ID);
        let (diff, view) = &only_window::<DiffWindow>(cx);
        let (text, title) = side(cx, view, Side::Right);
        assert!(text.starts_with("<<<<<<< "), "{text}");
        let banner = format!("{title} holds a conflict, shown here as its markers");
        assert_eq!(label(cx, *diff, markers_banner_id(Side::Right)), banner);
        act(cx, *diff, |window, _| assert!(window.try_find(RESOLVE_ID).is_none()));
        assert_eq!(*diff, merge, "the diff takes the merge's place");
        // Closing the diff ends the version's window, back to the list.
        press(cx, *diff, "secondary-w");
        assert_eq!(windows::<MergeWindow>(cx).len() + windows::<DiffWindow>(cx).len(), 0);
        // Against the working-copy file, conflicted now, the merge window resolves it.
        click(cx, started.window, compare_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        let (merge, merging) = only_window::<MergeWindow>(cx);
        let editable =
            cx.read(|cx| !merging.read(cx).result_editor().read(cx).presentation().is_readonly());
        assert!(editable, "the merge window resolves the file");
        assert_eq!(
            label(cx, merge, NOTICE_BANNER_ID),
            "a.txt holds a conflict, so it opens here to resolve"
        );
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn an_absent_version_opens_with_an_empty_left_side(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        click(cx, started.window, version_id(1));
        let (diff, view) = &only_window::<DiffWindow>(cx);
        let (text, title) = side(cx, view, Side::Left);
        assert_eq!(text, "");
        assert!(title.ends_with(" (no file)"), "{title}");
        // The oldest version replaced none.
        press(cx, *diff, "secondary-w");
        click(cx, started.window, version_id(2));
        let (_, view) = &only_window::<DiffWindow>(cx);
        assert_eq!(side(cx, view, Side::Left), (String::new(), "a.txt (no file)".to_owned()));
        assert_eq!(side(cx, view, Side::Right).0, "");
    }

    #[gpui_kit::test]
    fn a_version_copied_back_and_saved_restores_it_and_the_list_grows(cx: &mut TestAppContext) {
        let (fixture, ops) = edited();
        let started = start(cx, &fixture, None);
        click(cx, started.window, compare_id(1));
        let (diff, _) = only_window::<DiffWindow>(cx);
        click(cx, diff, copy_id(RegionIx::new(0), Side::Right));
        press(cx, diff, "secondary-s");
        press(cx, diff, "secondary-w");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        let on_disk = std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads");
        assert_eq!(on_disk, b"1\n");
        // The refresh snapshots the restored file: a new version at the top.
        let versions = listed(cx, &started.view);
        assert_eq!(versions.len(), 4, "{versions:?}");
        assert!(!ops.contains(&versions[0].0), "a new operation: {versions:?}");
        assert_eq!(versions[0].1, VersionState::File);
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn a_second_version_while_a_diff_window_is_open_opens_nothing(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        click(cx, started.window, version_id(1));
        let open: Vec<_> = windows::<DiffWindow>(cx).into_iter().map(|(w, _)| w).collect();
        assert_eq!(open.len(), 1);
        click(cx, started.window, version_id(0));
        let now: Vec<_> = windows::<DiffWindow>(cx).into_iter().map(|(w, _)| w).collect();
        assert_eq!(now, open);
    }

    #[gpui_kit::test]
    fn a_working_copy_file_gone_from_disk_says_why_and_opens_nothing(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        let file = fixture.root().join("a.txt");
        std::fs::remove_file(&file).expect("a.txt is removed");
        click(cx, started.window, compare_id(1));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        let said = note(cx, &started.view).expect("a note");
        let root = dunce::canonicalize(fixture.root()).expect("the root");
        let missing = root.join("a.txt");
        assert!(said.starts_with(&format!("cannot find {}: ", missing.display())), "{said}");
        // The window is free to open another version.
        std::fs::write(&file, b"3\n").expect("a.txt is written");
        click(cx, started.window, compare_id(1));
        assert_eq!(windows::<DiffWindow>(cx).len(), 1);
        assert_eq!(note(cx, &started.view), None);
    }

    #[gpui_kit::test]
    fn closing_the_window_ends_the_run_with_0(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        assert!(VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn closing_while_a_refresh_runs_waits_for_it_then_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        act(cx, started.window, TestWindowExt::render_frame);
        act(cx, started.window, |window, cx| window.click(REFRESH_ID, cx));
        // The refresh snapshots the working copy off the UI thread.
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(started.finished.codes(), []);
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn the_window_stays_open_while_its_diff_window_is(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        click(cx, started.window, version_id(1));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        assert_eq!(windows::<DiffWindow>(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn the_window_has_the_tool_window_frame(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        assert_frame(cx, started.window, SUMMARY_ID, (REFRESH_ID, Kind::Icon), version_id(0));
        assert_refresh(cx, started.window, REFRESH_ID);
    }

    #[gpui_kit::test]
    fn the_summary_counts_the_versions(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        let count = listed(cx, &started.view).len();
        assert_eq!(label(cx, started.window, SUMMARY_ID), format!("{count} versions"));
    }

    #[gpui_kit::test]
    fn escape_closes_the_window_and_ends_the_run_with_0(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert!(!cx.update(|cx| cx.windows().contains(&started.window)), "the window closed");
    }

    #[gpui_kit::test]
    fn each_version_is_a_row_across_the_list(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        let width = viewport_width(cx, started.window) - LIST_INSET - LIST_INSET;
        let [first, second] = [0, 1].map(|v| bounds(cx, started.window, version_id(v)));
        assert_eq!((first.size.width, first.size.height), (width, ROW_HEIGHT));
        assert_eq!(second.top(), first.bottom());
    }

    #[gpui_kit::test]
    fn the_compare_button_is_an_icon_at_the_row_end_named_as_its_tooltip(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, None);
        let name = "Compare with the current file";
        assert_row_icon_button(cx, started.window, version_id(0), compare_id(0), name);
    }

    #[gpui_kit::test]
    fn down_and_enter_open_the_selected_version(cx: &mut TestAppContext) {
        let (fixture, [first, _]) = edited();
        let started = start(cx, &fixture, None);
        press(cx, started.window, "down");
        press(cx, started.window, "down");
        assert!(is_selected(cx, started.window, version_id(1)));
        assert!(!is_selected(cx, started.window, version_id(0)));
        press(cx, started.window, "enter");
        let (_, view) = &only_window::<DiffWindow>(cx);
        let title = format!("@ at operation {}", &first[..SHORT]);
        assert_eq!(side(cx, view, Side::Right), ("1\n".to_owned(), title));
    }

    /// Enter on the button of a row is a click on it, and does not open the selected row.
    #[gpui_kit::test]
    fn the_enter_key_on_a_compare_button_compares_its_version(cx: &mut TestAppContext) {
        let (fixture, [first, _]) = edited();
        let started = start(cx, &fixture, None);
        press(cx, started.window, "down");
        tab_to(cx, started.window, compare_id(1));
        type_key(cx, started.window, "enter");
        let (_, view) = &only_window::<DiffWindow>(cx);
        let title = format!("@ at operation {}", &first[..SHORT]);
        assert_eq!(side(cx, view, Side::Left), ("1\n".to_owned(), title));
        assert_eq!(side(cx, view, Side::Right).0, "2\n");
        assert!(is_selected(cx, started.window, version_id(1)));
    }

    #[gpui_kit::test]
    fn an_empty_list_says_so_where_the_list_starts(cx: &mut TestAppContext) {
        let (fixture, _) = edited();
        let started = start(cx, &fixture, Some(0));
        assert_eq!(listed(cx, &started.view), []);
        assert_eq!(bounds(cx, started.window, EMPTY_ID).top(), FIRST_ROW);
    }
}
