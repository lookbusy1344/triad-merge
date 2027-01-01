//! Headless tests of the absorb window (spec §7.5.3): the files of `@` beside the panes of
//! the current hunk's file and the commits. Each hunk goes into the commit that wrote its
//! lines, or into another commit or `@` by a click, a key or a menu, and Done writes the
//! choices.

pub(crate) mod jj_repo {

    use crate::common::tool_window::{
        BUTTON_HEIGHT, BUTTONS_RIGHT, ROW_HEIGHT, assert_refresh, assert_route_column, assert_title,
    };
    use crate::common::{
        act, bounds, bounds_in, click_and_wait as click, label, press_and_wait as press, shown,
        type_text, viewport_width,
    };
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use merge_app::absorb_window::{
        self, ADD_ID, AbsorbStart, AbsorbWindow, COMMITS_COUNT_ID, COMMITS_ID, CURRENT_ID, DONE_ID,
        HUNKS_ID, KEEP_ID, PLACEMENT_ID, REFRESH_ID, RESULT_ID, SAVE_ID, SKIPPED_ID, SUMMARY_ID,
        UNDO_ID, destination_id, new_commit_id, new_description_id, remove_id, saved_id,
    };
    use merge_app::diff_window::pane_id;
    use merge_app::file_list::{dot_id, file_id, rest_count_id};
    use merge_app::{ExitCode, WindowSettings};
    use merge_core::diff::{DiffOptions, Whitespace};
    use merge_core::diff2::Side;
    use merge_session::jj_native::AbsorbRequest;
    use vcs::testing::Entry;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture, Held};

    const A_BEFORE: &[u8] = b"1\n2\n3\n4\n5\n";
    const A_AFTER: &[u8] = b"1\n2\nTHREE\n4\n5\n";
    const B_BEFORE: &[u8] = b"x\ny\nz\n";
    const B_AFTER: &[u8] = b"x\nY\nz\n";

    /// `one` writes `a.txt`, `two` on it writes `b.txt`; the working copy sits on `two`,
    /// checked out to disk, with one line of each file changed.
    pub(crate) fn stack() -> (Fixture, Committed, Committed) {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", A_BEFORE)]);
        let two = fixture.commit_merged(&[&one], "two", &[("b.txt", B_BEFORE)]);
        fixture.check_out(&[&two]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), A_AFTER).expect("a.txt is written");
        std::fs::write(fixture.root().join("b.txt"), B_AFTER).expect("b.txt is written");
        (fixture, one, two)
    }

    pub(crate) type Started = crate::common::Started<AbsorbWindow>;

    /// The absorb window at `fixture`'s root over every path, recording the codes it exits
    /// with, once its list and first file have landed.
    pub(crate) fn start(cx: &mut TestAppContext, fixture: &Fixture) -> Started {
        start_with(cx, fixture, crate::common::settings())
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
        start_from(cx, fixture, settings, None)
    }

    /// [`start_reporting`], absorbing from the commit `from` names, or `@` without it.
    fn start_from(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        settings: WindowSettings,
        from: Option<&str>,
    ) -> (Started, Reports) {
        start_listing(cx, fixture, settings, from, None)
    }

    /// [`start`] with the destinations limited to `into`.
    fn start_into(cx: &mut TestAppContext, fixture: &Fixture, into: &str) -> Started {
        start_listing(cx, fixture, WindowSettings::default(), None, Some(into)).0
    }

    /// The absorb window from `from` into `into`, each as `--from` and `--into` give it.
    fn start_listing(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        settings: WindowSettings,
        from: Option<&str>,
        into: Option<&str>,
    ) -> (Started, Reports) {
        let start = AbsorbStart {
            json: false,
            notes: Vec::new(),
            cwd: fixture.root().as_std_path().to_owned(),
            paths: Vec::new(),
            into: into.map(str::to_owned),
            from: from.map(str::to_owned),
            listed: None,
            handed: None,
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

    /// The short change ID of `commit`, as jj shows it (spec §6.5).
    fn short(commit: &Committed) -> &str {
        &commit.change_id[..vcs_jj::SHORT_ID]
    }

    #[gpui_kit::test]
    fn a_listing_made_before_the_window_opens_shows_at_once_and_is_not_made_again(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _, _) = stack();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        // Narrower paths than the window's own, so a second listing would show.
        let only_a = [std::path::PathBuf::from("a.txt")];
        let listed =
            merge_session::jj_native::absorb(root, &only_a, &AbsorbRequest::default(), &discovery)
                .expect("a.txt's hunk lists");
        assert_eq!(listed.hunks.len(), 1, "a.txt's hunk alone");
        let start = AbsorbStart {
            json: false,
            notes: Vec::new(),
            cwd: root.to_owned(),
            paths: Vec::new(),
            into: None,
            from: None,
            listed: Some(listed.clone()),
            handed: None,
            settings: WindowSettings::default(),
            discovery,
        };
        let opening = cx.update(|cx| {
            crate::common::init(cx);
            absorb_window::start(start, |_| {}, crate::common::unrecorded(), cx)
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
                .zip(view.targets(cx))
                .map(|(hunk, target)| (hunk.path.to_string(), target.map(str::to_owned)))
                .collect()
        })
    }

    fn note(cx: &mut TestAppContext, view: &Entity<AbsorbWindow>) -> Option<String> {
        cx.read(|cx| view.read(cx).note().map(str::to_owned))
    }

    fn current(cx: &mut TestAppContext, view: &Entity<AbsorbWindow>) -> Option<usize> {
        cx.read(|cx| view.read(cx).current(cx))
    }

    /// The text and title of each pane of the file the window shows, left then right.
    fn panes(
        cx: &mut TestAppContext,
        view: &Entity<AbsorbWindow>,
    ) -> Option<[(String, String); 2]> {
        cx.read(|cx| {
            let diff = view.read(cx).shown_diff(cx)?.read(cx);
            Some(
                [Side::Left, Side::Right].map(|side| {
                    (diff.document().text(side).to_string(), diff.title(side).to_string())
                }),
            )
        })
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).expect("UTF-8")
    }

    /// The band behind `line`, from 0, of the shown file's `side` pane.
    fn band_at(
        cx: &mut TestAppContext,
        started: &Started,
        side: Side,
        line: usize,
    ) -> Option<gpui_kit::Hsla> {
        cx.read(|cx| {
            let view = started.view.read(cx);
            view.shown_diff(cx).expect("a file shows").read(cx).band_at(side, line, cx)
        })
    }

    /// The colour of target `target`, from 1, at the band opacity of the theme.
    fn target_band(cx: &mut TestAppContext, target: usize) -> gpui_kit::Hsla {
        use gpui_kit::component::ActiveTheme as _;
        let dark = cx.read(|cx| cx.theme().is_dark());
        // The band opacities of the default colours (spec §6.4).
        let alpha = if dark { 0.28 } else { 0.18 };
        gpui_kit::Hsla { a: alpha, ..absorb_window::COMMIT_COLOURS[target - 1] }
    }

    /// A press on the gutter mark beside `line`, from 0, of the shown file's `side` pane.
    fn click_mark(cx: &mut TestAppContext, started: &Started, side: Side, line: usize) {
        let editor = cx.read(|cx| {
            let view = started.view.read(cx);
            view.shown_diff(cx).expect("a file shows").read(cx).editor(side).clone()
        });
        editor.update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::GutterMarkClick {
                line,
                column: gpui_kit::base::input::GutterMarkColumn::Outer,
            });
        });
        cx.run_until_parked();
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
        assert_eq!(current(cx, &started.view), Some(0), "the window opens on the first hunk");
    }

    #[gpui_kit::test]
    fn the_panes_show_the_file_of_the_current_hunk_as_listed(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let at = format!("@ {}", &fixture.working_copy_commit().change_id[..vcs_jj::SHORT_ID]);
        assert_eq!(
            panes(cx, &started.view),
            Some([(text(A_BEFORE), "@-".to_owned()), (text(A_AFTER), at.clone())])
        );
        assert_eq!(label(cx, started.window, file_id(0)), "a.txt modified");
        // An edit after the listing does not show: the panes read the listed @.
        std::fs::write(fixture.root().join("b.txt"), b"gone\n").expect("b.txt is written");
        press(cx, started.window, "secondary-down");
        assert_eq!(current(cx, &started.view), Some(1));
        assert_eq!(
            panes(cx, &started.view),
            Some([(text(B_BEFORE), "@-".to_owned()), (text(B_AFTER), at)])
        );
    }

    #[gpui_kit::test]
    fn the_row_over_the_panes_names_the_current_hunk_and_its_commit(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, CURRENT_ID), format!("1 a.txt → {}", short(&one)));
        press(cx, started.window, "0");
        press(cx, started.window, "secondary-up");
        assert_eq!(label(cx, started.window, CURRENT_ID), "1 a.txt Stays in @");
    }

    #[gpui_kit::test]
    fn the_working_copy_row_names_its_change_before_and_after_an_absorb(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let change = |fixture: &Fixture| fixture.working_copy_commit().change_id[..8].to_owned();
        assert_eq!(
            label(cx, started.window, KEEP_ID),
            format!("working copy {} (no description set) · 0 hunks", change(&fixture))
        );
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        let apply = AbsorbRequest { apply: true, ..AbsorbRequest::default() };
        merge_session::jj_native::absorb(root, &[], &apply, &discovery)
            .expect("another run absorbs the hunks");
        click(cx, started.window, REFRESH_ID);
        // It emptied the working copy, so a new change took its place.
        assert_eq!(
            label(cx, started.window, KEEP_ID),
            format!("working copy {} (no description set) · 0 hunks", change(&fixture))
        );
    }

    #[gpui_kit::test]
    fn each_commit_row_starts_with_its_digit_and_counts_its_hunks(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        // Children first: `two`, then `one`.
        assert_eq!(
            label(cx, started.window, destination_id(0)),
            format!("1 {} two · 1 hunk", short(&two))
        );
        assert_eq!(
            label(cx, started.window, destination_id(1)),
            format!("2 {} one · 1 hunk", short(&one))
        );
    }

    #[gpui_kit::test]
    fn apply_sends_each_hunk_where_the_list_shows_and_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        click(cx, started.window, DONE_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(*reports.borrow(), ["Absorbed 2 hunks into 2 commits"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn enter_in_the_files_or_the_panes_applies(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        press(cx, started.window, "enter");
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(*reports.borrow(), ["Absorbed 2 hunks into 2 commits"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// A window whose Done sent the one hunk of `a.txt` to commit `one`, which holds `2`
    /// where the hunk replaces `two`: a conflict there.
    fn conflicted(cx: &mut TestAppContext) -> (Fixture, Committed, Started, Reports) {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n")]);
        let two = fixture.commit_merged(&[&one], "two", &[("a.txt", b"1\ntwo\n3\n")]);
        fixture.check_out(&[&two]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), b"1\nTWO\n3\n").expect("written");
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        assert!(undo_is_off(cx, &started, &reports), "nothing to undo before Done");
        assert_eq!(current(cx, &started.view), Some(0));
        press(cx, started.window, "2");
        click(cx, started.window, DONE_ID);
        (fixture, one, started, reports)
    }

    /// Whether Undo shows and a click on it changes nothing: no report and no note.
    fn undo_is_off(cx: &mut TestAppContext, started: &Started, reports: &Reports) -> bool {
        assert!(shown(cx, started.window, UNDO_ID), "Undo always shows");
        let before = (reports.borrow().len(), note(cx, &started.view));
        click(cx, started.window, UNDO_ID);
        before == (reports.borrow().len(), note(cx, &started.view))
    }

    fn hunk_count(cx: &mut TestAppContext, started: &Started) -> usize {
        cx.read(|cx| started.view.read(cx).hunks().len())
    }

    #[gpui_kit::test]
    fn undo_puts_the_absorbed_hunk_back_and_lists_it_again(cx: &mut TestAppContext) {
        let (fixture, one, started, reports) = conflicted(cx);
        assert_eq!(hunk_count(cx, &started), 0);
        let [refresh, undo, apply] =
            [REFRESH_ID, UNDO_ID, DONE_ID].map(|id| bounds(cx, started.window, id));
        assert!(refresh.right() < undo.left() && undo.right() < apply.left());
        click(cx, started.window, UNDO_ID);
        assert_eq!(fixture.latest(&one).commit, one.commit);
        assert_eq!(hunk_count(cx, &started), 1);
        assert_eq!(note(cx, &started.view).as_deref(), Some("The absorb is undone"));
        assert_eq!(reports.borrow()[1..], ["The absorb is undone"]);
        assert!(undo_is_off(cx, &started, &reports), "one undo for one Done");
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
        assert_eq!(reports.borrow().len(), 1, "only Done is reported");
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
        assert_eq!(reports.borrow()[1..], ["The absorb is undone"]);
    }

    #[gpui_kit::test]
    fn apply_that_leaves_a_new_conflict_says_so_and_stays_open(cx: &mut TestAppContext) {
        let (_fixture, one, started, reports) = conflicted(cx);
        // The window says it in one short line. The report on the terminal gives each path.
        assert_eq!(
            note(cx, &started.view),
            Some(format!("New conflict in {}: undo, or run triad-merge stack", short(&one)))
        );
        let conflict = format!("{} now has a conflict in a.txt", short(&one));
        let reported = reports.borrow()[0].clone();
        let lines: Vec<_> = reported.lines().collect();
        assert_eq!(lines[..2], ["Absorbed 1 hunk into 1 commit", conflict.as_str()]);
        assert_eq!(
            lines.last(),
            Some(&"Resolve with triad-merge stack, or undo the absorb with jj undo")
        );
        assert_eq!(reports.borrow().len(), 1);
        assert_eq!(
            crate::common::role(cx, started.window, absorb_window::NOTE_ID),
            Some(gpui_kit::Role::Alert)
        );
        // The tooltip and the accessible name give the whole report, with each commit.
        assert_eq!(crate::common::label(cx, started.window, absorb_window::NOTE_ID), reported);
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn apply_with_every_hunk_kept_does_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        // 0 keeps the current hunk and goes to the next.
        press(cx, started.window, "0");
        press(cx, started.window, "0");
        assert_eq!(targets(cx, &started.view).iter().filter(|(_, t)| t.is_some()).count(), 0);
        let before = fixture.operation_ids();
        click(cx, started.window, DONE_ID);
        assert_eq!(fixture.operation_ids(), before);
        assert_eq!(*reports.borrow(), [""; 0]);
        assert_eq!(started.finished.codes(), []);
        // A hunk to move makes Done work again.
        press(cx, started.window, "secondary-up");
        press(cx, started.window, "2");
        click(cx, started.window, DONE_ID);
        assert_eq!(*reports.borrow(), ["Absorbed 1 hunk into 1 commit\n1 hunk stays in @"]);
    }

    #[gpui_kit::test]
    fn a_click_on_a_commit_or_at_routes_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let before = targets(cx, &started.view);
        for id in [destination_id(0), destination_id(1), KEEP_ID.into()] {
            click(cx, started.window, id);
        }
        assert_eq!(targets(cx, &started.view), before);
        assert_eq!(current(cx, &started.view), Some(0));
    }

    #[gpui_kit::test]
    fn a_hunk_sent_to_another_commit_goes_there(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        // The destinations are children first: `two`, then `one`.
        press(cx, started.window, "1");
        assert_eq!(targets(cx, &started.view)[0].1.as_deref(), Some(two.commit.as_str()));
        assert_eq!(current(cx, &started.view), Some(1));
        click(cx, started.window, DONE_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(*reports.borrow(), ["Absorbed 2 hunks into 1 commit"]);
    }

    #[gpui_kit::test]
    fn a_kept_hunk_stays_in_the_working_copy(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        press(cx, started.window, "secondary-down");
        press(cx, started.window, "0");
        assert_eq!(targets(cx, &started.view)[1].1, None);
        // The last hunk has no next one: it stays current.
        assert_eq!(current(cx, &started.view), Some(1));
        click(cx, started.window, DONE_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_BEFORE.to_vec()));
        assert_eq!(
            fixture.held_in(&fixture.working_copy_commit(), "b.txt"),
            Held::File(B_AFTER.to_vec())
        );
        assert_eq!(*reports.borrow(), ["Absorbed 1 hunk into 1 commit\n1 hunk stays in @"]);
        // Absorbing into `one` rebased `two`: the next run sends the hunk into its new commit.
        let two_now = fixture.latest(&two).commit;
        let next = start(cx, &fixture);
        assert_eq!(targets(cx, &next.view), [("b.txt".to_owned(), Some(two_now))]);
    }

    #[gpui_kit::test]
    fn digit_keys_send_the_current_hunk_and_zero_keeps_it(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        press(cx, started.window, "1");
        assert_eq!(targets(cx, &started.view)[0].1.as_deref(), Some(two.commit.as_str()));
        assert_eq!(current(cx, &started.view), Some(1));
        // There are two commits: 3 does nothing.
        press(cx, started.window, "3");
        assert_eq!(targets(cx, &started.view)[1].1.as_deref(), Some(two.commit.as_str()));
        assert_eq!(current(cx, &started.view), Some(1));
        press(cx, started.window, "2");
        assert_eq!(targets(cx, &started.view)[1].1.as_deref(), Some(one.commit.as_str()));
        press(cx, started.window, "0");
        assert_eq!(targets(cx, &started.view)[1].1, None);
    }

    /// Ten lines with the second and the ninth changed: two hunks in one file.
    const FAR_BEFORE: &[u8] = b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
    const FAR_AFTER: &[u8] = b"1\nTWO\n3\n4\n5\n6\n7\n8\nNINE\n10\n";

    /// One commit writes `a.txt` as `before`; the working copy on it holds `after`.
    fn edited(before: &[u8], after: &[u8]) -> (Fixture, Committed) {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", before)]);
        fixture.check_out(&[&one]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), after).expect("a.txt is written");
        (fixture, one)
    }

    /// Select `bytes` in the `side` pane, then press `key`.
    fn press_on_selection(
        cx: &mut TestAppContext,
        started: &Started,
        side: Side,
        bytes: std::ops::Range<usize>,
        key: &str,
    ) {
        use gpui_kit::Focusable as _;
        let pane = cx.read(|cx| {
            let view = started.view.read(cx);
            view.shown_diff(cx).expect("a file shows").read(cx).editor(side).clone()
        });
        crate::common::act(cx, started.window, |window, cx| {
            pane.read(cx).focus_handle(cx).focus(window, cx);
        });
        pane.update(cx, |state, cx| state.set_selected_range(bytes, cx));
        cx.run_until_parked();
        press(cx, started.window, key);
    }

    #[gpui_kit::test]
    fn a_digit_of_an_existing_commit_on_a_selection_routes_the_whole_hunk(cx: &mut TestAppContext) {
        // One hunk: 2 becomes A and B. In @, A is bytes 2..4.
        let (fixture, one) = edited(b"1\n2\n3\n", b"1\nA\nB\n3\n");
        let started = start(cx, &fixture);
        // 0 keeps the selected line A in @. The other lines cannot stay with `one`, which
        // takes only whole hunks, so the whole hunk stays.
        press_on_selection(cx, &started, Side::Right, 2..3, "0");
        assert_eq!(targets(cx, &started.view), [("a.txt".to_owned(), None)]);
        press_on_selection(cx, &started, Side::Right, 2..3, "1");
        assert_eq!(targets(cx, &started.view), [("a.txt".to_owned(), Some(one.commit.clone()))]);
        assert_eq!(apply_blocked(cx, &started), None, "no hunk is divided");
    }

    #[gpui_kit::test]
    fn a_digit_of_a_new_commit_sends_the_selected_lines_and_the_rest_stays(
        cx: &mut TestAppContext,
    ) {
        // One hunk that `one` wrote: 2 becomes A and B. In @, A is bytes 2..4, B 4..6.
        let (fixture, one) = edited(b"1\n2\n3\n", b"1\nA\nB\n3\n");
        let started = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        // New commit 1 is target 2. It takes B; A and the removed 2 stay in @.
        press_on_selection(cx, &started, Side::Right, 4..5, "2");
        assert_eq!(current(cx, &started.view), Some(0), "the hunk stays current");
        assert_eq!(targets(cx, &started.view), [("a.txt".to_owned(), None)]);
        click(cx, started.window, new_description_id(1));
        type_text(cx, started.window, "Just B");
        cx.run_until_parked();
        click(cx, started.window, DONE_ID);
        let added = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "Just B")
            .expect("the new commit");
        assert_eq!(fixture.held_in(&added.commit, "a.txt"), Held::File(b"1\n2\nB\n3\n".to_vec()));
        assert_eq!(
            fixture.held_in(&fixture.latest(&one), "a.txt"),
            Held::File(b"1\n2\n3\n".to_vec())
        );
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.held_in(&at, "a.txt"), Held::File(b"1\nA\nB\n3\n".to_vec()));
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn shifted_digits_route_every_hunk_of_the_current_file(cx: &mut TestAppContext) {
        let (fixture, one) = edited(FAR_BEFORE, FAR_AFTER);
        let started = start(cx, &fixture);
        press(cx, started.window, "shift-0");
        let kept = vec![("a.txt".to_owned(), None); 2];
        assert_eq!(targets(cx, &started.view), kept);
        assert_eq!(current(cx, &started.view), Some(0), "the current hunk stays");
        press(cx, started.window, "shift-1");
        let sent = vec![("a.txt".to_owned(), Some(one.commit.clone())); 2];
        assert_eq!(targets(cx, &started.view), sent);
    }

    #[gpui_kit::test]
    fn a_click_on_a_dot_or_a_mark_sends_its_hunk_to_the_next_commit_then_to_at(
        cx: &mut TestAppContext,
    ) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        // a.txt's hunk goes into `one`, the last commit: the next is @, then `two`.
        let target = |cx: &mut TestAppContext| targets(cx, &started.view)[0].1.clone();
        click(cx, started.window, dot_id(0, 0));
        assert_eq!(target(cx), None);
        click(cx, started.window, dot_id(0, 0));
        assert_eq!(target(cx), Some(two.commit.clone()));
        // `THREE` is line 2 of @: its mark does the same.
        click_mark(cx, &started, Side::Right, 2);
        assert_eq!(target(cx), Some(one.commit.clone()));
        assert_eq!(current(cx, &started.view), Some(0), "the current hunk stays");
        // The marks stand on @ alone.
        click_mark(cx, &started, Side::Left, 2);
        assert_eq!(target(cx), Some(one.commit));
    }

    #[gpui_kit::test]
    fn a_dot_names_where_its_hunk_goes(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let started = start(cx, &fixture);
        assert_eq!(
            label(cx, started.window, dot_id(0, 0)),
            format!("Hunk 1 goes into {}", short(&one))
        );
        press(cx, started.window, "0");
        assert_eq!(label(cx, started.window, dot_id(0, 0)), "Hunk 1 stays in @");
    }

    #[gpui_kit::test]
    fn a_hunk_takes_the_colour_of_its_commit_on_the_at_side(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        // a.txt's hunk goes into `one`, the second commit; `THREE` is line 2.
        let second = Some(target_band(cx, 2));
        assert_eq!(band_at(cx, &started, Side::Right, 2), second);
        // 1 sends it into `two` and goes to b.txt's hunk; come back to a.txt.
        press(cx, started.window, "1");
        press(cx, started.window, "secondary-up");
        let first = Some(target_band(cx, 1));
        assert_eq!(band_at(cx, &started, Side::Right, 2), first);
    }

    /// The choices of the menu of the current hunk: each label, and whether it goes there.
    /// A menu item of a change: its label, and whether the change goes there.
    fn choice(label: String, checked: bool) -> (String, bool) {
        (label, checked)
    }

    fn change_choices(cx: &mut TestAppContext, started: &Started) -> Vec<(String, bool)> {
        cx.read(|cx| {
            let choices = started.view.read(cx).change_choices(cx);
            choices.into_iter().map(|choice| (choice.label.to_string(), choice.checked)).collect()
        })
    }

    #[gpui_kit::test]
    fn the_menu_of_a_hunk_offers_each_commit_and_at_with_its_own_checked(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        assert_eq!(
            change_choices(cx, &started),
            [
                choice(format!("Send to {}", short(&two)), false),
                choice(format!("Send to {}", short(&one)), true),
                choice("Keep in @".to_owned(), false),
            ]
        );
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
        click(cx, started.window, DONE_ID);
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
        act(cx, started.window, |window, cx| window.click(DONE_ID, cx));
        // The write runs off the UI thread: the window stays until it lands.
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(started.finished.codes(), []);
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(*reports.borrow(), ["Absorbed 2 hunks into 2 commits"]);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
    }

    /// A close waits for a write. If the write fails, the window stays with the reason and the
    /// choices.
    #[gpui_kit::test]
    fn a_write_that_fails_while_a_close_waits_keeps_the_window(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        act(cx, started.window, TestWindowExt::render_frame);
        fixture.commit_on(&[], "elsewhere", &[("z.txt", b"z\n")]);
        act(cx, started.window, |window, cx| window.click(DONE_ID, cx));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        let reason = note(cx, &started.view).expect("the window shows the reason");
        assert!(reason.contains("the repository changed since operation"), "{reason}");
        assert_eq!(targets(cx, &started.view).len(), 2, "the choices stay");
        // The next close ends the run.
        assert!(VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn an_undo_that_fails_while_a_close_waits_keeps_the_window(cx: &mut TestAppContext) {
        let (fixture, _, started, _) = conflicted(cx);
        act(cx, started.window, TestWindowExt::render_frame);
        fixture.commit_on(&[], "elsewhere", &[("z.txt", b"z\n")]);
        act(cx, started.window, |window, cx| window.click(UNDO_ID, cx));
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        let reason = note(cx, &started.view).expect("the window shows the reason");
        assert!(reason.contains("the repository changed since the absorb"), "{reason}");
    }

    #[gpui_kit::test]
    fn the_window_has_the_tool_window_frame(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let width = viewport_width(cx, started.window);
        assert_title(cx, started.window, SUMMARY_ID);
        let apply = bounds(cx, started.window, DONE_ID);
        assert_eq!(apply.right(), width - BUTTONS_RIGHT);
        assert_eq!(apply.size.height, BUTTON_HEIGHT);
        assert!(bounds(cx, started.window, REFRESH_ID).right() < apply.left());
        assert_refresh(cx, started.window, REFRESH_ID);
        assert_eq!(bounds(cx, started.window, file_id(0)).size.height, ROW_HEIGHT);
        assert_route_column(cx, started.window, file_id(0), COMMITS_COUNT_ID, KEEP_ID, CURRENT_ID);
        // The commits a hunk may go into: `two` and `one`, without `@`.
        assert_eq!(label(cx, started.window, COMMITS_COUNT_ID), "2 changes");
    }

    #[gpui_kit::test]
    fn the_summary_counts_the_hunks(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, SUMMARY_ID), "2 hunks");
    }

    #[gpui_kit::test]
    fn cancel_closes_the_window_and_writes_nothing(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let started = start(cx, &fixture);
        press(cx, started.window, "secondary-w");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert!(!cx.update(|cx| cx.windows().contains(&started.window)), "the window closed");
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
    }

    #[gpui_kit::test]
    fn the_working_copy_tops_the_commits_newest_first(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        // `@` sits on `two`, which sits on `one`. The cards stand 4 px apart (STYLE.md § Controls).
        let gap = gpui_kit::px(4.);
        let [at, two, one] = [KEEP_ID.into(), destination_id(0), destination_id(1)]
            .map(|id: gpui_kit::ElementId| bounds(cx, started.window, id));
        assert_eq!((two.top(), one.top()), (at.bottom() + gap, two.bottom() + gap));
    }

    #[gpui_kit::test]
    fn one_line_is_between_the_panes_as_neither_takes_a_copy(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let [left, right] =
            [Side::Left, Side::Right].map(|side| bounds(cx, started.window, pane_id(side)));
        // STYLE.md § Pane headings.
        assert_eq!(right.left() - left.right(), gpui_kit::px(1.));
    }

    /// Whether `@`, `two` and `one` are each marked as where the current hunk goes.
    fn marked(cx: &mut TestAppContext, started: &Started) -> [bool; 3] {
        act(cx, started.window, TestWindowExt::render_frame);
        [KEEP_ID.into(), destination_id(0), destination_id(1)].map(|id: gpui_kit::ElementId| {
            act(cx, started.window, |window, _| window.find(id).checked() == Some(true))
        })
    }

    #[gpui_kit::test]
    fn the_commit_the_current_hunk_goes_into_is_marked(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        assert_eq!(marked(cx, &started), [false, false, true], "a.txt's goes into `one`");
        // Keep it: the next hunk, which goes into `two`, is then current.
        press(cx, started.window, "0");
        assert_eq!(marked(cx, &started), [false, true, false]);
        press(cx, started.window, "secondary-up");
        assert_eq!(marked(cx, &started), [true, false, false], "kept");
    }

    #[gpui_kit::test]
    fn a_deleted_file_shows_an_empty_right_pane(cx: &mut TestAppContext) {
        let (fixture, _) = edited(A_BEFORE, A_AFTER);
        std::fs::remove_file(fixture.root().join("a.txt")).expect("a.txt is removed");
        let started = start(cx, &fixture);
        let at = &fixture.working_copy_commit().change_id[..vcs_jj::SHORT_ID];
        let right = panes(cx, &started.view).map(|[_, right]| right);
        assert_eq!(right, Some((String::new(), format!("@ {at} (no file)"))));
    }

    #[gpui_kit::test]
    fn a_whitespace_hunk_shows_though_the_settings_ignore_whitespace(cx: &mut TestAppContext) {
        let (fixture, _) = edited(b"1\n2\n3\n", b"1\n2 \n3\n");
        let diff_options = DiffOptions { whitespace: Whitespace::All, ..DiffOptions::default() };
        let settings = WindowSettings { diff_options, ..WindowSettings::default() };
        let started = start_with(cx, &fixture, settings);
        let first = Some(target_band(cx, 1));
        assert_eq!(band_at(cx, &started, Side::Right, 1), first);
    }

    #[gpui_kit::test]
    fn a_binary_file_is_skipped_and_says_why(cx: &mut TestAppContext) {
        let (fixture, _) = edited(b"1\n2\n", b"1\n\0\x01\n");
        let started = start(cx, &fixture);
        assert_eq!(panes(cx, &started.view), None);
        assert_eq!(label(cx, started.window, SKIPPED_ID), "Skipped a.txt: binary file");
        assert_eq!(label(cx, started.window, absorb_window::EMPTY_ID), "Nothing to absorb");
        // The window is free to close.
        press(cx, started.window, "secondary-w");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_skipped_path_shows_under_the_lists(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        // @ is a merge whose parents conflict at c.txt; the resolution on disk changes it.
        fixture.three_way("c.txt", [b"base\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), b"resolved\n").expect("c.txt is written");
        let started = start(cx, &fixture);
        assert_eq!(
            label(cx, started.window, SKIPPED_ID),
            "Skipped c.txt: conflicted in the parents"
        );
        assert_eq!(label(cx, started.window, absorb_window::EMPTY_ID), "Nothing to absorb");
    }

    const NEW_FILE: &str = "c.txt";

    /// [`stack`] with a new file, `c.txt`: hunk 1 of `a.txt` goes into `one`, hunk 2 of
    /// `b.txt` into `two`, and the new file, change 3, stays.
    fn with_new_file() -> (Fixture, Committed, Committed) {
        let (fixture, one, two) = stack();
        std::fs::write(fixture.root().join(NEW_FILE), b"new\n").expect("c.txt is written");
        (fixture, one, two)
    }

    /// `one` writes `a.txt` and `c.txt`, `two` on it writes `b.txt` and deletes `c.txt`, and
    /// `@` changes `a.txt` and `b.txt` as in [`stack`] and adds `c.txt` again. The new file,
    /// change 3, goes only into `two`, target 1, or a new commit: in `one`, target 2, the
    /// deletion in `two` would conflict.
    fn with_a_file_two_deletes() -> (Fixture, Committed, Committed) {
        let fixture = Fixture::new();
        let one =
            fixture.commit_on(&[], "one", &[("a.txt", A_BEFORE), (NEW_FILE, b"old\n".as_slice())]);
        let two = fixture.commit_over(
            &[&one],
            "two",
            &[("b.txt", Some(Entry::File(B_BEFORE))), (NEW_FILE, None)],
        );
        fixture.check_out(&[&two]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), A_AFTER).expect("a.txt is written");
        std::fs::write(fixture.root().join("b.txt"), B_AFTER).expect("b.txt is written");
        std::fs::write(fixture.root().join(NEW_FILE), b"new\n").expect("c.txt is written");
        (fixture, one, two)
    }

    /// The target of `one` in [`with_a_file_two_deletes`], which refuses the new file.
    const BLOCKED: &str = "2";

    /// Press `key` with the files and panes focused, where the keys route the current hunk.
    fn send(cx: &mut TestAppContext, started: &Started, key: &str) {
        let focus = cx.read(|cx| started.view.read(cx).changes_focus_handle());
        act(cx, started.window, |window, cx| window.focus(&focus, cx));
        press(cx, started.window, key);
    }

    /// Make the new file current: 1 and 2 send the hunks before it where they go already.
    fn to_new_file(cx: &mut TestAppContext, started: &Started) {
        send(cx, started, "2");
        send(cx, started, "1");
        assert_eq!(current(cx, &started.view), Some(2));
    }

    fn apply_blocked(cx: &mut TestAppContext, started: &Started) -> Option<String> {
        cx.read(|cx| started.view.read(cx).apply_blocked(cx).map(|text| text.to_string()))
    }

    #[gpui_kit::test]
    fn a_new_commit_follows_the_commits_with_the_next_digit(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, ADD_ID), "Add commit");
        click(cx, started.window, ADD_ID);
        assert_eq!(label(cx, started.window, new_commit_id(1)), "3 New commit 1 · 0 hunks");
        assert_eq!(
            change_choices(cx, &started),
            [
                choice(format!("Send to {}", short(&two)), false),
                choice(format!("Send to {}", short(&one)), true),
                choice("Send to new commit 1".to_owned(), false),
                choice("Keep in @".to_owned(), false),
            ]
        );
        send(cx, &started, "3");
        assert_eq!(label(cx, started.window, dot_id(0, 0)), "Hunk 1 goes into new commit 1");
        assert_eq!(label(cx, started.window, new_commit_id(1)), "3 New commit 1 · 1 hunk");
        // STYLE.md § Tool windows, Commit cards: the counts stand in one column.
        let right =
            |cx: &mut TestAppContext, row| bounds_in(cx, started.window, row, HUNKS_ID).right();
        assert_eq!(right(cx, new_commit_id(1)), right(cx, destination_id(0)));
    }

    #[gpui_kit::test]
    fn a_new_file_goes_into_an_existing_commit_and_done_writes_it_there(cx: &mut TestAppContext) {
        let (fixture, one, two) = with_new_file();
        let started = start(cx, &fixture);
        to_new_file(cx, &started);
        assert_eq!(
            change_choices(cx, &started),
            [
                choice(format!("Send to {}", short(&two)), false),
                choice(format!("Send to {}", short(&one)), false),
                choice("Keep in @".to_owned(), true),
            ]
        );
        send(cx, &started, "2");
        assert_eq!(
            label(cx, started.window, dot_id(2, 0)),
            format!("Hunk 3 goes into {}", short(&one))
        );
        click(cx, started.window, DONE_ID);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(fixture.held_in(&fixture.latest(&one), NEW_FILE), Held::File(b"new\n".to_vec()));
    }

    #[gpui_kit::test]
    fn a_whole_path_goes_only_into_the_commits_after_the_last_that_changes_it(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _, two) = with_a_file_two_deletes();
        let started = start(cx, &fixture);
        to_new_file(cx, &started);
        assert_eq!(
            change_choices(cx, &started),
            [
                choice(format!("Send to {}", short(&two)), false),
                choice("Keep in @".to_owned(), true)
            ]
        );
        send(cx, &started, BLOCKED);
        assert_eq!(label(cx, started.window, dot_id(2, 0)), "Hunk 3 stays in @");
        assert_eq!(current(cx, &started.view), Some(2), "a refused digit stays on the change");
        send(cx, &started, &format!("shift-{BLOCKED}"));
        assert_eq!(label(cx, started.window, dot_id(2, 0)), "Hunk 3 stays in @");
        // A click cycles past the commits it cannot go into.
        let into_two = format!("Hunk 3 goes into {}", short(&two));
        click(cx, started.window, dot_id(2, 0));
        assert_eq!(label(cx, started.window, dot_id(2, 0)), into_two);
        click(cx, started.window, dot_id(2, 0));
        assert_eq!(label(cx, started.window, dot_id(2, 0)), "Hunk 3 stays in @");
        click(cx, started.window, ADD_ID);
        click(cx, started.window, dot_id(2, 0));
        click(cx, started.window, dot_id(2, 0));
        assert_eq!(label(cx, started.window, dot_id(2, 0)), "Hunk 3 goes into new commit 1");
        click(cx, started.window, dot_id(2, 0));
        assert_eq!(label(cx, started.window, dot_id(2, 0)), "Hunk 3 stays in @");
    }

    #[gpui_kit::test]
    fn apply_is_off_while_a_new_commit_has_no_change_or_no_description(cx: &mut TestAppContext) {
        let (fixture, ..) = with_new_file();
        let started = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        assert_eq!(apply_blocked(cx, &started).as_deref(), Some("New commit 1 has no change"));
        to_new_file(cx, &started);
        send(cx, &started, "3");
        assert_eq!(apply_blocked(cx, &started).as_deref(), Some("New commit 1 has no description"));
        assert_eq!(
            label(cx, started.window, absorb_window::NOTE_ID),
            "New commit 1 has no description"
        );
        click(cx, started.window, DONE_ID);
        assert_eq!(started.finished.codes(), []);
        assert_eq!(
            fixture.held_in(&fixture.working_copy_commit(), NEW_FILE),
            Held::File(b"new\n".to_vec())
        );
    }

    #[gpui_kit::test]
    fn a_new_commit_with_no_change_can_be_removed(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        click(cx, started.window, remove_id(1));
        assert_eq!(cx.pending_prompt(), None, "no question for a commit with no change");
        assert_eq!(apply_blocked(cx, &started), None);
        assert_eq!(change_choices(cx, &started).len(), 3, "two commits and Keep in @");
    }

    #[gpui_kit::test]
    fn removing_a_new_commit_with_a_hunk_asks_and_keeps_the_hunk_in_at(cx: &mut TestAppContext) {
        let (fixture, _, two) = with_a_file_two_deletes();
        let started = start(cx, &fixture);
        assert!(!shown(cx, started.window, remove_id(1)), "no new commit to remove");
        let kept = label(cx, started.window, KEEP_ID);
        click(cx, started.window, ADD_ID);
        to_new_file(cx, &started);
        send(cx, &started, "3");
        assert_ne!(label(cx, started.window, KEEP_ID), kept, "the new file left @");
        click(cx, started.window, remove_id(1));
        assert_eq!(
            cx.pending_prompt(),
            Some((
                "Remove new commit 1?".to_owned(),
                "Changes that go back to @: 1 hunk".to_owned()
            ))
        );
        cx.simulate_prompt_answer("Remove");
        cx.run_until_parked();
        assert!(!shown(cx, started.window, new_commit_id(1)));
        assert_eq!(label(cx, started.window, KEEP_ID), kept, "the new file is back in @");
        // No new commit is left, and of the existing commits only `two` takes the new file.
        assert_eq!(
            change_choices(cx, &started),
            [
                choice(format!("Send to {}", short(&two)), false),
                choice("Keep in @".to_owned(), true)
            ]
        );
    }

    #[gpui_kit::test]
    fn new_commits_stop_at_the_ninth_target(cx: &mut TestAppContext) {
        // Two commits a hunk may go into, so seven new commits reach digit 9.
        const NEW_COMMITS: usize = 7;
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        for _ in 0..=NEW_COMMITS {
            click(cx, started.window, ADD_ID);
        }
        assert_eq!(
            label(cx, started.window, new_commit_id(NEW_COMMITS)),
            "9 New commit 7 · 0 hunks"
        );
        assert!(!shown(cx, started.window, new_commit_id(NEW_COMMITS + 1)));
        assert_eq!(change_choices(cx, &started).len(), 10, "nine targets and Keep in @");
    }

    #[gpui_kit::test]
    fn apply_writes_the_new_commit_under_at_with_its_description(cx: &mut TestAppContext) {
        let (fixture, one, two) = with_new_file();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        click(cx, started.window, ADD_ID);
        to_new_file(cx, &started);
        send(cx, &started, "3");
        click(cx, started.window, new_description_id(1));
        type_text(cx, started.window, "Add c");
        cx.run_until_parked();
        click(cx, started.window, DONE_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_AFTER.to_vec()));
        let two = fixture.latest(&two);
        assert_eq!(fixture.held_in(&two, "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&two, NEW_FILE), Held::Absent);
        let added = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "Add c")
            .expect("the new commit");
        assert_eq!(added.parents, std::slice::from_ref(&two.commit));
        assert_eq!(fixture.held_in(&added.commit, NEW_FILE), Held::File(b"new\n".to_vec()));
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&added.commit.commit));
        assert_eq!(
            *reports.borrow(),
            ["Absorbed 2 hunks into 2 commits\nMoved 1 change into 1 new commit"]
        );
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_note_of_two_lines_shows_on_the_one_line_of_the_header(cx: &mut TestAppContext) {
        let (fixture, ..) = with_new_file();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        click(cx, started.window, ADD_ID);
        to_new_file(cx, &started);
        send(cx, &started, "3");
        click(cx, started.window, new_description_id(1));
        type_text(cx, started.window, "Add c");
        cx.run_until_parked();
        click(cx, started.window, SAVE_ID);
        let report = "Absorbed 2 hunks into 2 commits\nMoved 1 change into 1 new commit";
        assert_eq!(*reports.borrow(), [report]);
        assert_eq!(note(cx, &started.view).as_deref(), Some(report));
        // STYLE.md § Tool windows: the status line on the header takes one 16 px line.
        let line = crate::common::bounds(cx, started.window, absorb_window::NOTE_ID);
        assert_eq!(line.size.height, gpui_kit::px(16.));
    }

    #[gpui_kit::test]
    fn save_writes_the_choices_lists_again_and_offers_undo(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        let header = [REFRESH_ID, UNDO_ID, SAVE_ID, DONE_ID];
        let placed = header.map(|id| bounds(cx, started.window, id));
        // Hunk 1 stays in @, hunk 2 goes into `two`.
        send(cx, &started, "0");
        click(cx, started.window, SAVE_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(fixture.latest(&one).commit, one.commit, "the kept hunk stays");
        assert_eq!(started.finished.codes(), [], "Save keeps the window");
        assert_eq!(reports.borrow().len(), 1);
        assert_eq!(hunk_count(cx, &started), 1, "the kept hunk lists again");
        assert_eq!(header.map(|id| bounds(cx, started.window, id)), placed, "no button moves");
        let [refresh, undo, save, done] = placed;
        assert!(refresh.right() < undo.left());
        assert!(undo.right() <= save.left() && save.right() <= done.left());
        // Done with nothing to move ends the run and writes nothing.
        let at = fixture.working_copy_commit();
        send(cx, &started, "0");
        click(cx, started.window, DONE_ID);
        assert_eq!(fixture.working_copy_commit().commit, at.commit);
        assert_eq!(fixture.latest(&one).commit, one.commit);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn undo_after_a_save_puts_the_hunk_back(cx: &mut TestAppContext) {
        let (fixture, _, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        send(cx, &started, "0");
        click(cx, started.window, SAVE_ID);
        click(cx, started.window, UNDO_ID);
        assert_eq!(fixture.latest(&two).commit, two.commit);
        assert_eq!(hunk_count(cx, &started), 2);
        assert_eq!(reports.borrow()[1..], ["The absorb is undone"]);
        assert!(undo_is_off(cx, &started, &reports));
    }

    #[gpui_kit::test]
    fn parallel_puts_the_new_commit_on_the_parent_of_at(cx: &mut TestAppContext) {
        let (fixture, _, two) = with_new_file();
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Under @");
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Parallel");
        click(cx, started.window, ADD_ID);
        to_new_file(cx, &started);
        send(cx, &started, "3");
        click(cx, started.window, new_description_id(1));
        type_text(cx, started.window, "Add c");
        cx.run_until_parked();
        click(cx, started.window, DONE_ID);
        let two = fixture.latest(&two);
        let added = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "Add c")
            .expect("the new commit");
        assert_eq!(added.parents, std::slice::from_ref(&two.commit));
        assert_eq!(fixture.held_in(&added.commit, NEW_FILE), Held::File(b"new\n".to_vec()));
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&two.commit));
        assert_eq!(fixture.held_in(&at, NEW_FILE), Held::Absent);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn placement_is_off_while_at_has_children(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let wc = fixture.working_copy_commit();
        fixture.commit_over(&[&wc], "child", &[]);
        fixture.edit(&wc);
        let started = start(cx, &fixture);
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Under @");
    }

    /// A refresh that finds children of the source keeps `Parallel` and blocks the write
    /// until the user chooses `Under @` (spec §7.5.3).
    #[gpui_kit::test]
    fn a_source_that_gains_children_blocks_parallel_until_the_user_changes_it(
        cx: &mut TestAppContext,
    ) {
        const BLOCKED: &str = "@ has children: choose “Under @”, not “Parallel”";
        let (fixture, _, two) = stack();
        let started = start(cx, &fixture);
        click(cx, started.window, PLACEMENT_ID);
        let at = fixture.working_copy_commit();
        fixture.commit_over(&[&at], "child", &[]);
        click(cx, started.window, REFRESH_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Parallel");
        assert_eq!(label(cx, started.window, absorb_window::NOTE_ID), BLOCKED);
        for write in [SAVE_ID, DONE_ID] {
            click(cx, started.window, write);
        }
        assert_eq!(fixture.latest(&two).commit, two.commit, "nothing is written");
        assert_eq!(started.finished.codes(), []);
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Under @");
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Under @", "Parallel is off");
        click(cx, started.window, DONE_ID);
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn the_lists_stay_in_place_as_a_blocker_comes_and_goes(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        let clear = bounds(cx, started.window, COMMITS_ID);
        assert_eq!(cx.read(|cx| started.view.read(cx).apply_blocked(cx)), None);
        click(cx, started.window, ADD_ID);
        assert!(cx.read(|cx| started.view.read(cx).apply_blocked(cx)).is_some());
        assert_eq!(bounds(cx, started.window, COMMITS_ID), clear);
    }

    #[gpui_kit::test]
    fn the_note_shares_the_line_of_the_title_bar(cx: &mut TestAppContext) {
        let (fixture, _, _) = stack();
        let started = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        assert_eq!(label(cx, started.window, absorb_window::NOTE_ID), "New commit 1 has no change");
        let ids = (SUMMARY_ID, absorb_window::NOTE_ID, REFRESH_ID);
        crate::common::tool_window::assert_note_in_title_bar(cx, started.window, ids);
    }

    #[gpui_kit::test]
    fn the_footer_shows_where_the_new_commits_go(cx: &mut TestAppContext) {
        let (fixture, _, two) = stack();
        let started = start(cx, &fixture);
        let parent = short(&two);
        assert_eq!(label(cx, started.window, RESULT_ID), format!("@ ← {parent}"));
        click(cx, started.window, ADD_ID);
        click(cx, started.window, ADD_ID);
        // New commits 1 and 2 are targets 3 and 4, after `two` and `one`.
        assert_eq!(label(cx, started.window, RESULT_ID), format!("@ ← 4 ← 3 ← {parent}"));
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, RESULT_ID), format!("@, 3, 4 ← {parent}"));
    }

    /// [`with_new_file`] with new commit 1, `Add c`, taking the new file, as placed by
    /// `parallel`, then saved.
    fn saved_new_file(cx: &mut TestAppContext, parallel: bool) -> (Fixture, Started) {
        let (fixture, ..) = with_new_file();
        let started = start(cx, &fixture);
        if parallel {
            click(cx, started.window, PLACEMENT_ID);
        }
        click(cx, started.window, ADD_ID);
        to_new_file(cx, &started);
        send(cx, &started, "3");
        click(cx, started.window, new_description_id(1));
        type_text(cx, started.window, "Add c");
        cx.run_until_parked();
        click(cx, started.window, SAVE_ID);
        (fixture, started)
    }

    fn added(fixture: &Fixture) -> Committed {
        let added = fixture.visible_commits().into_iter().find(|v| v.description == "Add c");
        added.expect("Save wrote the new commit").commit
    }

    #[gpui_kit::test]
    fn save_in_parallel_lists_the_new_commits_it_wrote(cx: &mut TestAppContext) {
        let (fixture, started) = saved_new_file(cx, true);
        let id = short(&added(&fixture)).to_owned();
        assert_eq!(label(cx, started.window, saved_id(0)), format!("{id} Add c · 1 hunk"));
        click(cx, started.window, UNDO_ID);
        assert!(!shown(cx, started.window, saved_id(0)), "the undone commit has no row");
    }

    #[gpui_kit::test]
    fn a_new_commit_saved_under_at_lists_as_a_commit_to_absorb_into(cx: &mut TestAppContext) {
        let (fixture, started) = saved_new_file(cx, false);
        let id = short(&added(&fixture)).to_owned();
        assert_eq!(label(cx, started.window, destination_id(0)), format!("1 {id} Add c · 0 hunks"));
        assert!(!shown(cx, started.window, saved_id(0)), "one row for one commit");
    }

    /// `one` writes `a.txt`, and `fix` on it changes line 2. The working copy on `fix` adds
    /// `b.txt`.
    fn fix_under_at() -> (Fixture, Committed, Committed) {
        fix_described_under_at("fix")
    }

    /// [`fix_under_at`] with `description` on `fix`.
    fn fix_described_under_at(description: &str) -> (Fixture, Committed, Committed) {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n")]);
        let fix = fixture.commit_merged(&[&one], description, &[("a.txt", b"1\nTWO\n3\n")]);
        fixture.check_out(&[&fix]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("b.txt"), b"new\n").expect("b.txt is written");
        (fixture, one, fix)
    }

    #[gpui_kit::test]
    fn from_names_the_source_in_place_of_at(cx: &mut TestAppContext) {
        let (fixture, one, fix) = fix_under_at();
        let settings = WindowSettings::default();
        let (started, _) = start_from(cx, &fixture, settings, Some(&fix.change_id));
        let (id, one_id) = (short(&fix), short(&one));
        assert_eq!(cx.read(|cx| started.view.read(cx).hunks().len()), 1, "b.txt is @'s");
        let title = |cx: &mut TestAppContext, side| {
            cx.read(|cx| {
                let view = started.view.read(cx);
                let diff = view.shown_diff(cx).expect("a file shows").read(cx);
                diff.heading_text(side).title.to_string()
            })
        };
        assert_eq!(title(cx, Side::Left), one_id);
        assert_eq!(title(cx, Side::Right), id);
        assert_eq!(label(cx, started.window, RESULT_ID), format!("{id} ← {one_id}"));
        send(cx, &started, "0");
        assert_eq!(label(cx, started.window, KEEP_ID), format!("{id} fix · 1 hunk"));
        assert_eq!(label(cx, started.window, dot_id(0, 0)), format!("Hunk 1 stays in {id}"));
        let keep = change_choices(cx, &started).pop().expect("the keep item");
        assert_eq!(keep, (format!("Keep in {id}"), true));
    }

    #[gpui_kit::test]
    fn done_from_another_commit_absorbs_its_hunk(cx: &mut TestAppContext) {
        let (fixture, one, fix) = fix_under_at();
        let settings = WindowSettings::default();
        let (started, reports) = start_from(cx, &fixture, settings, Some(&fix.change_id));
        click(cx, started.window, DONE_ID);
        let one = fixture.latest(&one);
        assert_eq!(fixture.held_in(&one, "a.txt"), Held::File(b"1\nTWO\n3\n".to_vec()));
        assert_eq!(*reports.borrow(), ["Absorbed 1 hunk into 1 commit"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// The change ID of a divergent source names two commits: the window lists it again by
    /// the commit ID it has after each write.
    #[gpui_kit::test]
    fn save_from_a_divergent_commit_by_commit_id_lists_what_stays(cx: &mut TestAppContext) {
        let (fixture, one, fix) = fix_under_at();
        fixture.divergent_copy(&fix, &[&one], "fix copy");
        let settings = WindowSettings::default();
        let (started, _) = start_from(cx, &fixture, settings, Some(&fix.commit));
        click(cx, started.window, SAVE_ID);
        let saved = Some("Absorbed 1 hunk into 1 commit");
        assert_eq!(note(cx, &started.view).as_deref(), saved);
        assert_eq!(hunk_count(cx, &started), 0);
        assert!(shown(cx, started.window, absorb_window::EMPTY_ID));
        click(cx, started.window, REFRESH_ID);
        assert_eq!(note(cx, &started.view).as_deref(), saved, "the refresh lists");
        // Undo brings back the commit the write replaced, and the window lists it.
        click(cx, started.window, UNDO_ID);
        assert_eq!(note(cx, &started.view).as_deref(), Some("The absorb is undone"));
        assert_eq!(hunk_count(cx, &started), 1);
    }

    /// `--from @` names the working-copy commit. jj abandons it when Save leaves it empty
    /// without a description, as any source that `--from` names.
    #[gpui_kit::test]
    fn save_that_abandons_at_named_by_from_keeps_its_note_and_lists_nothing(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _, _) = stack();
        let at = fixture.working_copy_commit();
        let settings = WindowSettings::default();
        let (started, _) = start_from(cx, &fixture, settings, Some("@"));
        click(cx, started.window, SAVE_ID);
        let visible = fixture.visible_commits();
        assert!(visible.iter().all(|v| v.commit.change_id != at.change_id), "@ is abandoned");
        let saved = Some("Absorbed 2 hunks into 2 commits");
        assert_eq!(note(cx, &started.view).as_deref(), saved);
        assert_eq!(hunk_count(cx, &started), 0);
        click(cx, started.window, REFRESH_ID);
        assert_eq!(note(cx, &started.view).as_deref(), saved, "Refresh lists no lost source");
    }

    /// jj abandons a source that Save leaves empty without a description: the window keeps
    /// the note of the write and lists nothing until Undo brings the source back.
    #[gpui_kit::test]
    fn save_that_abandons_the_source_keeps_its_note_and_lists_nothing(cx: &mut TestAppContext) {
        let (fixture, _, fix) = fix_described_under_at("");
        let settings = WindowSettings::default();
        let (started, _) = start_from(cx, &fixture, settings, Some(&fix.change_id));
        click(cx, started.window, SAVE_ID);
        let visible = fixture.visible_commits();
        assert!(visible.iter().all(|v| v.commit.change_id != fix.change_id), "fix is abandoned");
        let saved = Some("Absorbed 1 hunk into 1 commit");
        assert_eq!(note(cx, &started.view).as_deref(), saved);
        assert_eq!(hunk_count(cx, &started), 0);
        assert!(shown(cx, started.window, absorb_window::EMPTY_ID));
        click(cx, started.window, REFRESH_ID);
        assert_eq!(note(cx, &started.view).as_deref(), saved, "Refresh lists no lost source");
        assert_eq!(hunk_count(cx, &started), 0);
        click(cx, started.window, UNDO_ID);
        assert_eq!(note(cx, &started.view).as_deref(), Some("The absorb is undone"));
        assert_eq!(hunk_count(cx, &started), 1, "the source lists again by its change ID");
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    /// The question before a close loses choices, and its detail.
    fn close_question() -> (String, String) {
        (
            "Close without writing the choices?".to_owned(),
            "Discard closes the window and writes nothing.".to_owned(),
        )
    }

    #[gpui_kit::test]
    fn closing_with_a_hunk_kept_back_asks_and_discard_writes_nothing(cx: &mut TestAppContext) {
        let (fixture, one, _) = stack();
        let started = start(cx, &fixture);
        press(cx, started.window, "0");
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        assert!(cx.update(|cx| cx.windows().contains(&started.window)), "the window stays");
        press(cx, started.window, "secondary-w");
        assert_eq!(cx.pending_prompt(), Some(close_question()));
        cx.simulate_prompt_answer("Discard");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert!(!cx.update(|cx| cx.windows().contains(&started.window)), "the window closed");
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
    }

    #[gpui_kit::test]
    fn done_in_the_close_question_absorbs_as_chosen(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let (started, reports) = start_reporting(cx, &fixture, WindowSettings::default());
        // a.txt's hunk stays in @; b.txt's goes to two.
        press(cx, started.window, "0");
        assert!(!VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        // Spec §7.5: the line names the hunks that stay.
        assert_eq!(*reports.borrow(), ["Absorbed 1 hunk into 1 commit\n1 hunk stays in @"]);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "a.txt"), Held::File(A_BEFORE.to_vec()));
        assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(B_AFTER.to_vec()));
    }

    #[gpui_kit::test]
    fn refresh_with_a_hunk_kept_back_asks_first(cx: &mut TestAppContext) {
        let (fixture, one, two) = stack();
        let started = start(cx, &fixture);
        press(cx, started.window, "0");
        let chosen = targets(cx, &started.view);
        click(cx, started.window, REFRESH_ID);
        assert_eq!(
            cx.pending_prompt(),
            Some((
                "List the changes again?".to_owned(),
                "Refresh drops the choices made since the last listing.".to_owned()
            ))
        );
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(targets(cx, &started.view), chosen);
        click(cx, started.window, REFRESH_ID);
        cx.simulate_prompt_answer("Refresh");
        cx.run_until_parked();
        let listed = [("a.txt", &one), ("b.txt", &two)]
            .map(|(path, to)| (path.to_owned(), Some(to.commit.clone())));
        assert_eq!(targets(cx, &started.view), listed);
    }

    /// The note when a whole path is sent to a commit that cannot take it.
    const WHOLE_PATH_REFUSED: &str =
        "A later commit changes this file: send it to a newer or new commit";

    #[gpui_kit::test]
    fn a_digit_that_sends_a_whole_path_to_a_commit_says_why_it_stays(cx: &mut TestAppContext) {
        let (fixture, ..) = with_a_file_two_deletes();
        let started = start(cx, &fixture);
        to_new_file(cx, &started);
        let before = targets(cx, &started.view);
        send(cx, &started, BLOCKED);
        assert_eq!(note(cx, &started.view).as_deref(), Some(WHOLE_PATH_REFUSED));
        assert_eq!(targets(cx, &started.view), before);
        assert_eq!(current(cx, &started.view), Some(2), "the new file stays current");
    }

    #[gpui_kit::test]
    fn a_digit_past_the_last_commit_says_nothing(cx: &mut TestAppContext) {
        let (fixture, ..) = stack();
        let started = start(cx, &fixture);
        send(cx, &started, "9");
        assert_eq!(note(cx, &started.view), None);
    }

    #[gpui_kit::test]
    fn a_click_on_the_dot_of_a_whole_path_with_no_commit_to_go_to_says_why(
        cx: &mut TestAppContext,
    ) {
        // Under `--into one`, the one commit listed refuses the new file.
        let (fixture, one, _) = with_a_file_two_deletes();
        let started = start_into(cx, &fixture, &one.commit);
        click(cx, started.window, dot_id(2, 0));
        assert_eq!(note(cx, &started.view).as_deref(), Some(WHOLE_PATH_REFUSED));
        assert_eq!(label(cx, started.window, dot_id(2, 0)), "Hunk 3 stays in @");
    }

    #[gpui_kit::test]
    fn the_refusal_note_goes_once_a_change_moves(cx: &mut TestAppContext) {
        let (fixture, ..) = with_a_file_two_deletes();
        let started = start(cx, &fixture);
        to_new_file(cx, &started);
        send(cx, &started, BLOCKED);
        assert_eq!(note(cx, &started.view).as_deref(), Some(WHOLE_PATH_REFUSED));
        click(cx, started.window, ADD_ID);
        send(cx, &started, "3");
        assert_eq!(note(cx, &started.view), None);
    }

    /// The lines of `a.txt`: 26 numbers, with `changed` lines in capitals.
    fn numbered(changed: &[usize]) -> Vec<u8> {
        (1..=26)
            .map(
                |line| {
                    if changed.contains(&line) { format!("L{line}\n") } else { format!("{line}\n") }
                },
            )
            .collect::<String>()
            .into_bytes()
    }

    #[gpui_kit::test]
    fn counts_past_the_fifth_name_the_hunks_of_the_other_commits(cx: &mut TestAppContext) {
        // `base` writes a.txt, and each of five commits on it changes one of lines 2 to 10.
        let fixture = Fixture::new();
        let mut tip = fixture.commit_on(&[], "base", &[("a.txt", &numbered(&[]))]);
        for (ix, line) in [2, 4, 6, 8, 10].into_iter().enumerate() {
            let changed = numbered(&[2, 4, 6, 8, 10][..=ix]);
            tip = fixture.commit_merged(&[&tip], &format!("c{line}"), &[("a.txt", &changed)]);
        }
        fixture.check_out(&[&tip]);
        fixture.check_out_to_disk();
        // @ changes every even line: lines 2 to 10 go into their five commits, and the eight
        // hunks of lines 12 to 26 into base.
        let all = numbered(&[]);
        let even: Vec<u8> = String::from_utf8(all)
            .unwrap()
            .lines()
            .map(|line| match line.parse::<usize>() {
                Ok(number) if number % 2 == 0 => format!("E{number}\n"),
                _ => format!("{line}\n"),
            })
            .collect::<String>()
            .into_bytes();
        std::fs::write(fixture.root().join("a.txt"), even).expect("a.txt is written");
        let started = start(cx, &fixture);
        assert_eq!(hunk_count(cx, &started), 13);
        // Newest first: c10 to c4 keep their counts; c2 and base share the last.
        assert_eq!(label(cx, started.window, rest_count_id(0)), "9 hunks go to 2 other commits");
    }

    #[gpui_kit::test]
    fn the_refusal_note_gives_back_the_note_it_covered(cx: &mut TestAppContext) {
        let (fixture, ..) = with_a_file_two_deletes();
        let started = start(cx, &fixture);
        // a.txt and b.txt go where the listing sends them; c.txt stays.
        click(cx, started.window, SAVE_ID);
        let saved = note(cx, &started.view);
        assert_eq!(saved.as_deref(), Some("Absorbed 2 hunks into 2 commits\n1 hunk stays in @"));
        assert_eq!(current(cx, &started.view), Some(0), "c.txt alone lists");
        send(cx, &started, BLOCKED);
        assert_eq!(note(cx, &started.view).as_deref(), Some(WHOLE_PATH_REFUSED));
        send(cx, &started, "0");
        assert_eq!(note(cx, &started.view), saved);
    }

    #[gpui_kit::test]
    fn after_a_save_done_keeps_a_new_description_that_has_no_change(cx: &mut TestAppContext) {
        let (fixture, ..) = with_new_file();
        let started = start(cx, &fixture);
        click(cx, started.window, SAVE_ID);
        click(cx, started.window, ADD_ID);
        click(cx, started.window, new_description_id(1));
        type_text(cx, started.window, "Draft");
        cx.run_until_parked();
        assert_eq!(apply_blocked(cx, &started).as_deref(), Some("New commit 1 has no change"));
        click(cx, started.window, DONE_ID);
        assert_eq!(started.finished.codes(), [], "Done does not drop the draft");
        assert!(cx.update(|cx| cx.windows().contains(&started.window)), "the window stays");
    }
}
