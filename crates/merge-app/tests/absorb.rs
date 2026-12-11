//! Headless tests of the absorb window (spec §7.5.3): the working copy's hunks, each with
//! the commit it goes into, sent elsewhere or kept by a click, and written by Apply.

mod jj {

    use crate::common::tool_window::{BUTTON_HEIGHT, LIST_INSET, LIST_TOP, ROW_HEIGHT, SIDE};
    use crate::common::{
        act, bounds, click_and_wait as click, is_selected, label, only_window,
        press_and_wait as press, viewport_width, windows,
    };
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{App, Entity, TestAppContext, VisualTestContext};
    use merge_app::absorb_window::{
        self, APPLY_ID, AbsorbStart, AbsorbWindow, KEEP_ID, REFRESH_ID, SUMMARY_ID, UNDO_ID,
        destination_id, diff_id, hunk_id, lines_id,
    };
    use merge_app::diff_window::DiffWindow;
    use merge_app::{ExitCode, Typography, WindowSettings};
    use merge_core::diff::{DiffOptions, Whitespace};
    use merge_core::diff2::Side;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture, Held};

    const A_BEFORE: &[u8] = b"1\n2\n3\n4\n5\n";
    const A_AFTER: &[u8] = b"1\n2\nTHREE\n4\n5\n";
    const B_BEFORE: &[u8] = b"x\ny\nz\n";
    const B_AFTER: &[u8] = b"x\nY\nz\n";

    /// `one` writes `a.txt`, `two` on it writes `b.txt`; the working copy sits on `two`,
    /// checked out to disk, with one line of each file changed.
    fn stack() -> (Fixture, Committed, Committed) {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", A_BEFORE)]);
        let two = fixture.commit_merged(&[&one], "two", &[("b.txt", B_BEFORE)]);
        fixture.check_out(&[&two]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), A_AFTER).expect("a.txt is written");
        std::fs::write(fixture.root().join("b.txt"), B_AFTER).expect("b.txt is written");
        (fixture, one, two)
    }

    type Started = crate::common::Started<AbsorbWindow>;

    /// The absorb window at `fixture`'s root over every path, recording the codes it exits
    /// with, once its list has landed.
    fn start(cx: &mut TestAppContext, fixture: &Fixture) -> Started {
        start_with(cx, fixture, WindowSettings::default())
    }

    /// [`start`] with `settings`.
    fn start_with(cx: &mut TestAppContext, fixture: &Fixture, settings: WindowSettings) -> Started {
        start_reporting(cx, fixture, settings).0
    }

    /// What the window reported for the terminal.
    type Reports = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

    /// [`start_with`], recording the reports.
    fn start_reporting(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        settings: WindowSettings,
    ) -> (Started, Reports) {
        let start = AbsorbStart {
            cwd: fixture.root().as_std_path().to_owned(),
            paths: Vec::new(),
            into: None,
            listed: None,
            settings,
            discovery: merge_session::repository::Discovery::new(ConfigEnv::default()),
        };
        let reports = Reports::default();
        let record = std::rc::Rc::clone(&reports);
        let report = move |text: &str| record.borrow_mut().push(text.to_owned());
        let started = crate::common::start_tool(cx, start, |start, exit, cx| {
            absorb_window::start(start, report, exit, cx)
        });
        (started, reports)
    }

    #[gpui_kit::test]
    fn a_listing_made_before_the_window_opens_shows_at_once_and_is_not_made_again(
        cx: &mut TestAppContext,
    ) {
        const LIST_ONLY: bool = false;
        let (fixture, _, _) = stack();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        // Narrower paths than the window's own, so a second listing would show.
        let only_a = [std::path::PathBuf::from("a.txt")];
        let listed =
            merge_session::jj_native::absorb(root, &only_a, None, &[], LIST_ONLY, None, &discovery)
                .expect("a.txt's hunk lists");
        assert_eq!(listed.hunks.len(), 1, "a.txt's hunk alone");
        let start = AbsorbStart {
            cwd: root.to_owned(),
            paths: Vec::new(),
            into: None,
            listed: Some(listed.clone()),
            settings: WindowSettings::default(),
            discovery,
        };
        let opening = cx.update(|cx| {
            crate::common::init(cx);
            absorb_window::start(start, |_| {}, |_, _: &mut App| {}, cx)
        });
        let (_, view) = crate::common::opened(cx, opening);
        let shown = |cx: &mut TestAppContext| view.read_with(cx, |view, _| view.hunks().to_vec());
        assert_eq!(shown(cx), listed.hunks, "shown before any job runs");
        cx.run_until_parked();
        assert_eq!(shown(cx), listed.hunks, "not listed again");
    }

    /// Each hunk's path and the full ID of the commit it goes into now.
    fn targets(
        cx: &mut TestAppContext,
        view: &Entity<AbsorbWindow>,
    ) -> Vec<(String, Option<String>)> {
        cx.read(|cx| {
            let view = view.read(cx);
            view.hunks()
                .iter()
                .zip(view.targets())
                .map(|(hunk, target)| (hunk.path.to_string(), target.map(str::to_owned)))
                .collect()
        })
    }

    fn note(cx: &mut TestAppContext, view: &Entity<AbsorbWindow>) -> Option<String> {
        cx.read(|cx| view.read(cx).note().map(str::to_owned))
    }

    fn selected(cx: &mut TestAppContext, view: &Entity<AbsorbWindow>) -> Option<usize> {
        cx.read(|cx| view.read(cx).selected())
    }

    #[gpui_kit::test]
    fn the_window_lists_each_hunk_with_the_commit_that_wrote_its_lines(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        assert_eq!(
            targets(cx, &started.view),
            [("a.txt".to_owned(), Some(one.commit)), ("b.txt".to_owned(), Some(two.commit))]
        );
        let texts: Vec<_> = cx.read(|cx| {
            started
                .view
                .read(cx)
                .hunks()
                .iter()
                .map(|h| (h.before.clone(), h.after.clone()))
                .collect()
        });
        assert_eq!(
            texts,
            [(b"3\n".to_vec(), b"THREE\n".to_vec()), (b"y\n".to_vec(), b"Y\n".to_vec())]
        );
        assert_eq!(selected(cx, &started.view), None);
    }

    #[gpui_kit::test]
    fn the_working_copy_row_names_its_change_before_and_after_an_absorb(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        // jj shows a change by its first 8 letters (spec §6.5).
        let change = |fixture: &Fixture| fixture.working_copy_commit().change_id[..8].to_owned();
        assert_eq!(
            label(cx, started.window, KEEP_ID),
            format!("working copy {} (no description set)", change(&fixture))
        );
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        merge_session::jj_native::absorb(root, &[], None, &[], true, None, &discovery)
            .expect("another run absorbs the hunks");
        click(cx, started.window, REFRESH_ID);
        // It emptied the working copy, so a new change took its place.
        assert_eq!(
            label(cx, started.window, KEEP_ID),
            format!("working copy {} (no description set)", change(&fixture))
        );
    }

    #[gpui_kit::test]
    fn apply_sends_each_hunk_where_the_list_shows_and_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        click(cx, started.window, APPLY_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(*reports.borrow(), ["Absorbed 2 hunks into 2 commits."]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// A window whose Apply sent the one hunk of `a.txt` to commit `one`, which holds `2`
    /// where the hunk replaces `two`: a conflict there.
    fn conflicted(cx: &mut TestAppContext) -> (Fixture, Committed, Started, Reports) {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n")]);
        let two = fixture.commit_merged(&[&one], "two", &[("a.txt", b"1\ntwo\n3\n")]);
        fixture.check_out(&[&two]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), b"1\nTWO\n3\n").expect("written");
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        assert!(!has_undo(cx, &started), "nothing to undo before Apply");
        click(cx, started.window, hunk_id(0));
        click(cx, started.window, destination_id(1));
        click(cx, started.window, APPLY_ID);
        (fixture, one, started, reports)
    }

    fn has_undo(cx: &mut TestAppContext, started: &Started) -> bool {
        act(cx, started.window, |window, cx| {
            window.render_frame(cx);
            window.try_find(UNDO_ID).is_some()
        })
    }

    fn hunk_count(cx: &mut TestAppContext, started: &Started) -> usize {
        cx.read(|cx| started.view.read(cx).hunks().len())
    }

    #[gpui_kit::test]
    fn undo_puts_the_absorbed_hunk_back_and_lists_it_again(cx: &mut TestAppContext) {
        let (fixture, one, started, reports) = conflicted(cx);
        assert_eq!(hunk_count(cx, &started), 0);
        let [refresh, undo, apply] =
            [REFRESH_ID, UNDO_ID, APPLY_ID].map(|id| bounds(cx, started.window, id));
        assert!(refresh.right() < undo.left() && undo.right() < apply.left());
        click(cx, started.window, UNDO_ID);
        assert_eq!(fixture.latest(&one).commit, one.commit);
        assert_eq!(hunk_count(cx, &started), 1);
        assert_eq!(note(cx, &started.view).as_deref(), Some("The absorb is undone."));
        assert_eq!(reports.borrow()[1..], ["The absorb is undone."]);
        assert!(!has_undo(cx, &started), "one undo for one Apply");
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn undo_after_an_edit_is_refused_and_says_so(cx: &mut TestAppContext) {
        let (fixture, one, started, reports) = conflicted(cx);
        let absorbed = fixture.latest(&one).commit;
        std::fs::write(fixture.root().join("b.txt"), b"new\n").expect("written");
        click(cx, started.window, UNDO_ID);
        assert_eq!(fixture.latest(&one).commit, absorbed);
        assert_eq!(
            note(cx, &started.view).as_deref(),
            Some(
                "undoing the absorb: the repository changed since the absorb, which is not \
                 undone; see jj op log"
            )
        );
        assert_eq!(reports.borrow().len(), 1, "only Apply is reported");
    }

    #[gpui_kit::test]
    fn closing_while_undo_writes_waits_for_it_then_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, one, started, reports) = conflicted(cx);
        act(cx, started.window, TestWindowExt::render_frame);
        act(cx, started.window, |window, cx| window.click(UNDO_ID, cx));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(started.finished.codes(), []);
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(fixture.latest(&one).commit, one.commit);
        assert_eq!(reports.borrow()[1..], ["The absorb is undone."]);
    }

    #[gpui_kit::test]
    fn apply_that_leaves_a_new_conflict_says_so_and_stays_open(cx: &mut TestAppContext) {
        let (_fixture, one, started, reports) = conflicted(cx);
        let said = note(cx, &started.view).expect("a note");
        let conflict = format!("{} now has a conflict in a.txt.", &one.change_id[..8]);
        let lines: Vec<_> = said.lines().collect();
        assert_eq!(lines[..2], ["Absorbed 1 hunk into 1 commit.", conflict.as_str()]);
        assert_eq!(
            lines.last(),
            Some(&"Resolve with triad-merge stack, or undo the absorb with jj undo.")
        );
        assert_eq!(*reports.borrow(), [said]);
        assert_eq!(
            crate::common::role(cx, started.window, absorb_window::NOTE_ID),
            Some(gpui_kit::Role::Alert)
        );
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn apply_with_every_hunk_kept_does_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        for hunk in [0, 1] {
            click(cx, started.window, hunk_id(hunk));
            click(cx, started.window, KEEP_ID);
        }
        let before = fixture.operation_ids();
        click(cx, started.window, APPLY_ID);
        assert_eq!(fixture.operation_ids(), before);
        assert_eq!(*reports.borrow(), [""; 0]);
        assert_eq!(started.finished.codes(), []);
        // A hunk to move makes Apply work again.
        click(cx, started.window, hunk_id(0));
        click(cx, started.window, destination_id(1));
        click(cx, started.window, APPLY_ID);
        assert_eq!(*reports.borrow(), ["Absorbed 1 hunk into 1 commit. 1 hunk stays in @."]);
    }

    #[gpui_kit::test]
    fn apply_ends_the_run_with_a_hunk_s_diff_window_open(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        click(cx, started.window, diff_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 1);
        click(cx, started.window, APPLY_ID);
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_hunk_sent_to_another_commit_goes_there(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        // The destinations are children first: `two`, then `one`.
        click(cx, started.window, hunk_id(0));
        assert_eq!(selected(cx, &started.view), Some(0));
        click(cx, started.window, destination_id(0));
        assert_eq!(targets(cx, &started.view)[0].1.as_deref(), Some(two.commit.as_str()));
        // The next hunk is selected for the next choice.
        assert_eq!(selected(cx, &started.view), Some(1));
        click(cx, started.window, APPLY_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(*reports.borrow(), ["Absorbed 2 hunks into 1 commit."]);
    }

    #[gpui_kit::test]
    fn a_kept_hunk_stays_in_the_working_copy(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        click(cx, started.window, hunk_id(1));
        click(cx, started.window, KEEP_ID);
        assert_eq!(targets(cx, &started.view)[1].1, None);
        // The last hunk has no next one: the selection stays.
        assert_eq!(selected(cx, &started.view), Some(1));
        click(cx, started.window, APPLY_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_BEFORE.to_vec()));
        assert_eq!(
            fixture.held_in(&fixture.working_copy_commit(), "b.txt"),
            Held::File(B_AFTER.to_vec())
        );
        assert_eq!(*reports.borrow(), ["Absorbed 1 hunk into 1 commit. 1 hunk stays in @."]);
        // Absorbing into `one` rebased `two`: the next run sends the hunk into its new commit.
        let two_now = fixture.latest(&two).commit;
        let next = start(cx, &fixture);
        assert_eq!(targets(cx, &next.view), [("b.txt".to_owned(), Some(two_now))]);
    }

    #[gpui_kit::test]
    fn a_choice_without_a_selected_hunk_changes_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let before = targets(cx, &started.view);
        click(cx, started.window, KEEP_ID);
        click(cx, started.window, destination_id(1));
        assert_eq!(targets(cx, &started.view), before);
    }

    #[gpui_kit::test]
    fn apply_after_the_repository_moved_on_writes_nothing_and_says_so(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let started = start(cx, &fixture);
        let operation = fixture.operation_ids()[0].clone();
        // An edit snapshotted since the listing may renumber the hunks.
        std::fs::write(fixture.root().join("a.txt"), b"ONE\n2\nTHREE\n4\n5\n").expect("written");
        let mut repo = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
        vcs::Repository::snapshot(&mut repo).expect("the snapshot");
        click(cx, started.window, APPLY_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
        let short = &operation[..vcs_jj::SHORT_ID];
        assert_eq!(
            note(cx, &started.view),
            Some(format!(
                "checking the listing's operation: the repository changed since operation \
                 {short}; list the hunks again"
            ))
        );
        // The choices stay until a refresh lists the hunks again.
        assert_eq!(targets(cx, &started.view).len(), 2);
        click(cx, started.window, REFRESH_ID);
        let paths: Vec<_> = targets(cx, &started.view).into_iter().map(|(p, _)| p).collect();
        assert_eq!(paths, ["a.txt", "a.txt", "b.txt"]);
    }

    #[gpui_kit::test]
    fn closing_the_window_ends_the_run_with_0(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let started = start(cx, &fixture);
        assert!(VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
    }

    #[gpui_kit::test]
    fn closing_while_apply_writes_waits_for_the_write_then_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        act(cx, started.window, TestWindowExt::render_frame);
        act(cx, started.window, |window, cx| window.click(APPLY_ID, cx));
        // The write runs off the UI thread: the window stays until it lands.
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(started.finished.codes(), []);
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(*reports.borrow(), ["Absorbed 2 hunks into 2 commits."]);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
    }

    #[gpui_kit::test]
    fn the_window_has_the_tool_window_frame(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let hunk = bounds(cx, started.window, hunk_id(0));
        let width = viewport_width(cx, started.window);
        let summary = bounds(cx, started.window, SUMMARY_ID);
        assert_eq!(summary.left(), SIDE);
        let apply = bounds(cx, started.window, APPLY_ID);
        assert_eq!(apply.right(), width - SIDE);
        assert_eq!(apply.size.height, BUTTON_HEIGHT);
        assert!(bounds(cx, started.window, REFRESH_ID).right() < apply.left());
        assert_eq!((hunk.left(), hunk.top(), hunk.size.height), (LIST_INSET, LIST_TOP, ROW_HEIGHT));
        let commit = bounds(cx, started.window, KEEP_ID);
        assert_eq!(commit.top(), hunk.top());
        assert_eq!(commit.right(), width - LIST_INSET);
        assert_eq!(commit.size.height, ROW_HEIGHT);
    }

    #[gpui_kit::test]
    fn the_summary_counts_the_hunks(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, SUMMARY_ID), "2 hunks");
    }

    #[gpui_kit::test]
    fn escape_in_the_hunks_closes_the_window_and_writes_nothing(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let started = start(cx, &fixture);
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert!(!cx.update(|cx| cx.windows().contains(&started.window)), "the window closed");
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
    }

    #[gpui_kit::test]
    fn a_hunks_lines_take_the_editor_line_height(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let typography = Typography { size: gpui_kit::px(20.), ..Typography::default() };
        let line = typography.line_height();
        let settings = WindowSettings { typography, ..WindowSettings::default() };
        let started = start_with(cx, &fixture, settings);
        // `- 3` and `+ THREE`.
        assert_eq!(bounds(cx, started.window, lines_id(0)).size.height, line + line);
    }

    #[gpui_kit::test]
    fn the_keys_select_a_hunk_and_send_it_to_a_commit(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        press(cx, started.window, "down");
        assert_eq!(selected(cx, &started.view), Some(0));
        assert!(is_selected(cx, started.window, hunk_id(0)));
        // Enter moves to the commits, on the one the hunk goes into: `one`, the second.
        press(cx, started.window, "enter");
        assert!(is_selected(cx, started.window, destination_id(1)));
        press(cx, started.window, "up");
        assert!(is_selected(cx, started.window, destination_id(0)));
        press(cx, started.window, "enter");
        assert_eq!(targets(cx, &started.view)[0].1.as_deref(), Some(two.commit.as_str()));
        assert_eq!(selected(cx, &started.view), Some(1));
        assert!(!is_selected(cx, started.window, destination_id(0)));
        // Back in the hunks: Up selects the first hunk again.
        press(cx, started.window, "up");
        assert_eq!(selected(cx, &started.view), Some(0));
        assert_eq!(targets(cx, &started.view)[1].1.as_deref(), Some(two.commit.as_str()));
        assert_ne!(one.commit, two.commit);
    }

    #[gpui_kit::test]
    fn the_working_copy_tops_the_commits_newest_first(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        // `@` sits on `two`, which sits on `one`.
        let [at, two, one] = [KEEP_ID.into(), destination_id(0), destination_id(1)]
            .map(|id: gpui_kit::ElementId| bounds(cx, started.window, id));
        assert_eq!((two.top(), one.top()), (at.bottom(), two.bottom()));
    }

    /// Whether `@`, `two` and `one` are each marked as where the selected hunk goes.
    fn marked(cx: &mut TestAppContext, started: &Started) -> [bool; 3] {
        act(cx, started.window, TestWindowExt::render_frame);
        [KEEP_ID.into(), destination_id(0), destination_id(1)].map(|id: gpui_kit::ElementId| {
            act(cx, started.window, |window, _| window.find(id).checked() == Some(true))
        })
    }

    #[gpui_kit::test]
    fn the_commit_the_selected_hunk_goes_into_is_marked(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        assert_eq!(marked(cx, &started), [false; 3], "no hunk is selected");
        click(cx, started.window, hunk_id(0));
        assert_eq!(marked(cx, &started), [false, false, true], "a.txt's goes into `one`");
        // Keep it: the next hunk, which goes into `two`, is then selected.
        click(cx, started.window, KEEP_ID);
        assert_eq!(marked(cx, &started), [false, true, false]);
        click(cx, started.window, hunk_id(0));
        assert_eq!(marked(cx, &started), [true, false, false], "kept");
        // The keys move off the mark, which stays until Enter.
        press(cx, started.window, "enter");
        press(cx, started.window, "down");
        assert!(is_selected(cx, started.window, destination_id(0)));
        assert_eq!(marked(cx, &started), [true, false, false], "the choice stands");
    }

    #[gpui_kit::test]
    fn up_past_the_commits_reaches_the_working_copy(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        press(cx, started.window, "down");
        press(cx, started.window, "enter");
        for _ in 0..3 {
            press(cx, started.window, "up");
        }
        assert!(is_selected(cx, started.window, KEEP_ID));
        press(cx, started.window, "enter");
        assert_eq!(targets(cx, &started.view)[0].1, None);
    }

    #[gpui_kit::test]
    fn escape_leaves_the_commits_and_changes_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let before = targets(cx, &started.view);
        press(cx, started.window, "down");
        press(cx, started.window, "enter");
        press(cx, started.window, "up");
        press(cx, started.window, "escape");
        assert!(!is_selected(cx, started.window, destination_id(0)));
        assert_eq!(started.finished.codes(), [], "the window stays open");
        // The keys move through the hunks again.
        press(cx, started.window, "down");
        assert_eq!(selected(cx, &started.view), Some(1));
        assert_eq!(targets(cx, &started.view), before);
    }

    /// Ten lines with the second and the ninth changed: two hunks in one file.
    const FAR_BEFORE: &[u8] = b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
    const FAR_AFTER: &[u8] = b"1\nTWO\n3\n4\n5\n6\n7\n8\nNINE\n10\n";

    /// One commit writes `a.txt` as `before`; the working copy on it holds `after`.
    fn edited(before: &[u8], after: &[u8]) -> Fixture {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", before)]);
        fixture.check_out(&[&one]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), after).expect("a.txt is written");
        fixture
    }

    /// Each side's text and title in the one open diff window.
    fn compared(cx: &mut TestAppContext) -> [(String, String); 2] {
        let (_, view) = only_window::<DiffWindow>(cx);
        cx.read(|cx| {
            let view = view.read(cx);
            [Side::Left, Side::Right]
                .map(|side| (view.document().text(side).to_string(), view.title(side).to_string()))
        })
    }

    /// The left pane's bytes beside which the one open diff window marks the current
    /// difference.
    fn current(cx: &mut TestAppContext) -> Option<std::ops::Range<usize>> {
        let (window, view) = only_window::<DiffWindow>(cx);
        act(cx, window, TestWindowExt::render_frame);
        cx.run_until_parked();
        let bars = cx.read(|cx| view.read(cx).edge_bars(Side::Left, cx));
        assert!(bars.len() <= 1, "{bars:?}");
        bars.into_iter().next()
    }

    #[gpui_kit::test]
    fn a_hunk_s_button_opens_its_file_on_that_hunk(cx: &mut TestAppContext) {
        let fixture = edited(FAR_BEFORE, FAR_AFTER);
        let started = start(cx, &fixture);
        click(cx, started.window, diff_id(1));
        let sides = [(FAR_BEFORE, "@-"), (FAR_AFTER, "@")].map(|(text, title)| {
            (String::from_utf8(text.to_vec()).expect("text"), title.to_owned())
        });
        assert_eq!(compared(cx), sides);
        // `9` follows eight two-byte lines.
        assert_eq!(current(cx), Some(16..18));
        assert_eq!(selected(cx, &started.view), Some(1));
    }

    #[gpui_kit::test]
    fn a_double_click_on_a_hunk_or_its_lines_opens_it(cx: &mut TestAppContext) {
        for id in [hunk_id(1), lines_id(1)] {
            let fixture = edited(FAR_BEFORE, FAR_AFTER);
            let started = start(cx, &fixture);
            click(cx, started.window, id.clone());
            assert_eq!(selected(cx, &started.view), Some(1), "{id:?}");
            assert_eq!(windows::<DiffWindow>(cx).len(), 0, "one click on {id:?} selects");
            act(cx, started.window, |window, cx| window.double_click(id.clone(), cx));
            cx.run_until_parked();
            assert_eq!(current(cx), Some(16..18), "{id:?}");
            let (diff, _) = only_window::<DiffWindow>(cx);
            press(cx, diff, "secondary-w");
        }
    }

    #[gpui_kit::test]
    fn space_opens_the_selected_hunk_from_the_hunks_alone(cx: &mut TestAppContext) {
        let fixture = edited(FAR_BEFORE, FAR_AFTER);
        let started = start(cx, &fixture);
        press(cx, started.window, "space");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0, "no hunk is selected");
        press(cx, started.window, "down");
        press(cx, started.window, "enter");
        press(cx, started.window, "space");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0, "the commits hold the keys");
        press(cx, started.window, "escape");
        press(cx, started.window, "space");
        // `2` follows one two-byte line.
        assert_eq!(current(cx), Some(2..4));
    }

    #[gpui_kit::test]
    fn both_sides_of_a_hunk_s_diff_are_read_only(cx: &mut TestAppContext) {
        let fixture = edited(FAR_BEFORE, FAR_AFTER);
        let started = start(cx, &fixture);
        click(cx, started.window, diff_id(0));
        let (diff, view) = only_window::<DiffWindow>(cx);
        for side in [Side::Left, Side::Right] {
            let before = compared(cx);
            act(cx, diff, |window, cx| {
                let editor = view.read(cx).editor(side).clone();
                editor.update(cx, |state, cx| state.focus(window, cx));
            });
            press(cx, diff, "x");
            assert_eq!(compared(cx), before, "{side:?}");
        }
    }

    #[gpui_kit::test]
    fn closing_the_diff_window_keeps_the_choices(cx: &mut TestAppContext) {
        let (fixture, _, two) = stack();
        let started = start(cx, &fixture);
        click(cx, started.window, hunk_id(0));
        click(cx, started.window, destination_id(0));
        click(cx, started.window, diff_id(0));
        let (diff, _) = only_window::<DiffWindow>(cx);
        press(cx, diff, "secondary-w");
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        assert_eq!(targets(cx, &started.view)[0].1.as_deref(), Some(two.commit.as_str()));
        assert_eq!(selected(cx, &started.view), Some(0));
        assert_eq!(started.finished.codes(), [], "the run goes on");
        // The list takes the keys again, and another hunk opens.
        press(cx, started.window, "down");
        press(cx, started.window, "space");
        assert_eq!(compared(cx)[1].0, "x\nY\nz\n");
    }

    #[gpui_kit::test]
    fn one_diff_window_is_open_at_a_time_and_holds_the_absorb_window_open(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        click(cx, started.window, diff_id(0));
        let (first, _) = only_window::<DiffWindow>(cx);
        click(cx, started.window, diff_id(1));
        assert_eq!(only_window::<DiffWindow>(cx).0, first);
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn closing_while_a_hunk_loads_ends_the_run_without_its_window(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        act(cx, started.window, TestWindowExt::render_frame);
        act(cx, started.window, |window, cx| window.click(diff_id(0), cx));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(started.finished.codes(), []);
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
    }

    #[gpui_kit::test]
    fn a_hunk_shows_as_listed_after_the_file_changes_on_disk(cx: &mut TestAppContext) {
        let fixture = edited(FAR_BEFORE, FAR_AFTER);
        let started = start(cx, &fixture);
        std::fs::write(fixture.root().join("a.txt"), b"gone\n").expect("a.txt is written");
        click(cx, started.window, diff_id(1));
        assert_eq!(compared(cx)[1].0.as_bytes(), FAR_AFTER);
        assert_eq!(current(cx), Some(16..18));
    }

    #[gpui_kit::test]
    fn a_deleted_file_opens_with_an_empty_right_side(cx: &mut TestAppContext) {
        let fixture = edited(A_BEFORE, A_AFTER);
        std::fs::remove_file(fixture.root().join("a.txt")).expect("a.txt is removed");
        let started = start(cx, &fixture);
        click(cx, started.window, diff_id(0));
        assert_eq!(compared(cx)[1], (String::new(), "@ (no file)".to_owned()));
    }

    #[gpui_kit::test]
    fn a_whitespace_hunk_shows_though_the_settings_ignore_whitespace(cx: &mut TestAppContext) {
        let fixture = edited(b"1\n2\n3\n", b"1\n2 \n3\n");
        let diff_options = DiffOptions { whitespace: Whitespace::All, ..DiffOptions::default() };
        let settings = WindowSettings { diff_options, ..WindowSettings::default() };
        let started = start_with(cx, &fixture, settings);
        click(cx, started.window, diff_id(0));
        assert_eq!(current(cx), Some(2..4));
    }

    #[gpui_kit::test]
    fn a_hunk_that_is_not_text_says_why_and_opens_nothing(cx: &mut TestAppContext) {
        let fixture = edited(b"1\n2\n", b"1\n\0\x01\n");
        let started = start(cx, &fixture);
        click(cx, started.window, diff_id(0));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        let said = note(cx, &started.view).expect("a note");
        assert!(said.contains("a.txt"), "{said}");
        // The window is free to close.
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn the_diff_button_ends_at_the_row_s_padding_under_a_long_path(cx: &mut TestAppContext) {
        const PADDING: gpui_kit::Pixels = gpui_kit::px(8.);
        let fixture = Fixture::new();
        let path = format!("{}/a.txt", "directory".repeat(20));
        let one = fixture.commit_on(&[], "one", &[(path.as_str(), A_BEFORE)]);
        fixture.check_out(&[&one]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join(&path), A_AFTER).expect("the file is written");
        let started = start(cx, &fixture);
        let [row, button] = [hunk_id(0), diff_id(0)].map(|id| bounds(cx, started.window, id));
        assert_eq!(button.right(), row.right() - PADDING);
        assert_eq!(button.size.height, BUTTON_HEIGHT);
        assert_eq!(row.size.height, ROW_HEIGHT);
        assert_eq!(button.center().y, row.center().y);
        assert_eq!(label(cx, started.window, diff_id(0)), "Open in the diff window");
    }
}
