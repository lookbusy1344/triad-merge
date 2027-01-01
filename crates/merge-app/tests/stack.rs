//! Headless tests of the stack window (spec §7.5.1): the conflicted jj commits, each path
//! opening in the merge window, a refresh after each save, the preview, and the exit code.

pub(crate) mod jj_repo {

    use crate::common::tool_window::{
        FIRST_ROW, Kind, LIST_INSET, ROW_HEIGHT, assert_frame, assert_refresh,
    };
    use crate::common::{
        act, bounds, click_and_wait as click, click_bar_foot, is_selected, label,
        press_and_wait as press, stacked, viewport_width,
    };
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AnyWindowHandle, Entity, Role, TestAppContext, VisualTestContext};
    use merge_app::stack_window::{
        self, EMPTY_ID, LIST_ID, PREVIEW_ID, Preview, REFRESH_ID, SUMMARY_ID, StackStart,
        StackWindow, commit_id, path_id,
    };
    use merge_app::window::{inherited_pane_pill_id, inherited_pill_id};
    use merge_app::{ExitCode, MergeWindow, WindowSettings};
    use merge_core::document::MergeOptions;
    use merge_core::index::RegionIx;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture, Held};

    const SAVE: &str = "Save";
    const SHORT: usize = 8;
    /// `merge`'s place in the list: the oldest of three commits, listed last.
    const MERGE: usize = 2;

    fn short(id: &str) -> &str {
        &id[..SHORT]
    }

    pub(crate) type Started = crate::common::Started<StackWindow>;

    /// The stack window at `fixture`'s root on the default revset, recording the codes it
    /// exits with, once its list has landed.
    pub(crate) fn start(cx: &mut TestAppContext, fixture: &Fixture) -> Started {
        start_on(cx, fixture, None)
    }

    /// [`start`] on `revset`.
    fn start_on(cx: &mut TestAppContext, fixture: &Fixture, revset: Option<&str>) -> Started {
        let start = StackStart {
            cwd: fixture.root().as_std_path().to_owned(),
            revset: revset.map(str::to_owned),
            options: MergeOptions::default(),
            listed: None,
            settings: crate::common::settings(),
            discovery: merge_session::repository::Discovery::new(ConfigEnv::default()),
        };
        crate::common::start_tool(cx, start, stack_window::start)
    }

    /// Each open merge window.
    fn merge_windows(cx: &mut TestAppContext) -> Vec<AnyWindowHandle> {
        cx.update(|cx| {
            cx.windows()
                .into_iter()
                .filter(|w| {
                    w.downcast::<Root>()
                        .and_then(|root| root.read(cx).ok())
                        .is_some_and(|root| root.view().clone().downcast::<MergeWindow>().is_ok())
                })
                .collect()
        })
    }

    /// The listed commits' change IDs, shortened, each with its paths and their inherited
    /// marks.
    fn listed(
        cx: &mut TestAppContext,
        view: &Entity<StackWindow>,
    ) -> Vec<(String, Vec<(String, bool)>)> {
        cx.read(|cx| {
            view.read(cx)
                .commits()
                .iter()
                .map(|c| {
                    let change = c.change.change_id.clone().expect("jj names the change");
                    let paths =
                        c.paths.iter().map(|p| (p.path.to_string(), p.inherited())).collect();
                    (short(&change).to_owned(), paths)
                })
                .collect()
        })
    }

    #[gpui_kit::test]
    fn a_listing_made_before_the_window_opens_shows_at_once_and_is_not_made_again(
        cx: &mut TestAppContext,
    ) {
        let (fixture, merge, _) = stacked();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        // A narrower revset than the window's own, so a second listing would show.
        let listed = merge_session::jj_native::stacked(root, Some(&merge.commit), &discovery)
            .expect("the merge lists");
        assert_eq!(listed.commits.len(), 1, "the merge alone");
        let start = StackStart {
            cwd: root.to_owned(),
            revset: None,
            options: MergeOptions::default(),
            listed: Some(listed.clone()),
            settings: WindowSettings::default(),
            discovery,
        };
        let opening = cx.update(|cx| {
            crate::common::init(cx);
            stack_window::start(start, crate::common::unrecorded(), cx)
        });
        let (window, view) = crate::common::opened(cx, opening);
        let shown = |cx: &mut TestAppContext| view.read_with(cx, |view, _| view.commits().to_vec());
        assert_eq!(shown(cx), listed.commits, "shown before any job runs");
        cx.run_until_parked();
        assert_eq!(shown(cx), listed.commits, "not listed again");
        click(cx, window, REFRESH_ID);
        assert_eq!(shown(cx).len(), MERGE + 1, "a refresh lists the window's revset");
    }

    #[gpui_kit::test]
    fn the_window_lists_the_conflicted_commits_newest_first(cx: &mut TestAppContext) {
        let (fixture, merge, child) = stacked();
        let wc = fixture.working_copy_commit();
        let started = start(cx, &fixture);
        let a = |inherited| vec![("a.txt".to_owned(), inherited)];
        assert_eq!(
            listed(cx, &started.view),
            [
                (short(&wc.change_id).to_owned(), a(true)),
                (short(&child.change_id).to_owned(), a(true)),
                (short(&merge.change_id).to_owned(), a(false)),
            ]
        );
        assert_eq!(merge_windows(cx), []);
    }

    #[gpui_kit::test]
    fn a_path_opens_its_conflict_and_a_save_lists_the_commits_again(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(MERGE, 0));
        let [merging] = merge_windows(cx)[..] else { panic!("one merge window") };
        press(cx, merging, "secondary-alt-down");
        press(cx, merging, "secondary-1");
        press(cx, merging, "secondary-q");
        cx.simulate_prompt_answer(SAVE);
        cx.run_until_parked();
        assert_eq!(merge_windows(cx), []);
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            Held::File(b"left\n".to_vec())
        );
        // The descendants inherited the conflict and lose it with it.
        assert_eq!(listed(cx, &started.view), []);
        let note = cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        assert_eq!(note, Some(format!("Resolved a.txt in {}", short(&merge.change_id))));
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn a_right_click_on_a_commit_s_chip_copies_its_change_id_or_its_commit_id_in_full(
        cx: &mut TestAppContext,
    ) {
        let (fixture, merge, _) = stacked();
        let started = start(cx, &fixture);
        let copied = crate::common::copied_from_menu(
            cx,
            started.window,
            Some(&commit_id(MERGE)),
            &merge_app::chip_id(0),
            2,
        );
        assert_eq!(
            copied,
            [
                ("Copy Change ID".to_owned(), merge.change_id.clone()),
                ("Copy Commit ID".to_owned(), merge.commit.clone()),
            ]
        );
    }

    /// A menu row (`docs/STYLE.md` § Controls).
    const MENU_ROW_HEIGHT: gpui_kit::Pixels = gpui_kit::px(20.);

    #[gpui_kit::test]
    fn a_chip_s_menu_has_the_compact_rows_of_a_menu(cx: &mut TestAppContext) {
        let (fixture, _, _) = stacked();
        let started = start(cx, &fixture);
        act(cx, started.window, |window, cx| {
            window.render_frame(cx);
            window.within(commit_id(MERGE)).right_click(merge_app::chip_id(0), cx);
        });
        cx.run_until_parked();
        for row in 0..2_u64 {
            let row = gpui_kit::ElementId::Integer(row);
            assert_eq!(bounds(cx, started.window, row).size.height, MENU_ROW_HEIGHT);
        }
    }

    fn note(cx: &mut TestAppContext, started: &Started) -> Option<String> {
        cx.read(|cx| started.view.read(cx).note().map(str::to_owned))
    }

    /// What `read` gives of the one open merge window.
    fn merging<T>(cx: &mut TestAppContext, read: impl FnOnce(&MergeWindow) -> T) -> T {
        let windows = merge_windows(cx);
        assert_eq!(windows.len(), 1, "one merge window");
        let root = windows.first().and_then(AnyWindowHandle::downcast::<Root>).expect("a root");
        cx.read(|cx| {
            let view = root.read(cx).expect("the root").view().clone();
            let view = view.downcast::<MergeWindow>().expect("a merge window");
            read(view.read(cx))
        })
    }

    /// The banner of the one open merge window.
    fn banner(cx: &mut TestAppContext) -> Option<String> {
        merging(cx, |window| window.notice().map(ToString::to_string))
    }

    /// The conflict regions the one open merge window draws as inherited.
    fn inherited(cx: &mut TestAppContext) -> Vec<RegionIx> {
        merging(cx, |window| {
            let doc = window.document();
            doc.region_ixs().filter(|&r| window.inherited().contains(r)).collect()
        })
    }

    /// The inherited pill with id `id` in the one open merge window: its role and label.
    fn pill(
        cx: &mut TestAppContext,
        id: &gpui_kit::ElementId,
    ) -> Option<(Option<Role>, Option<String>)> {
        let windows = merge_windows(cx);
        assert_eq!(windows.len(), 1, "one merge window");
        let mut found = None;
        for window in windows {
            act(cx, window, |window, cx| {
                window.render_frame(cx);
                found =
                    window.try_find(id.clone()).map(|e| (e.role(), e.label().map(str::to_owned)));
            });
        }
        found
    }

    #[gpui_kit::test]
    fn an_inherited_path_draws_its_parent_s_conflict_as_inherited(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(1, 0));
        // a.txt holds one region: the conflict of left and right over a.
        let conflict = RegionIx::new(0);
        assert_eq!(inherited(cx), [conflict]);
        let shown = Some((Some(Role::Label), Some("inherited".to_owned())));
        assert_eq!(pill(cx, &inherited_pill_id(conflict)), shown);
        // The left and right panes, 0 and 1 with the base pane hidden, carry it too.
        assert_eq!(pill(cx, &inherited_pane_pill_id(0, conflict)), shown);
        assert_eq!(pill(cx, &inherited_pane_pill_id(1, conflict)), shown);
    }

    #[gpui_kit::test]
    fn a_picked_inherited_conflict_loses_its_pill(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(1, 0));
        let [merging] = merge_windows(cx)[..] else { panic!("one merge window") };
        press(cx, merging, "secondary-alt-down");
        press(cx, merging, "secondary-1");
        assert_eq!(pill(cx, &inherited_pill_id(RegionIx::new(0))), None);
        assert_eq!(pill(cx, &inherited_pane_pill_id(0, RegionIx::new(0))), None);
    }

    #[gpui_kit::test]
    fn a_conflict_that_arises_in_its_commit_draws_as_its_own(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(MERGE, 0));
        assert_eq!(inherited(cx), []);
        assert_eq!(pill(cx, &inherited_pill_id(RegionIx::new(0))), None);
        assert_eq!(pill(cx, &inherited_pane_pill_id(0, RegionIx::new(0))), None);
    }

    #[gpui_kit::test]
    fn an_inherited_path_opens_with_a_banner_naming_where_its_conflict_arises(
        cx: &mut TestAppContext,
    ) {
        let (fixture, merge, _) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(1, 0));
        let origin = short(&merge.change_id);
        assert_eq!(
            banner(cx),
            Some(format!("a.txt inherits its conflict from {origin}: resolve it there first"))
        );
        assert_eq!(note(cx, &started), None, "the stack window says nothing");
    }

    /// Open `child`'s `a.txt` from a list of `child` and `origin`, and give the banner.
    fn banner_from(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        child: &Committed,
        origin: &Committed,
    ) -> Option<String> {
        let revset = format!("{} | {}", child.commit, origin.commit);
        let started = start_on(cx, fixture, Some(&revset));
        click(cx, started.window, path_id(0, 0));
        banner(cx)
    }

    #[gpui_kit::test]
    fn the_banner_tells_a_divergent_origin_from_its_copies(cx: &mut TestAppContext) {
        let (fixture, merge, child) = stacked();
        fixture.divergent_copy(&merge, &[], "copy");
        // jj numbers the copies from the newest: `copy` is 0.
        let origin = format!("{}/1", short(&merge.change_id));
        assert_eq!(
            banner_from(cx, &fixture, &child, &merge),
            Some(format!("a.txt inherits its conflict from {origin}: resolve it there first"))
        );
    }

    #[gpui_kit::test]
    fn the_banner_names_a_hidden_origin_without_telling_to_resolve_it(cx: &mut TestAppContext) {
        /// Spec §7.5.1: the characters of the change ID before the commit ID.
        const BRIEF: usize = 4;
        let (fixture, ..) = stacked();
        let base = fixture.commit_on(&[], "other base", &[("a.txt", b"a\n")]);
        let left = fixture.commit_on(&[&base], "other left", &[("a.txt", b"left\n")]);
        let right = fixture.commit_on(&[&base], "other right", &[("a.txt", b"right\n")]);
        let hidden = fixture.commit_merged(&[&left, &right], "hidden", &[]);
        let heir = fixture.commit_merged(&[&hidden], "heir", &[]);
        fixture.amend(&hidden, &[("a.txt", b"merged\n")]);
        let origin = format!("{} {}", &hidden.change_id[..BRIEF], short(&hidden.commit));
        assert_eq!(
            banner_from(cx, &fixture, &heir, &hidden),
            Some(format!("a.txt inherits its conflict from {origin}"))
        );
    }

    #[gpui_kit::test]
    fn a_path_whose_conflict_arises_in_its_own_commit_opens_without_a_banner(
        cx: &mut TestAppContext,
    ) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(MERGE, 0));
        assert_eq!(banner(cx), None);
    }

    #[gpui_kit::test]
    fn a_conflict_from_outside_the_list_opens_without_a_banner(cx: &mut TestAppContext) {
        let (fixture, _, child) = stacked();
        let started = start_on(cx, &fixture, Some(&format!("{}::", child.commit)));
        assert_eq!(listed(cx, &started.view).len(), 2);
        click(cx, started.window, path_id(1, 0));
        assert_eq!(banner(cx), None);
    }

    #[gpui_kit::test]
    fn a_second_path_while_a_merge_window_is_open_opens_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(0, 0));
        let open = merge_windows(cx);
        assert_eq!(open.len(), 1);
        click(cx, started.window, path_id(1, 0));
        assert_eq!(merge_windows(cx), open);
    }

    #[gpui_kit::test]
    fn a_cancelled_merge_window_closes_and_the_list_stays(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        let before = listed(cx, &started.view);
        click(cx, started.window, path_id(0, 0));
        let [merging] = merge_windows(cx)[..] else { panic!("one merge window") };
        // Nothing changed, so Cancel ends the merge without asking.
        press(cx, merging, "secondary-w");
        cx.run_until_parked();
        assert_eq!(merge_windows(cx), []);
        assert_eq!(listed(cx, &started.view), before);
        assert_eq!(cx.read(|cx| started.view.read(cx).note().map(str::to_owned)), None);
    }

    #[gpui_kit::test]
    fn preview_shows_each_descendants_conflicts_and_writes_nothing(cx: &mut TestAppContext) {
        let (fixture, merge, child) = stacked();
        let wc = fixture.working_copy_commit();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(MERGE, 0));
        let [merging] = merge_windows(cx)[..] else { panic!("one merge window") };
        press(cx, merging, "secondary-alt-down");
        press(cx, merging, "secondary-1");
        let operations = fixture.operation_count();
        click(cx, started.window, PREVIEW_ID);
        let preview = cx.read(|cx| started.view.read(cx).preview().cloned());
        let Some(Preview::Done(rewrite)) = preview else {
            panic!("a finished preview, got {preview:?}")
        };
        assert!(rewrite.resolved);
        assert!(!rewrite.written);
        let effects: Vec<_> = rewrite
            .rewritten
            .iter()
            .map(|d| (d.change.change_id.clone(), d.before.len(), d.after.len()))
            .collect();
        assert_eq!(
            effects,
            [
                (Some(short(&child.change_id).to_owned()), 1, 0),
                (Some(short(&wc.change_id).to_owned()), 1, 0)
            ]
        );
        assert_eq!(fixture.held_in(&merge, "a.txt"), Held::Conflict);
        assert_eq!(fixture.operation_count(), operations);
    }

    #[gpui_kit::test]
    fn preview_needs_an_open_merge_window(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, PREVIEW_ID);
        assert_eq!(cx.read(|cx| started.view.read(cx).preview().cloned()), None);
    }

    #[gpui_kit::test]
    fn closing_the_window_ends_the_run_with_1_while_conflicts_are_left(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        assert!(VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Conflicts]);
    }

    /// jj's shortest conflict markers.
    const JJ_MARKER_LENGTH: usize = 7;

    #[gpui_kit::test]
    fn closing_while_a_refresh_runs_waits_for_its_list_and_exits_by_it(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let started = start(cx, &fixture);
        // Resolved outside the window: the refresh lists no commit.
        vcs_jj::JjRepository::discover(fixture.root())
            .expect("the repository")
            .with_config(ConfigEnv::default())
            .write_conflict(
                &vcs::CommitId::new(merge.commit.clone()),
                "a.txt".as_ref(),
                b"m\n",
                JJ_MARKER_LENGTH,
                false,
            )
            .expect("the resolution is written");
        act(cx, started.window, TestWindowExt::render_frame);
        act(cx, started.window, |window, cx| window.click(REFRESH_ID, cx));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(started.finished.codes(), []);
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn closing_the_window_after_every_conflict_resolves_ends_with_0(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(MERGE, 0));
        let [merging] = merge_windows(cx)[..] else { panic!("one merge window") };
        press(cx, merging, "secondary-alt-down");
        press(cx, merging, "secondary-1");
        press(cx, merging, "secondary-q");
        cx.simulate_prompt_answer(SAVE);
        cx.run_until_parked();
        assert!(VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn the_window_stays_open_while_its_merge_window_is(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        click(cx, started.window, path_id(0, 0));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        assert_eq!(merge_windows(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn the_window_has_the_tool_window_frame(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        assert_frame(cx, started.window, SUMMARY_ID, (PREVIEW_ID, Kind::Text), commit_id(0));
        assert_refresh(cx, started.window, REFRESH_ID);
        let refresh = bounds(cx, started.window, REFRESH_ID);
        assert!(refresh.right() < bounds(cx, started.window, PREVIEW_ID).left());
    }

    #[gpui_kit::test]
    fn the_summary_counts_the_commits(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        let count = listed(cx, &started.view).len();
        assert_eq!(label(cx, started.window, SUMMARY_ID), format!("{count} commits"));
    }

    #[gpui_kit::test]
    fn escape_closes_the_window_and_ends_the_run_with_1_while_conflicts_are_left(
        cx: &mut TestAppContext,
    ) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Conflicts]);
        assert!(!cx.update(|cx| cx.windows().contains(&started.window)), "the window closed");
    }

    #[gpui_kit::test]
    fn headings_and_paths_are_rows_across_the_list(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        let width = viewport_width(cx, started.window) - LIST_INSET - LIST_INSET;
        let heading = bounds(cx, started.window, commit_id(0));
        let path = bounds(cx, started.window, path_id(0, 0));
        assert_eq!((heading.size.width, heading.size.height), (width, ROW_HEIGHT));
        assert_eq!((path.size.width, path.size.height), (width, ROW_HEIGHT));
        assert_eq!(path.left(), LIST_INSET);
        assert_eq!(path.top(), heading.bottom());
    }

    /// In a list longer than its window, headings and paths keep their height, and a click at
    /// the foot of the scrollbar goes to the end.
    #[gpui_kit::test]
    fn the_rows_of_many_commits_keep_their_height_and_scroll(cx: &mut TestAppContext) {
        /// More commits than the window shows, each with a heading and a path.
        const MANY: usize = 20;
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n")]);
        let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n")]);
        let mut top = fixture.commit_merged(&[&left, &right], "merge", &[]);
        // `merge` and `@` are the other two.
        for _ in 2..MANY {
            top = fixture.commit_merged(&[&top], "child", &[]);
        }
        fixture.check_out(&[&top]);
        fixture.check_out_to_disk();
        let started = start(cx, &fixture);
        let heights: Vec<_> = (0..MANY)
            .map(|c| {
                let height = |cx: &mut _, id| bounds(cx, started.window, id).size.height;
                (height(cx, commit_id(c)), height(cx, path_id(c, 0)))
            })
            .collect();
        assert_eq!(heights, [(ROW_HEIGHT, ROW_HEIGHT); MANY]);
        click_bar_foot(cx, started.window, LIST_ID);
        let list = bounds(cx, started.window, LIST_ID);
        let row = bounds(cx, started.window, path_id(MANY - 1, 0));
        assert_eq!(row.bottom(), list.bottom() - LIST_INSET);
    }

    #[gpui_kit::test]
    fn down_selects_the_first_path_and_enter_opens_it(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        assert!(!is_selected(cx, started.window, path_id(0, 0)));
        press(cx, started.window, "down");
        assert!(is_selected(cx, started.window, path_id(0, 0)));
        assert_eq!(merge_windows(cx), []);
        press(cx, started.window, "enter");
        assert_eq!(merge_windows(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn the_selection_moves_across_commits_and_stops_at_either_end(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        // Three commits of one path each.
        for _ in 0..4 {
            press(cx, started.window, "down");
        }
        assert!(is_selected(cx, started.window, path_id(2, 0)));
        assert!(!is_selected(cx, started.window, path_id(0, 0)));
        for _ in 0..4 {
            press(cx, started.window, "up");
        }
        assert!(is_selected(cx, started.window, path_id(0, 0)));
        assert!(!is_selected(cx, started.window, path_id(2, 0)));
    }

    #[gpui_kit::test]
    fn up_with_nothing_selected_selects_the_last_path(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        press(cx, started.window, "up");
        assert!(is_selected(cx, started.window, path_id(2, 0)));
    }

    #[gpui_kit::test]
    fn enter_with_nothing_selected_opens_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start(cx, &fixture);
        press(cx, started.window, "enter");
        assert_eq!(merge_windows(cx), []);
    }

    #[gpui_kit::test]
    fn an_empty_list_says_so_where_the_list_starts(cx: &mut TestAppContext) {
        let (fixture, ..) = stacked();
        let started = start_on(cx, &fixture, Some("root()"));
        assert_eq!(listed(cx, &started.view), []);
        assert_eq!(bounds(cx, started.window, EMPTY_ID).top(), FIRST_ROW);
    }
}
