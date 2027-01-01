//! Headless tests of the split window (spec §7.5.6): the files of `@` beside the diff panes
//! of the current file and the new commits. Each change is sent to a commit or kept in `@`
//! by a click, a dot or a key, and Split writes the choices.

pub(crate) mod jj_repo {

    use crate::common::tool_window::{
        BUTTON_HEIGHT, BUTTONS_RIGHT, ICON_BUTTON, ROUTE_COLUMN, ROW_HEIGHT, SIDE, TITLE_LEFT,
        UNDER_TITLE_BAR, assert_refresh, assert_route_column, assert_title,
    };
    use crate::common::{
        act, bounds, bounds_in, click_and_wait as click, label, press_and_wait as press, shown,
        type_text, viewport_width,
    };
    use gpui_kit::base::input::EditorState;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Entity, TestAppContext};
    use merge_app::file_list::{LIST_ID, count_id, dot_id, file_id, rest_count_id};
    use merge_app::split_window::{
        self, ABSORB_ID, ADD_ID, COMMITS_COUNT_ID, COMMITS_ID, CURRENT_ID, HUNKS_ID, KEEP_ID,
        PANES_NOTE_ID, PLACEMENT_ID, Proposal, REASON_ID, REFRESH_ID, SAVE_ID, SPLIT_ID,
        SUMMARY_ID, SplitStart, SplitWindow, UNDO_ID, commit_id, description_id, remove_id,
        saved_id,
    };
    use merge_app::{ExitCode, WindowSettings};
    use merge_core::diff2::Side;
    use merge_session::jj_native::{LineSide, LineTo, Placement, SplitRequest};
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture, Held};

    /// `a.txt` changes in two places, three lines apart, so it holds two changes.
    const A_BEFORE: &[u8] = b"1\n2\n3\n4\n5\n6\n7\n";
    const A_AFTER: &[u8] = b"1\nTWO\n3\n4\n5\nSIX\n7\n";
    const B_BEFORE: &[u8] = b"x\n";
    const B_AFTER: &[u8] = b"X\n";

    /// `base` holds `a.txt` and `b.txt`; `@` on it changes them on disk: changes 1 and 2 in
    /// `a.txt`, change 3 in `b.txt`.
    pub(crate) fn working_copy() -> (Fixture, Committed) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", A_BEFORE), ("b.txt", B_BEFORE)]);
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), A_AFTER).expect("a.txt is written");
        std::fs::write(fixture.root().join("b.txt"), B_AFTER).expect("b.txt is written");
        (fixture, base)
    }

    pub(crate) type Started = crate::common::Started<SplitWindow>;
    pub(crate) type Reports = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

    /// The split window at `fixture`'s root, once its list and first file have landed,
    /// recording the codes it exits with and its reports.
    pub(crate) fn start(cx: &mut TestAppContext, fixture: &Fixture) -> (Started, Reports) {
        start_on(cx, fixture, None)
    }

    /// The split window on the commit `rev` names, `@` without it.
    fn start_on(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        rev: Option<&str>,
    ) -> (Started, Reports) {
        start_reporting(cx, fixture, rev, false)
    }

    /// The split window as [`start_on`] opens it, reporting JSON lines when `json` holds.
    fn start_reporting(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        rev: Option<&str>,
        json: bool,
    ) -> (Started, Reports) {
        let start = SplitStart {
            cwd: fixture.root().as_std_path().to_owned(),
            rev: rev.map(str::to_owned),
            paths: Vec::new(),
            listed: None,
            proposal: None,
            json,
            settings: crate::common::settings(),
            discovery: merge_session::repository::Discovery::new(ConfigEnv::default()),
        };
        let reports = Reports::default();
        let record = std::rc::Rc::clone(&reports);
        let report = move |text: &str| record.borrow_mut().push(text.to_owned());
        let started = crate::common::start_tool(cx, start, |start, exit, cx| {
            split_window::start(start, report, exit, cx)
        });
        (started, reports)
    }

    #[gpui_kit::test]
    fn a_listing_made_before_the_window_opens_puts_the_change_id_of_at_in_the_title(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let root = fixture.root().as_std_path();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let request = SplitRequest {
            rev: None,
            paths: &[],
            commits: &[],
            to: &[],
            lines: &[],
            placement: Placement::default(),
            apply: false,
            listed_at: None,
        };
        let listed = merge_session::jj_native::split(root, &[], &request, &discovery)
            .expect("the changes of @ list");
        let start = SplitStart {
            cwd: root.to_owned(),
            rev: None,
            paths: Vec::new(),
            listed: Some(listed),
            proposal: None,
            json: false,
            settings: WindowSettings::default(),
            discovery,
        };
        let started = crate::common::start_tool(cx, start, |start, exit, cx| {
            split_window::start(start, |_| {}, exit, cx)
        });
        let at = fixture.working_copy_commit().change_id;
        let expected = format!("Split into commits · {}", &at[..vcs_jj::SHORT_ID]);
        let mut visual = gpui_kit::VisualTestContext::from_window(started.window, cx);
        assert_eq!(visual.window_title(), Some(expected));
    }

    #[gpui_kit::test]
    fn a_file_whose_panes_cannot_load_shows_the_reason_as_an_alert(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        // One byte past the limit.
        let long = "x".repeat(1_048_577);
        std::fs::write(fixture.root().join("b.txt"), long).expect("b.txt is written");
        let limit = merge_content::ByteLimit::from_mib(1).expect("one MiB");
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        let request = SplitRequest {
            rev: None,
            paths: &[],
            commits: &[],
            to: &[],
            lines: &[],
            placement: Placement::default(),
            apply: false,
            listed_at: None,
        };
        let listed = merge_session::jj_native::split(root, &[], &request, &discovery)
            .expect("the changes of @ list");
        let start = SplitStart {
            cwd: fixture.root().as_std_path().to_owned(),
            rev: None,
            paths: Vec::new(),
            listed: Some(listed),
            proposal: None,
            json: false,
            settings: WindowSettings::default(),
            discovery: discovery.with_limit(limit),
        };
        let started = crate::common::start_tool(cx, start, |start, exit, cx| {
            split_window::start(start, |_| {}, exit, cx)
        });
        click(cx, started.window, file_id(1));
        let role = crate::common::role(cx, started.window, PANES_NOTE_ID);
        assert_eq!(role, Some(gpui_kit::Role::Alert));
        assert_eq!(
            label(cx, started.window, PANES_NOTE_ID),
            "the file holds 1048577 bytes or more, past the 1 MiB limit (max-file-size-mib)"
        );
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

    fn targets(cx: &mut TestAppContext, view: &Entity<SplitWindow>) -> Vec<Option<usize>> {
        cx.read(|cx| view.read(cx).targets(cx).to_vec())
    }

    fn current(cx: &mut TestAppContext, view: &Entity<SplitWindow>) -> Option<usize> {
        cx.read(|cx| view.read(cx).current(cx))
    }

    /// The text of each pane of the file the window shows, left then right.
    fn panes(cx: &mut TestAppContext, view: &Entity<SplitWindow>) -> Option<[String; 2]> {
        cx.read(|cx| {
            let diff = view.read(cx).shown_diff(cx)?;
            let doc = diff.read(cx).document();
            Some([Side::Left, Side::Right].map(|side| doc.text(side).to_string()))
        })
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).expect("UTF-8")
    }

    /// Press `key` with the files and panes focused, where the keys route the current change.
    fn send(cx: &mut TestAppContext, started: &Started, key: &str) {
        let focus = cx.read(|cx| started.view.read(cx).changes_focus_handle());
        crate::common::act(cx, started.window, |window, cx| window.focus(&focus, cx));
        press(cx, started.window, key);
    }

    /// Type `text` into commit `commit`'s description.
    fn describe(cx: &mut TestAppContext, started: &Started, commit: usize, text: &str) {
        click(cx, started.window, description_id(commit));
        type_text(cx, started.window, text);
        cx.run_until_parked();
    }

    /// The visible commit described `description`.
    fn named(fixture: &Fixture, description: &str) -> vcs_jj::testing::Visible {
        fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == description)
            .expect("a commit with the description")
    }

    /// A close waits for a write. If the write fails, the window stays with the reason and the
    /// choices.
    #[gpui_kit::test]
    fn a_write_that_fails_while_a_close_waits_keeps_the_window(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        let routed = targets(cx, &started.view);
        act(cx, started.window, gpui_kit::test::TestWindowExt::render_frame);
        fixture.commit_on(&[], "elsewhere", &[("z.txt", b"z\n")]);
        act(cx, started.window, |window, cx| window.click(SPLIT_ID, cx));
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        let reason = label(cx, started.window, merge_app::notice::FAILURE_ID);
        assert!(reason.contains("the repository changed since operation"), "{reason}");
        assert_eq!(targets(cx, &started.view), routed, "the choices stay");
    }

    #[gpui_kit::test]
    fn the_window_has_the_tool_window_frame(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let width = viewport_width(cx, started.window);
        assert_title(cx, started.window, SUMMARY_ID);
        let split = bounds(cx, started.window, SPLIT_ID);
        assert_eq!(split.right(), width - BUTTONS_RIGHT);
        assert_eq!(split.size.height, BUTTON_HEIGHT);
        // The last button ends the work, so it reads as done.
        assert_eq!(label(cx, started.window, SPLIT_ID), "Done");
        assert!(bounds(cx, started.window, REFRESH_ID).right() < split.left());
        assert_refresh(cx, started.window, REFRESH_ID);
        // Save is an icon button, so it does not read as the end of the work.
        let save = bounds(cx, started.window, SAVE_ID);
        assert_eq!((save.size.width, save.size.height), (ICON_BUTTON, ICON_BUTTON));
        assert!(save.right() <= split.left());
        assert_eq!(label(cx, started.window, SAVE_ID), "Save commits and continue");
        // The buttons that add commits or place them stand in the heading of the commits, at
        // the column's right: the placement, then the add icon at the end.
        let heading = bounds(cx, started.window, COMMITS_COUNT_ID);
        let add = bounds(cx, started.window, ADD_ID);
        assert_eq!((add.size.width, add.size.height), (ICON_BUTTON, ICON_BUTTON));
        assert_eq!(add.right(), ROUTE_COLUMN - gpui_kit::px(1.) - SIDE);
        assert_eq!(add.center().y, heading.center().y);
        assert_eq!(label(cx, started.window, ADD_ID), "Add commit");
        let placement = bounds(cx, started.window, PLACEMENT_ID);
        assert_eq!(placement.size.height, BUTTON_HEIGHT);
        assert_eq!(placement.center().y, heading.center().y);
        assert!(heading.right() <= placement.left() && placement.right() <= add.left());
        assert_eq!(bounds(cx, started.window, file_id(0)).size.height, ROW_HEIGHT);
        assert_route_column(cx, started.window, file_id(0), COMMITS_COUNT_ID, KEEP_ID, CURRENT_ID);
    }

    /// STYLE.md § Tool windows: the title, the note and the summary give up their width before
    /// the buttons do.
    #[gpui_kit::test]
    fn a_narrow_window_keeps_every_button_in_its_title_bar(cx: &mut TestAppContext) {
        // The buttons fit in this room, but not beside the whole title and summary. The traffic
        // lights of macOS and the window buttons of Windows take their width in addition.
        const ROOM: gpui_kit::Pixels = gpui_kit::px(208.);
        let narrow = TITLE_LEFT + ROOM + BUTTONS_RIGHT;
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let ids = [REFRESH_ID, SAVE_ID, SPLIT_ID];
        let widths =
            |cx: &mut TestAppContext| ids.map(|id| bounds(cx, started.window, id).size.width);
        let wide = widths(cx);
        gpui_kit::VisualTestContext::from_window(started.window, cx)
            .simulate_resize(gpui_kit::size(narrow, gpui_kit::px(600.)));
        assert_eq!(bounds(cx, started.window, SPLIT_ID).right(), narrow - BUTTONS_RIGHT);
        assert_eq!(widths(cx), wide);
        let summary = bounds(cx, started.window, SUMMARY_ID);
        assert!(summary.right() <= bounds(cx, started.window, REFRESH_ID).left());
    }

    #[gpui_kit::test]
    fn the_files_and_the_commits_each_take_half_the_column_and_scroll_on_their_own(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        // The column runs from under the title bar, whose note says why Done is off, to the top
        // of the result footer.
        assert!(shown(cx, started.window, split_window::NOTE_ID), "a blocker shows");
        let top = UNDER_TITLE_BAR;
        let bottom = bounds(cx, started.window, split_window::RESULT_ID).top();
        // The halves share the space past the 1 px divider, which tops the commits' half.
        let divider = gpui_kit::px(1.);
        let half = (bottom - top - divider) / 2. + divider;
        // Layout snaps each edge to the device grid of the test window: 0.5 px.
        let snap = gpui_kit::px(0.5);
        let assert_halves = |cx: &mut TestAppContext| {
            let files = bounds(cx, started.window, LIST_ID);
            let commits = bounds(cx, started.window, COMMITS_ID);
            assert_eq!(commits.bottom(), bottom);
            assert!(files.bottom() <= commits.top(), "the files stand over the commits");
            assert!(
                (commits.size.height - half).abs() <= snap,
                "the commits take half the column: {:?} for {half:?}",
                commits.size.height
            );
        };
        assert_halves(cx);
        assert_eq!(label(cx, started.window, COMMITS_COUNT_ID), "1 change");
        for _ in 1..9 {
            click(cx, started.window, ADD_ID);
        }
        assert_halves(cx);
        assert_eq!(label(cx, started.window, COMMITS_COUNT_ID), "9 changes");
        // Nine cards of 32 px are taller than half the column of a window 500 px tall.
        gpui_kit::VisualTestContext::from_window(started.window, cx)
            .simulate_resize(gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(500.)));
        let last = bounds(cx, started.window, commit_id(9));
        let commits = bounds(cx, started.window, COMMITS_ID);
        assert!(last.top() >= commits.bottom(), "commit 9 is past the end, so the list scrolls");
    }

    #[gpui_kit::test]
    fn the_window_opens_on_the_first_change_with_its_file_in_the_panes(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let mut visual = gpui_kit::VisualTestContext::from_window(started.window, cx);
        assert_eq!(visual.window_title().as_deref(), Some("Split into commits"));
        assert_eq!(label(cx, started.window, SUMMARY_ID), "3 hunks");
        assert_eq!(targets(cx, &started.view), [None, None, None]);
        assert_eq!(current(cx, &started.view), Some(0));
        assert_eq!(panes(cx, &started.view), Some([text(A_BEFORE), text(A_AFTER)]));
        assert_eq!(label(cx, started.window, file_id(0)), "a.txt modified");
        assert_eq!(label(cx, started.window, dot_id(0, 1)), "Change 2 stays in @");
        assert_eq!(label(cx, started.window, dot_id(1, 0)), "Change 3 stays in @");
        assert_eq!(label(cx, started.window, commit_id(1)), "Commit 1 · 0 hunks");
    }

    #[gpui_kit::test]
    fn next_and_previous_difference_step_through_the_changes_across_files(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        press(cx, started.window, "secondary-down");
        assert_eq!(current(cx, &started.view), Some(1));
        press(cx, started.window, "secondary-down");
        assert_eq!(current(cx, &started.view), Some(2));
        assert_eq!(panes(cx, &started.view), Some([text(B_BEFORE), text(B_AFTER)]));
        press(cx, started.window, "secondary-down");
        assert_eq!(current(cx, &started.view), Some(2), "the last change stays current");
        press(cx, started.window, "secondary-up");
        assert_eq!(current(cx, &started.view), Some(1));
        assert_eq!(panes(cx, &started.view), Some([text(A_BEFORE), text(A_AFTER)]));
    }

    #[gpui_kit::test]
    fn a_click_on_a_file_shows_it_on_its_first_change(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, file_id(1));
        assert_eq!(current(cx, &started.view), Some(2));
        assert_eq!(panes(cx, &started.view), Some([text(B_BEFORE), text(B_AFTER)]));
    }

    /// STYLE.md § Tool windows, Commit cards.
    #[gpui_kit::test]
    fn the_count_of_a_commit_is_a_chip_that_holds_only_the_number(cx: &mut TestAppContext) {
        const COUNT_WIDTH: gpui_kit::Pixels = gpui_kit::px(20.);
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let count = |cx: &mut TestAppContext, row: gpui_kit::ElementId| {
            act(cx, started.window, |window, cx| {
                window.render_frame(cx);
                window.within(row).try_find(HUNKS_ID).map(|chip| {
                    (chip.label().unwrap_or_default().to_owned(), chip.bounds().size.width)
                })
            })
        };
        assert_eq!(count(cx, commit_id(1)), Some(("0 hunks".to_owned(), COUNT_WIDTH)));
        send(cx, &started, "1");
        assert_eq!(count(cx, commit_id(1)), Some(("1 hunk".to_owned(), COUNT_WIDTH)));
        assert_eq!(count(cx, KEEP_ID.into()), Some(("2 hunks".to_owned(), COUNT_WIDTH)));
        send(cx, &started, "shift-1");
        click(cx, started.window, file_id(1));
        send(cx, &started, "shift-1");
        assert_eq!(count(cx, KEEP_ID.into()), Some(("0 hunks".to_owned(), COUNT_WIDTH)));
    }

    /// STYLE.md § Tool windows, Commit cards. Only a new commit that is not alone has a remove
    /// button.
    #[gpui_kit::test]
    fn the_counts_of_the_commits_stand_in_one_column(cx: &mut TestAppContext) {
        const ROW_PADDING: gpui_kit::Pixels = gpui_kit::px(8.);
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        let rights = |cx: &mut TestAppContext| {
            [KEEP_ID.into(), commit_id(1)]
                .map(|row| bounds_in(cx, started.window, row, HUNKS_ID).right())
        };
        let [keep, alone] = rights(cx);
        assert_eq!(keep, alone);
        click(cx, started.window, ADD_ID);
        assert_eq!(rights(cx), [keep; 2]);
        // The remove button is before the count, also in a commit without a change.
        let count = bounds_in(cx, started.window, commit_id(1), HUNKS_ID);
        let [first, second] = [1, 2].map(|commit| bounds(cx, started.window, remove_id(commit)));
        assert!(first.right() < count.left());
        assert_eq!(first.left(), second.left());
        assert_eq!(keep, bounds(cx, started.window, KEEP_ID).right() - ROW_PADDING);
    }

    /// STYLE.md § Tool windows, Commit cards.
    #[gpui_kit::test]
    fn the_description_of_a_new_commit_is_on_the_line_of_its_number(cx: &mut TestAppContext) {
        const CARD_HEIGHT: gpui_kit::Pixels = gpui_kit::px(32.);
        const FIELD_HEIGHT: gpui_kit::Pixels = gpui_kit::px(24.);
        const CARD_GAP: gpui_kit::Pixels = gpui_kit::px(4.);
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        let [first, second] = [1, 2].map(|commit| bounds(cx, started.window, commit_id(commit)));
        let field = bounds(cx, started.window, description_id(1));
        let remove = bounds(cx, started.window, remove_id(1));
        assert_eq!((first.size.height, field.size.height), (CARD_HEIGHT, FIELD_HEIGHT));
        assert_eq!(field.center().y, first.center().y);
        assert!(first.left() < field.left() && field.right() < remove.left());
        assert_eq!(second.top() - first.bottom(), CARD_GAP);
    }

    #[gpui_kit::test]
    fn a_click_on_a_commit_puts_the_caret_in_its_description_and_routes_nothing(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, commit_id(1));
        assert_eq!(targets(cx, &started.view), [None, None, None]);
        assert_eq!(current(cx, &started.view), Some(0));
        // The typed text goes into the description: Split now lacks only a change.
        type_text(cx, started.window, "Spell out two");
        cx.run_until_parked();
        let blocked = cx.read(|cx| started.view.read(cx).split_blocked(cx).map(|t| t.to_string()));
        assert_eq!(blocked.as_deref(), Some("Commit 1 has no change"));
        click(cx, started.window, KEEP_ID);
        assert_eq!(
            (targets(cx, &started.view), current(cx, &started.view)),
            (vec![None; 3], Some(0))
        );
        // A key sends the change, then goes to the next one.
        send(cx, &started, "1");
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
        assert_eq!(current(cx, &started.view), Some(1));
        assert_eq!(label(cx, started.window, dot_id(0, 0)), "Change 1 goes to commit 1");
        assert_eq!(label(cx, started.window, commit_id(1)), "Commit 1 · 1 hunk");
    }

    /// The choices of the menu of a change in the `@` pane: each label, and whether the
    /// current change goes there.
    fn change_choices(cx: &mut TestAppContext, started: &Started) -> Vec<(String, bool)> {
        cx.read(|cx| {
            let choices = started.view.read(cx).change_choices(cx);
            choices.into_iter().map(|choice| (choice.label.to_string(), choice.checked)).collect()
        })
    }

    #[gpui_kit::test]
    fn the_menu_of_a_change_offers_each_commit_and_at_with_its_own_checked(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        let choice = |label: &str, checked| (label.to_owned(), checked);
        assert_eq!(
            change_choices(cx, &started),
            [
                choice("Send to commit 1", false),
                choice("Send to commit 2", false),
                choice("Keep in @", true)
            ]
        );
        send(cx, &started, "2");
        send(cx, &started, "secondary-up");
        assert_eq!(
            change_choices(cx, &started),
            [
                choice("Send to commit 1", false),
                choice("Send to commit 2", true),
                choice("Keep in @", false)
            ]
        );
    }

    #[gpui_kit::test]
    fn digit_keys_send_the_current_change_and_zero_keeps_it(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        press(cx, started.window, "1");
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
        assert_eq!(current(cx, &started.view), Some(1));
        // No commit 2 yet: the key does nothing.
        press(cx, started.window, "2");
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
        click(cx, started.window, ADD_ID);
        press(cx, started.window, "2");
        assert_eq!(targets(cx, &started.view), [Some(1), Some(2), None]);
        assert_eq!(panes(cx, &started.view), Some([text(B_BEFORE), text(B_AFTER)]));
        press(cx, started.window, "secondary-up");
        press(cx, started.window, "0");
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
    }

    #[gpui_kit::test]
    fn a_click_on_a_dot_sends_its_change_to_the_next_commit_then_back_to_at(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        let dot = dot_id(1, 0);
        click(cx, started.window, dot.clone());
        assert_eq!(targets(cx, &started.view), [None, None, Some(1)]);
        click(cx, started.window, dot.clone());
        assert_eq!(targets(cx, &started.view), [None, None, Some(2)]);
        click(cx, started.window, dot);
        assert_eq!(targets(cx, &started.view), [None, None, None]);
        assert_eq!(current(cx, &started.view), Some(0), "a dot routes without moving");
    }

    #[gpui_kit::test]
    fn each_commit_can_be_removed_while_another_stays(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        assert!(!shown(cx, started.window, remove_id(1)), "the split keeps one commit");
        click(cx, started.window, ADD_ID);
        assert!(shown(cx, started.window, remove_id(1)) && shown(cx, started.window, remove_id(2)));
        describe(cx, &started, 2, "Shout six");
        // A commit with no change goes without a question, and the later commits move up.
        click(cx, started.window, remove_id(1));
        assert_eq!(cx.pending_prompt(), None);
        assert!(!shown(cx, started.window, commit_id(2)));
        assert_eq!(
            change_choices(cx, &started).into_iter().map(|(label, _)| label).collect::<Vec<_>>(),
            ["Send to commit 1", "Keep in @"]
        );
        // Commit 2's description moved up with it.
        send(cx, &started, "1");
        click(cx, started.window, SPLIT_ID);
        assert_eq!(named(&fixture, "Shout six").parents.len(), 1);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn removing_a_commit_that_takes_changes_asks_first(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        send(cx, &started, "1");
        send(cx, &started, "2");
        send(cx, &started, "2");
        assert_eq!(targets(cx, &started.view), [Some(1), Some(2), Some(2)]);
        click(cx, started.window, remove_id(2));
        assert_eq!(
            cx.pending_prompt(),
            Some(("Remove commit 2?".to_owned(), "Changes that go back to @: 2 hunks".to_owned()))
        );
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(targets(cx, &started.view), [Some(1), Some(2), Some(2)]);
        assert!(shown(cx, started.window, commit_id(2)));
        // Removing commit 1 sends its change back to @ and commit 2 becomes commit 1.
        click(cx, started.window, remove_id(1));
        cx.simulate_prompt_answer("Remove");
        cx.run_until_parked();
        assert_eq!(targets(cx, &started.view), [None, Some(1), Some(1)]);
        assert!(!shown(cx, started.window, commit_id(2)));
    }

    #[gpui_kit::test]
    fn commits_stop_at_nine(cx: &mut TestAppContext) {
        const MOST: usize = 9;
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        for _ in 1..=MOST {
            click(cx, started.window, ADD_ID);
        }
        assert!(shown(cx, started.window, commit_id(MOST)));
        assert!(!shown(cx, started.window, commit_id(MOST + 1)));
        assert_eq!(change_choices(cx, &started).len(), MOST + 1, "nine commits and Keep in @");
    }

    #[gpui_kit::test]
    fn split_waits_for_a_change_and_a_description_in_each_commit(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, reports) = start(cx, &fixture);
        let before = fixture.working_copy_commit();
        click(cx, started.window, SPLIT_ID);
        send(cx, &started, "1");
        click(cx, started.window, SPLIT_ID);
        assert_eq!(fixture.working_copy_commit().commit, before.commit, "no description yet");
        assert_eq!(started.finished.codes(), []);
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SPLIT_ID);
        let first = named(&fixture, "Spell out two");
        let spelled = b"1\nTWO\n3\n4\n5\n6\n7\n";
        assert_eq!(fixture.held_in(&first.commit, "a.txt"), Held::File(spelled.to_vec()));
        assert_eq!(fixture.held_in(&first.commit, "b.txt"), Held::File(B_BEFORE.to_vec()));
        let at = fixture.working_copy_commit();
        assert_eq!(at.change_id, before.change_id);
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&first.commit.commit));
        assert_eq!(*reports.borrow(), ["Split 1 change into 1 commit"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// `split --review` (spec §7.5.6): the window opens with the new commits, the choices and
    /// the placement of the proposal, and Done writes them.
    #[gpui_kit::test]
    fn a_proposal_opens_with_its_commits_choices_and_placement_and_done_writes_it(
        cx: &mut TestAppContext,
    ) {
        let (fixture, base) = working_copy();
        let root = fixture.root().as_std_path();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let plain = SplitRequest {
            rev: None,
            paths: &[],
            commits: &[],
            to: &[],
            lines: &[],
            placement: Placement::default(),
            apply: false,
            listed_at: None,
        };
        let operation = merge_session::jj_native::split(root, &[], &plain, &discovery)
            .expect("the changes of @ list")
            .listing;
        let commits = ["Spell out the numbers".to_owned(), "Shout x".to_owned()];
        // Change 2 stays, but its line 6 of a.txt, removed and added as SIX, goes into
        // commit 1.
        let six = [
            LineTo { change: 2, side: LineSide::Removed, lines: 5..6, commit: 1 },
            LineTo { change: 2, side: LineSide::Added, lines: 5..6, commit: 1 },
        ];
        let proposed = SplitRequest {
            commits: &commits,
            to: &[(1, 1), (3, 2)],
            lines: &six,
            placement: Placement::Parallel,
            listed_at: Some(&operation),
            ..plain
        };
        let listed = merge_session::jj_native::split(root, &[], &proposed, &discovery)
            .expect("the proposal lists");
        let start = SplitStart {
            cwd: root.to_owned(),
            rev: None,
            paths: Vec::new(),
            listed: Some(listed),
            proposal: Some(Proposal {
                commits: commits.to_vec(),
                placement: Placement::Parallel,
                notes: Vec::new(),
            }),
            json: false,
            settings: WindowSettings::default(),
            discovery,
        };
        let reports = Reports::default();
        let record = std::rc::Rc::clone(&reports);
        let report = move |text: &str| record.borrow_mut().push(text.to_owned());
        let started = crate::common::start_tool(cx, start, |start, exit, cx| {
            split_window::start(start, report, exit, cx)
        });
        // Each line of change 2 goes into commit 1, so the window shows it there.
        assert_eq!(targets(cx, &started.view), [Some(1), Some(1), Some(2)]);
        let blocked = cx.read(|cx| started.view.read(cx).split_blocked(cx).map(|t| t.to_string()));
        assert_eq!(blocked, None, "each commit has a change and a description");
        let focus = cx.read(|cx| started.view.read(cx).changes_focus_handle());
        crate::common::act(cx, started.window, |window, cx| window.focus(&focus, cx));
        press(cx, started.window, "enter");
        assert_eq!(*reports.borrow(), ["Split 3 changes into 2 commits"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        let (numbers, shout) =
            (named(&fixture, "Spell out the numbers"), named(&fixture, "Shout x"));
        assert_eq!(fixture.held_in(&numbers.commit, "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(fixture.held_in(&numbers.commit, "b.txt"), Held::File(B_BEFORE.to_vec()));
        assert_eq!(fixture.held_in(&shout.commit, "a.txt"), Held::File(A_BEFORE.to_vec()));
        assert_eq!(fixture.held_in(&shout.commit, "b.txt"), Held::File(B_AFTER.to_vec()));
        // In parallel, each new commit is a child of the parent of @, and @ stays on it.
        let at = fixture.working_copy_commit();
        for commit in [&numbers.commit, &shout.commit, &at] {
            assert_eq!(fixture.parents_of(commit), std::slice::from_ref(&base.commit));
        }
    }

    /// `split --review --note` (spec §7.5.6): the row over the panes shows the reason for the
    /// choice of the current change, escaped, until the window lists again.
    #[gpui_kit::test]
    fn the_reason_of_the_current_change_shows_over_the_panes_until_a_refresh(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let root = fixture.root().as_std_path();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let request = SplitRequest {
            rev: None,
            paths: &[],
            commits: &[],
            to: &[],
            lines: &[],
            placement: Placement::default(),
            apply: false,
            listed_at: None,
        };
        let listed = merge_session::jj_native::split(root, &[], &request, &discovery)
            .expect("the changes of @ list");
        let notes = vec![(1, "Spells out the number".to_owned()), (3, "\u{202e}x".to_owned())];
        let start = SplitStart {
            cwd: root.to_owned(),
            rev: None,
            paths: Vec::new(),
            listed: Some(listed),
            proposal: Some(Proposal {
                commits: vec!["One".to_owned()],
                placement: Placement::UnderWorkingCopy,
                notes,
            }),
            json: false,
            settings: WindowSettings::default(),
            discovery,
        };
        let started = crate::common::start_tool(cx, start, |start, exit, cx| {
            split_window::start(start, |_| {}, exit, cx)
        });
        assert_eq!(label(cx, started.window, REASON_ID), "Spells out the number");
        press(cx, started.window, "secondary-down");
        assert!(!shown(cx, started.window, REASON_ID), "change 2 has no reason");
        press(cx, started.window, "secondary-down");
        assert_eq!(label(cx, started.window, REASON_ID), "\\u202ex");
        click(cx, started.window, REFRESH_ID);
        assert_eq!(current(cx, &started.view), Some(0));
        assert!(!shown(cx, started.window, REASON_ID), "a new listing has new numbers");
    }

    #[gpui_kit::test]
    fn split_says_why_it_is_off_and_enter_writes_it(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, reports) = start(cx, &fixture);
        let blocked = |cx: &mut TestAppContext| {
            cx.read(|cx| started.view.read(cx).split_blocked(cx).map(|text| text.to_string()))
        };
        assert_eq!(blocked(cx).as_deref(), Some("Commit 1 has no change"));
        // The status line says it too, as a tooltip shows only on hover.
        assert_eq!(label(cx, started.window, split_window::NOTE_ID), "Commit 1 has no change");
        // Enter does nothing while Split is off.
        press(cx, started.window, "enter");
        assert_eq!(started.finished.codes(), []);
        send(cx, &started, "1");
        assert_eq!(blocked(cx).as_deref(), Some("Commit 1 has no description"));
        click(cx, started.window, ADD_ID);
        describe(cx, &started, 1, "Spell out two");
        // The first commit that holds Split back names the reason.
        assert_eq!(blocked(cx).as_deref(), Some("Commit 2 has no change"));
        send(cx, &started, "0");
        send(cx, &started, "2");
        assert_eq!(blocked(cx).as_deref(), Some("Commit 2 has no description"));
        assert_eq!(label(cx, started.window, split_window::NOTE_ID), "Commit 2 has no description");
        describe(cx, &started, 2, "Shout x");
        assert_eq!(blocked(cx), None);
        // Enter in the files writes the split, as the default action.
        let focus = cx.read(|cx| started.view.read(cx).changes_focus_handle());
        crate::common::act(cx, started.window, |window, cx| window.focus(&focus, cx));
        press(cx, started.window, "enter");
        assert_eq!(*reports.borrow(), ["Split 2 changes into 2 commits"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn the_panes_show_at_minus_in_grey_and_added_lines_in_green(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme as _;
        use gpui_kit::{Hsla, rgb};
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let dark = cx.read(|cx| cx.theme().is_dark());
        // STYLE.md: @- takes grey 737373 light and a6a6a6 dark. Spec §6.4: resolved is
        // 22c358 light and 67e491 dark, under bands of 0.18 light and 0.28 dark.
        let (removed, added, alpha) =
            if dark { (0xa6_a6_a6, 0x67_e4_91, 0.28) } else { (0x73_73_73, 0x22_c3_58, 0.18) };
        let band = |hex: u32| Some(Hsla { a: alpha, ..Hsla::from(rgb(hex)) });
        // Change 1 is line 2 of a.txt on both sides, from 0 line 1.
        assert_eq!(band_at(cx, &started, Side::Left, 1), band(removed), "@- shows what @ removes");
        assert_eq!(band_at(cx, &started, Side::Right, 1), band(added), "@ shows what it adds");
        assert_eq!(band_at(cx, &started, Side::Right, 0), None, "unchanged line 1 has no band");
    }

    #[gpui_kit::test]
    fn a_change_takes_the_colour_of_its_commit_on_the_at_side_alone(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme as _;
        use gpui_kit::{Hsla, rgb};
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let dark = cx.read(|cx| cx.theme().is_dark());
        let (removed, added, alpha) =
            if dark { (0xa6_a6_a6, 0x67_e4_91, 0.28) } else { (0x73_73_73, 0x22_c3_58, 0.18) };
        click(cx, started.window, ADD_ID);
        // Change 1 goes to commit 2, and the current change moves to change 2, line 6.
        press(cx, started.window, "2");
        let commit_two = Some(Hsla { a: alpha, ..split_window::COMMIT_COLOURS[1] });
        // @- shows what @ removes, whatever commit takes the change.
        let before = Some(Hsla { a: alpha, ..Hsla::from(rgb(removed)) });
        assert_eq!(band_at(cx, &started, Side::Left, 1), before);
        assert_eq!(band_at(cx, &started, Side::Right, 1), commit_two);
        // Change 2 stays in @, in the colour of what @ adds.
        let stays = Some(Hsla { a: alpha, ..Hsla::from(rgb(added)) });
        assert_eq!(band_at(cx, &started, Side::Right, 5), stays);
        // Its dot sends change 1 on, back to @: its own colours come back.
        click(cx, started.window, dot_id(0, 0));
        assert_eq!(targets(cx, &started.view), [None, None, None]);
        assert_eq!(band_at(cx, &started, Side::Right, 1), stays);
    }

    /// `many.txt` changes every third of its 60 lines, so it holds 20 changes, more than its
    /// row has dots for. `small.txt` holds one change, change 21.
    fn many_changes() -> Fixture {
        let lines = |change: bool| -> Vec<u8> {
            (0..60)
                .map(|n| if change && n % 3 == 1 { format!("NEW {n}\n") } else { format!("{n}\n") })
                .collect::<String>()
                .into_bytes()
        };
        let fixture = Fixture::new();
        let files = [("many.txt", lines(false)), ("small.txt", b"x\n".to_vec())];
        let files: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (*p, b.as_slice())).collect();
        let base = fixture.commit_on(&[], "base", &files);
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("many.txt"), lines(true)).expect("many.txt is written");
        std::fs::write(fixture.root().join("small.txt"), b"X\n").expect("small.txt is written");
        fixture
    }

    #[gpui_kit::test]
    fn a_file_with_more_changes_than_dots_shows_a_count_for_each_commit(cx: &mut TestAppContext) {
        let fixture = many_changes();
        let (started, _) = start(cx, &fixture);
        let window = started.window;
        assert_eq!(targets(cx, &started.view).len(), 21);
        assert!(!shown(cx, window, dot_id(0, 0)), "many.txt shows no dots");
        assert_eq!(label(cx, window, count_id(0, None)), "@: 20 changes");
        assert!(!shown(cx, window, count_id(0, Some(1))), "no change goes to commit 1");
        assert_eq!(label(cx, window, dot_id(1, 0)), "Change 21 stays in @");
        assert!(!shown(cx, window, count_id(1, None)), "small.txt shows its dot");
        // Change 1 stays in @, change 2 goes to commit 1, and change 3 becomes current.
        press(cx, window, "0");
        press(cx, window, "1");
        assert_eq!(label(cx, window, count_id(0, Some(1))), "Commit 1: 1 change");
        assert_eq!(label(cx, window, count_id(0, None)), "@: 19 changes");
        // Commit 1 comes before @, in the order of the file's menu, though @ holds change 1.
        let mut at = |id| bounds(cx, window, id).origin.x;
        assert!(at(count_id(0, Some(1))) < at(count_id(0, None)));
        // A click on a count goes to the next change it counts after the current change, and
        // from its last change back to its first.
        assert_eq!(current(cx, &started.view), Some(2));
        click(cx, window, count_id(0, None));
        assert_eq!(current(cx, &started.view), Some(3));
        click(cx, window, count_id(0, None));
        assert_eq!(current(cx, &started.view), Some(4));
        click(cx, window, count_id(0, Some(1)));
        assert_eq!(current(cx, &started.view), Some(1));
        click(cx, window, count_id(0, Some(1)));
        assert_eq!(current(cx, &started.view), Some(1), "commit 1 counts one change");
        click(cx, window, count_id(0, None));
        assert_eq!(
            current(cx, &started.view),
            Some(2),
            "change 2 goes to commit 1, so change 3 is next"
        );
        // From the last change, change 20, @'s count goes back to change 1.
        for _ in 0..17 {
            click(cx, window, count_id(0, None));
        }
        assert_eq!(current(cx, &started.view), Some(19));
        click(cx, window, count_id(0, None));
        assert_eq!(current(cx, &started.view), Some(0));
    }

    #[gpui_kit::test]
    fn counts_past_the_fifth_go_into_one_badge_that_walks_its_changes(cx: &mut TestAppContext) {
        let fixture = many_changes();
        let (started, _) = start(cx, &fixture);
        let window = started.window;
        for _ in 0..4 {
            click(cx, window, ADD_ID);
        }
        for key in ["1", "2", "3", "4", "5"] {
            send(cx, &started, key);
        }
        let routed = [Some(1), Some(2), Some(3), Some(4), Some(5), None];
        assert_eq!(targets(cx, &started.view)[..6], routed);
        // Six groups: @ stays, commits 1 to 3 come first, and 4 and 5 share the last badge.
        for commit in 1..=3 {
            let name = format!("Commit {commit}: 1 change");
            assert_eq!(label(cx, window, count_id(0, Some(commit))), name);
        }
        assert_eq!(label(cx, window, count_id(0, None)), "@: 15 changes");
        assert!(!shown(cx, window, count_id(0, Some(4))));
        assert!(!shown(cx, window, count_id(0, Some(5))));
        assert_eq!(label(cx, window, rest_count_id(0)), "2 changes go to 2 other commits");
        let order = [
            count_id(0, Some(1)),
            count_id(0, Some(2)),
            count_id(0, Some(3)),
            count_id(0, None),
            rest_count_id(0),
        ];
        let at = order.map(|id| bounds(cx, window, id));
        assert!(at.windows(2).all(|pair| pair[0].right() < pair[1].left()), "{at:?}");
        // Five 24 px badges with 4 px between them.
        assert_eq!(at[4].right() - at[0].left(), gpui_kit::px(136.));
        // The last badge walks changes 4 and 5 in file order, then starts again.
        assert_eq!(current(cx, &started.view), Some(5));
        click(cx, window, rest_count_id(0));
        assert_eq!(current(cx, &started.view), Some(3));
        click(cx, window, rest_count_id(0));
        assert_eq!(current(cx, &started.view), Some(4));
        click(cx, window, rest_count_id(0));
        assert_eq!(current(cx, &started.view), Some(3));
    }

    #[gpui_kit::test]
    fn the_ruler_shows_a_change_in_the_colour_of_its_commit(cx: &mut TestAppContext) {
        /// How much of its colour a change's ruler mark takes (`DESIGN.md` §E4).
        const SOFT_MARK: f32 = 0.6;
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let ruler_at = |cx: &mut TestAppContext, line| {
            cx.read(|cx| {
                let view = started.view.read(cx);
                view.shown_diff(cx).expect("a file shows").read(cx).ruler_at(line, cx)
            })
        };
        // Change 1 is line 2 of a.txt, change 2 line 6. Both stay in @ at the start.
        let stays = ruler_at(cx, 1).expect("change 1 has a mark");
        assert_eq!(ruler_at(cx, 5), Some(stays));
        assert_eq!(ruler_at(cx, 0), None, "unchanged line 1 has no mark");
        click(cx, started.window, ADD_ID);
        press(cx, started.window, "2");
        let commit_two = split_window::COMMIT_COLOURS[1].opacity(SOFT_MARK);
        assert_eq!(ruler_at(cx, 1), Some(commit_two));
        assert_eq!(ruler_at(cx, 5), Some(stays), "change 2 stays in @");
        // Its dot sends change 1 on, back to @: its mark takes the colour of @ again.
        click(cx, started.window, dot_id(0, 0));
        assert_eq!(ruler_at(cx, 1), Some(stays));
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
    fn a_block_that_at_deletes_goes_to_a_commit_by_key_and_not_from_at_minus(
        cx: &mut TestAppContext,
    ) {
        // @ deletes the middle two lines of c.txt: one change, with lines on @- alone.
        let fixture = Fixture::new();
        let c_before: &[u8] = b"keep\nold 1\nold 2\nend\n";
        let base = fixture.commit_on(&[], "base", &[("c.txt", c_before)]);
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), b"keep\nend\n").expect("c.txt is written");
        let (started, _) = start(cx, &fixture);
        assert_eq!(current(cx, &started.view), Some(0));
        press(cx, started.window, "1");
        assert_eq!(targets(cx, &started.view), [Some(1)]);
        // @- keeps the colour of what @ removes, and its gutter routes nothing.
        let left = cx.read(|cx| {
            let view = started.view.read(cx);
            view.shown_diff(cx).expect("a file shows").read(cx).band_at(Side::Left, 1, cx)
        });
        assert_ne!(left.map(|colour| colour.h), Some(split_window::COMMIT_COLOURS[0].h));
        click_mark(cx, &started, Side::Left, 2);
        assert_eq!(targets(cx, &started.view), [Some(1)]);
    }

    #[gpui_kit::test]
    fn a_click_in_at_minus_leaves_the_current_change(cx: &mut TestAppContext) {
        // "1\n2\n3\n4\n5\n" is 10 bytes: the caret goes to the start of 6 on @-, change 2.
        const SIX: usize = 10;
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let left = editor(cx, &started, Side::Left);
        // A click focuses the pane, then places the caret.
        crate::common::act(cx, started.window, |window, cx| {
            left.update(cx, |state, cx| state.focus(window, cx));
        });
        left.update(cx, |state, cx| state.set_selected_range(SIX..SIX, cx));
        cx.run_until_parked();
        assert_eq!(current(cx, &started.view), Some(0));
    }

    /// The shown file's editor on `side`.
    fn editor(cx: &mut TestAppContext, started: &Started, side: Side) -> Entity<EditorState> {
        cx.read(|cx| {
            let view = started.view.read(cx);
            view.shown_diff(cx).expect("a file shows").read(cx).editor(side).clone()
        })
    }

    #[gpui_kit::test]
    fn the_panes_take_the_change_ids_of_the_parent_and_at(cx: &mut TestAppContext) {
        // jj shows a change ID by its first 8 letters.
        const SHORT: usize = 8;
        let (fixture, base) = working_copy();
        let (started, _) = start(cx, &fixture);
        let at = fixture.working_copy_commit();
        let title = |cx: &mut TestAppContext, side| {
            cx.read(|cx| {
                let view = started.view.read(cx);
                let diff = view.shown_diff(cx).expect("a file shows").read(cx);
                diff.heading_text(side).title.to_string()
            })
        };
        assert_eq!(title(cx, Side::Left), base.change_id[..SHORT]);
        assert_eq!(title(cx, Side::Right), format!("@ {}", &at.change_id[..SHORT]));
    }

    #[gpui_kit::test]
    fn a_click_in_the_lines_of_a_change_makes_it_current(cx: &mut TestAppContext) {
        // "1\nTWO\n3\n4\n5\n" is 12 bytes: the caret goes to the start of SIX, change 2.
        const SIX: usize = 12;
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        assert_eq!(current(cx, &started.view), Some(0));
        let right = editor(cx, &started, Side::Right);
        right.update(cx, |state, cx| state.set_selected_range(SIX..SIX, cx));
        cx.run_until_parked();
        assert_eq!(current(cx, &started.view), Some(1));
        // A click on unchanged line 1 leaves the current change.
        right.update(cx, |state, cx| state.set_selected_range(0..0, cx));
        cx.run_until_parked();
        assert_eq!(current(cx, &started.view), Some(1));
        // The keys route the change the click made current.
        press(cx, started.window, "1");
        assert_eq!(targets(cx, &started.view), [None, Some(1), None]);
    }

    #[gpui_kit::test]
    fn a_click_in_the_gap_of_a_deleted_block_makes_it_current(cx: &mut TestAppContext) {
        // @ deletes lines 2 and 3 of c.txt, change 1, and changes its last line, change 2.
        let fixture = Fixture::new();
        let c_before: &[u8] = b"keep\nold 1\nold 2\nend\nlast\n";
        let base = fixture.commit_on(&[], "base", &[("c.txt", c_before)]);
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        let c_after: &[u8] = b"keep\nend\nLAST\n";
        std::fs::write(fixture.root().join("c.txt"), c_after).expect("c.txt is written");
        let (started, _) = start(cx, &fixture);
        press(cx, started.window, "secondary-down");
        assert_eq!(current(cx, &started.view), Some(1));
        // The gap on @ stands above its line 2, end.
        let right = editor(cx, &started, Side::Right);
        right.update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::SpacerClick { line: 1 });
        });
        cx.run_until_parked();
        assert_eq!(current(cx, &started.view), Some(0));
        press(cx, started.window, "1");
        assert_eq!(targets(cx, &started.view), [Some(1), None]);
    }

    /// The marks and fills of the gaps in the shown file's `side` pane.
    fn gap_marks(
        cx: &mut TestAppContext,
        started: &Started,
        side: Side,
    ) -> Vec<(String, Option<gpui_kit::Hsla>)> {
        let editor = editor(cx, started, side);
        cx.read(|cx| {
            let notes = editor.read(cx).spacer_notes();
            notes
                .iter()
                .filter_map(|note| Some((note.gutter_mark()?.label().to_string(), note.fill())))
                .collect()
        })
    }

    /// The text colour of the badge of each gap mark in the shown file's `side` pane, and
    /// whether the mark draws a strip.
    fn gap_badges(
        cx: &mut TestAppContext,
        started: &Started,
        side: Side,
    ) -> Vec<(Option<gpui_kit::Hsla>, bool)> {
        let editor = editor(cx, started, side);
        cx.read(|cx| {
            let notes = editor.read(cx).spacer_notes();
            let marks = notes.iter().filter_map(|note| note.gutter_mark());
            marks.map(|mark| (mark.badge(), mark.has_strip())).collect()
        })
    }

    #[gpui_kit::test]
    fn the_gap_of_a_deleted_block_shows_its_commit_and_routes_it(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme as _;
        // @ deletes lines 2 and 3 of c.txt: on the @ side the change is a gap above end.
        let fixture = Fixture::new();
        let c_before: &[u8] = b"keep\nold 1\nold 2\nend\n";
        let base = fixture.commit_on(&[], "base", &[("c.txt", c_before)]);
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), b"keep\nend\n").expect("c.txt is written");
        let (started, _) = start(cx, &fixture);
        let alpha = if cx.read(|cx| cx.theme().is_dark()) { 0.28 } else { 0.18 };
        // With one new commit, a change in @ shows a hollow mark on the hatching alone.
        assert_eq!(gap_marks(cx, &started, Side::Right), [("○".to_owned(), None)]);
        // A click on the gap does what its mark does: on to commit 1.
        let right = editor(cx, &started, Side::Right);
        right.update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::SpacerClick { line: 1 });
        });
        cx.run_until_parked();
        assert_eq!(targets(cx, &started.view), [Some(1)]);
        let band = gpui_kit::Hsla { a: alpha, ..split_window::COMMIT_COLOURS[0] };
        // Selected into the one new commit, the mark fills; with two commits, each change
        // takes the number of its commit, or @.
        assert_eq!(gap_marks(cx, &started, Side::Right), [("●".to_owned(), Some(band))]);
        // The band shows the block: its mark draws no strip.
        assert_eq!(gap_badges(cx, &started, Side::Right), [(None, false)], "a dot needs no badge");
        click(cx, started.window, ADD_ID);
        assert_eq!(gap_marks(cx, &started, Side::Right), [("1".to_owned(), Some(band))]);
        // A number stands apart from the line numbers in the text colour, on the pale band of
        // its commit, as the commit column shows it.
        let ink = cx.read(|cx| cx.theme().foreground);
        assert_eq!(gap_badges(cx, &started, Side::Right), [(Some(ink), false)]);
        let fill = cx.read(|cx| {
            let notes = right.read(cx).spacer_notes();
            notes
                .iter()
                .filter_map(|note| note.gutter_mark())
                .map(gpui_kit::base::input::GutterMark::color)
                .collect::<Vec<_>>()
        });
        assert_eq!(fill, [band]);
        click(cx, started.window, remove_id(2));
        assert_eq!(gap_marks(cx, &started, Side::Right), [("●".to_owned(), Some(band))]);
        // A click sends it back to @, and its mark empties again.
        right.update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::SpacerClick { line: 1 });
        });
        cx.run_until_parked();
        assert_eq!(gap_marks(cx, &started, Side::Right), [("○".to_owned(), None)]);
        // @- shows no gap marks.
        assert_eq!(gap_marks(cx, &started, Side::Left), []);
    }

    #[gpui_kit::test]
    fn the_gap_keeps_its_mark_while_another_change_is_current(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme as _;
        // @ deletes lines 2 and 3 of c.txt, change 1, and changes its last line, change 2.
        let fixture = Fixture::new();
        let c_before: &[u8] = b"keep\nold 1\nold 2\nend\nlast\n";
        let base = fixture.commit_on(&[], "base", &[("c.txt", c_before)]);
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        let c_after: &[u8] = b"keep\nend\nLAST\n";
        std::fs::write(fixture.root().join("c.txt"), c_after).expect("c.txt is written");
        let (started, _) = start(cx, &fixture);
        let alpha = if cx.read(|cx| cx.theme().is_dark()) { 0.28 } else { 0.18 };
        let band = gpui_kit::Hsla { a: alpha, ..split_window::COMMIT_COLOURS[0] };
        // 1 sends the gap's change to the commit and makes change 2 current.
        press(cx, started.window, "1");
        assert_eq!(current(cx, &started.view), Some(1));
        assert_eq!(gap_marks(cx, &started, Side::Right), [("●".to_owned(), Some(band))]);
        press(cx, started.window, "secondary-up");
        press(cx, started.window, "secondary-down");
        assert_eq!(gap_marks(cx, &started, Side::Right), [("●".to_owned(), Some(band))]);
    }

    #[gpui_kit::test]
    fn save_writes_the_commits_and_lists_what_stays_in_at(cx: &mut TestAppContext) {
        const SHORT: usize = 8;
        let (fixture, base) = working_copy();
        let (started, reports) = start(cx, &fixture);
        let before = fixture.working_copy_commit();
        // Save waits for what Split waits for.
        click(cx, started.window, SAVE_ID);
        assert_eq!(fixture.working_copy_commit().commit, before.commit, "no change yet");
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        let first = named(&fixture, "Spell out two");
        let spelled = b"1\nTWO\n3\n4\n5\n6\n7\n";
        assert_eq!(fixture.held_in(&first.commit, "a.txt"), Held::File(spelled.to_vec()));
        assert_eq!(first.parents, std::slice::from_ref(&base.commit));
        let at = fixture.working_copy_commit();
        assert_eq!(at.change_id, before.change_id);
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&first.commit.commit));
        assert_eq!(*reports.borrow(), ["Split 1 change into 1 commit"]);
        // The window stays open on the two changes left in @, each in @, and one empty commit.
        assert_eq!(started.finished.codes(), []);
        assert_eq!(label(cx, started.window, SUMMARY_ID), "2 hunks");
        assert_eq!(targets(cx, &started.view), [None, None]);
        // The saved commit shows its change ID.
        let id = &first.commit.change_id[..SHORT];
        assert_eq!(label(cx, started.window, saved_id(0)), format!("{id} Spell out two · 1 hunk"));
        // A second round goes between the saved commit and @. Its field starts empty: the
        // description is the typed text alone.
        send(cx, &started, "1");
        describe(cx, &started, 1, "Shout six");
        click(cx, started.window, SPLIT_ID);
        let second = named(&fixture, "Shout six");
        assert_eq!(second.parents, std::slice::from_ref(&first.commit.commit));
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&second.commit.commit));
        assert_eq!(fixture.held_in(&at, "b.txt"), Held::File(B_AFTER.to_vec()));
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn skipped_paths_show_under_the_lists(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        // @ is a merge whose parents conflict at c.txt; the resolution on disk changes it.
        fixture.three_way("c.txt", [b"base\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), b"resolved\n").expect("c.txt is written");
        std::fs::write(fixture.root().join("d.txt"), b"d\n").expect("d.txt is written");
        let (started, _) = start(cx, &fixture);
        assert_eq!(
            label(cx, started.window, split_window::SKIPPED_ID),
            "Skipped c.txt: conflicted in the parents"
        );
    }

    #[gpui_kit::test]
    fn the_note_shares_the_line_of_the_title_bar(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        assert_eq!(label(cx, started.window, split_window::NOTE_ID), "Commit 1 has no change");
        let ids = (SUMMARY_ID, split_window::NOTE_ID, REFRESH_ID);
        crate::common::tool_window::assert_note_in_title_bar(cx, started.window, ids);
        // The heading of the files stands right under the title bar, then the first file at the
        // list inset under the heading: a list under its own header.
        let first = bounds(cx, started.window, file_id(0)).top();
        assert_eq!(first, UNDER_TITLE_BAR + crate::common::tool_window::LIST_TOP);
    }

    #[gpui_kit::test]
    fn the_lists_stay_in_place_as_a_blocker_comes_and_goes(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let blocked = bounds(cx, started.window, COMMITS_ID);
        assert!(cx.read(|cx| started.view.read(cx).split_blocked(cx)).is_some());
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        assert_eq!(cx.read(|cx| started.view.read(cx).split_blocked(cx)), None);
        assert_eq!(bounds(cx, started.window, COMMITS_ID), blocked);
    }

    /// Whether Undo shows and a click on it changes nothing: no report and no note.
    fn undo_is_off(cx: &mut TestAppContext, started: &Started, reports: &Reports) -> bool {
        assert!(shown(cx, started.window, UNDO_ID), "Undo always shows in jj");
        let note =
            |cx: &mut TestAppContext| cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        let before = (reports.borrow().len(), note(cx));
        click(cx, started.window, UNDO_ID);
        before == (reports.borrow().len(), note(cx))
    }

    /// `--review --json` (spec §7.5.6): each write and each Undo prints one JSON line, a
    /// write as `--apply --json` prints it.
    #[gpui_kit::test]
    fn under_json_each_write_and_undo_reports_one_json_line(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, reports) = start_reporting(cx, &fixture, None, true);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        click(cx, started.window, UNDO_ID);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell it out");
        click(cx, started.window, SPLIT_ID);
        let lines = reports.borrow().clone();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines.iter().all(|line| !line.contains('\n')), "{lines:?}");
        let parsed: Vec<serde_json::Value> =
            lines.iter().map(|line| serde_json::from_str(line).expect("JSON")).collect();
        let [saved, undone, done] = &parsed[..] else { panic!("three lines") };
        assert_eq!((&saved["event"], &saved["command"]), (&"write".into(), &"split".into()));
        assert_eq!(saved["written"], true);
        assert_eq!(saved["changes"][0]["to"], 1);
        assert_eq!(saved["changes"][2]["to"], serde_json::Value::Null);
        assert_eq!(saved["commits"][0]["description"], "Spell out two");
        assert_eq!(
            *undone,
            serde_json::json!({
                "event": "undo",
                "command": "split",
                "operation": saved["operation"],
                "stale": false,
            })
        );
        assert_eq!(done["event"], "write");
        assert_eq!(done["changes"][0]["to"], 1);
        assert_eq!(done["commits"][0]["description"], "Spell it out");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn undo_after_a_save_puts_the_commits_back_and_lists_again(cx: &mut TestAppContext) {
        let (fixture, base) = working_copy();
        let (started, reports) = start(cx, &fixture);
        let before = fixture.working_copy_commit();
        assert!(undo_is_off(cx, &started, &reports), "nothing to undo before a Save");
        let header = [REFRESH_ID, UNDO_ID, SAVE_ID, SPLIT_ID];
        let placed = header.map(|id| bounds(cx, started.window, id));
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        assert!(shown(cx, started.window, saved_id(0)));
        assert_eq!(header.map(|id| bounds(cx, started.window, id)), placed, "no button moves");
        let [refresh, undo, save, _] = placed;
        assert!(refresh.right() < undo.left() && undo.right() <= save.left());
        click(cx, started.window, UNDO_ID);
        let at = fixture.working_copy_commit();
        assert_eq!(at.commit, before.commit);
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&base.commit));
        assert!(fixture.visible_commits().iter().all(|v| v.description != "Spell out two"));
        assert_eq!(label(cx, started.window, SUMMARY_ID), "3 hunks");
        assert!(!shown(cx, started.window, saved_id(0)), "the undone commit has no row");
        let note = cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        assert_eq!(note.as_deref(), Some("The split is undone"));
        assert_eq!(reports.borrow()[1..], ["The split is undone"]);
        assert!(undo_is_off(cx, &started, &reports), "one undo for one Save");
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn undo_undoes_only_the_last_save(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Shout six");
        click(cx, started.window, SAVE_ID);
        assert!(shown(cx, started.window, saved_id(1)));
        click(cx, started.window, UNDO_ID);
        let first = named(&fixture, "Spell out two");
        assert!(fixture.visible_commits().iter().all(|v| v.description != "Shout six"));
        assert_eq!(
            fixture.parents_of(&fixture.working_copy_commit()),
            std::slice::from_ref(&first.commit.commit)
        );
        assert!(shown(cx, started.window, saved_id(0)), "the first Save keeps its row");
        assert!(!shown(cx, started.window, saved_id(1)));
        assert_eq!(label(cx, started.window, SUMMARY_ID), "2 hunks");
    }

    // The seeds order the old load after the new listing in some runs.
    #[gpui_kit::test(iterations = 40)]
    fn a_load_that_a_refresh_replaced_never_shows(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        crate::common::click_rendered(cx, started.window, REFRESH_ID);
        // The change sent is a choice, so Refresh asks first.
        cx.simulate_prompt_answer("Refresh");
        // The new listing sends every change back to `@`, and starts the load of a.txt.
        while targets(cx, &started.view).iter().any(Option::is_some) {
            assert!(cx.executor().tick(), "the listing lands");
        }
        let newer = b"1\nNEW\n3\n4\n5\n6\n7\n";
        std::fs::write(fixture.root().join("a.txt"), newer).expect("a.txt is written");
        crate::common::click_rendered(cx, started.window, REFRESH_ID);
        cx.run_until_parked();
        assert_eq!(panes(cx, &started.view), Some([text(A_BEFORE), text(newer)]));
    }

    /// Open the context menu of `id` and let it render.
    fn right_click(cx: &mut TestAppContext, started: &Started, id: impl Into<gpui_kit::ElementId>) {
        use gpui_kit::test::TestWindowExt as _;
        let id = id.into();
        crate::common::act(cx, started.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
    }

    /// Item `ix`, from 0, of the open context menu; a separator takes an index too.
    fn menu_item(ix: usize) -> gpui_kit::ElementId {
        gpui_kit::ElementId::Integer(ix as u64)
    }

    #[gpui_kit::test]
    fn the_menu_of_a_pane_routes_the_change_under_the_pointer_inside_a_selection(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::{Focusable as _, Modifiers, MouseButton, VisualTestContext};
        // In "1\nTWO\n3\n4\n5\nSIX\n7\n", TWO is bytes 2..5 and SIX starts at 12.
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let right = editor(cx, &started, Side::Right);
        // A selection over both changes, its caret in the second.
        right.update(cx, |state, cx| state.set_selected_range(1..14, cx));
        cx.run_until_parked();
        assert_eq!(current(cx, &started.view), Some(1));
        let two = cx.read(|cx| right.read(cx).range_to_bounds(&(2..5))).expect("TWO is drawn");
        assert_eq!(cx.read(|cx| right.read(cx).selected_range()), 1..14);
        let mut visual = VisualTestContext::from_window(started.window, cx);
        visual.simulate_mouse_down(two.center(), MouseButton::Right, Modifiers::default());
        visual.simulate_mouse_up(two.center(), MouseButton::Right, Modifiers::default());
        visual.run_until_parked();
        assert_eq!(current(cx, &started.view), Some(0));
        assert_eq!(cx.read(|cx| right.read(cx).selected_range()), 1..14);
        // A test cannot pick from the native menu of macOS and Windows, so the digit key stands
        // in for its item. The drawn menu of Linux takes focus, and closing it gives the focus
        // back to the pane.
        crate::common::act(cx, started.window, |window, cx| {
            right.read(cx).focus_handle(cx).focus(window, cx);
        });
        assert_eq!(current(cx, &started.view), Some(0));
        press(cx, started.window, "1");
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
    }

    #[gpui_kit::test]
    fn a_press_left_of_the_line_numbers_routes_the_change_of_its_row(cx: &mut TestAppContext) {
        use gpui_kit::{Modifiers, MouseButton, VisualTestContext, point, px};
        // In "1\nTWO\n3\n4\n5\nSIX\n7\n", TWO is bytes 2..5: change 0.
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let right = editor(cx, &started, Side::Right);
        let (gutter, two) = cx.read(|cx| {
            let state = right.read(cx);
            (state.text_bounds().expect("laid out"), state.range_to_bounds(&(2..5)))
        });
        let two = two.expect("TWO is drawn");
        // STYLE.md § Top panes: the 3 px bar, then the pick target, 18 px, before the numbers.
        let at = point(gutter.left() + px(3.) + px(9.), two.center().y);
        let mut visual = VisualTestContext::from_window(started.window, cx);
        visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        visual.run_until_parked();
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
    }

    #[gpui_kit::test]
    fn the_row_over_the_panes_names_the_current_change_and_its_commit(cx: &mut TestAppContext) {
        use crate::common::label;
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        assert_eq!(label(cx, started.window, CURRENT_ID), "1 a.txt Stays in @");
        press(cx, started.window, "1");
        press(cx, started.window, "secondary-up");
        assert_eq!(label(cx, started.window, CURRENT_ID), "1 a.txt → Commit 1");
    }

    #[gpui_kit::test]
    fn the_text_of_a_pane_starts_6_px_after_its_line_numbers(cx: &mut TestAppContext) {
        // In "1\nTWO\n3\n4\n5\nSIX\n7\n", TWO is bytes 2..5, at the start of its line.
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let right = editor(cx, &started, Side::Right);
        let (gutter, two) = cx.read(|cx| {
            let state = right.read(cx);
            (state.text_bounds().expect("laid out"), state.range_to_bounds(&(2..5)))
        });
        let two = two.expect("TWO is drawn");
        // STYLE.md § Gutter order: the 3 px bar, the 18 px routing column, three digits of
        // the monospace pane font, then the 6 px gap. Nothing stands after the numbers.
        let digit = two.size.width / 3.;
        let digits = 3.;
        let expected = gpui_kit::px(3.) + gpui_kit::px(18.) + digit * digits + gpui_kit::px(6.);
        assert_eq!(two.left() - gutter.left(), expected);
    }

    #[gpui_kit::test]
    fn a_press_in_the_mark_column_after_the_line_numbers_routes_nothing(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let right = editor(cx, &started, Side::Right);
        right.update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::GutterMarkClick {
                line: 1,
                column: gpui_kit::base::input::GutterMarkColumn::Inner,
            });
        });
        cx.run_until_parked();
        assert_eq!(targets(cx, &started.view), [None, None, None]);
    }

    #[gpui_kit::test]
    fn absorb_keeps_the_new_commits_and_sends_the_other_hunks_to_the_commits_that_wrote_them(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        describe(cx, &started, 1, "Spell out two");
        send(cx, &started, "1");
        click(cx, started.window, ABSORB_ID);
        let absorb = cx.read(|cx| started.view.read(cx).absorb_view()).expect("the absorb view");
        // The window shows the absorb view in place of the split view.
        assert!(shown(cx, started.window, merge_app::absorb_window::DONE_ID));
        assert!(!shown(cx, started.window, SPLIT_ID));
        let destinations = cx.read(|cx| absorb.read(cx).destinations().len());
        assert_eq!(destinations, 1, "base");
        click(cx, started.window, merge_app::absorb_window::DONE_ID);
        // One operation: change 1 into the new commit, the rest into base.
        let base = named(&fixture, "base");
        assert_eq!(
            fixture.held_in(&base.commit, "a.txt"),
            Held::File(b"1\n2\n3\n4\n5\nSIX\n7\n".to_vec())
        );
        assert_eq!(fixture.held_in(&base.commit, "b.txt"), Held::File(B_AFTER.to_vec()));
        let first = named(&fixture, "Spell out two");
        assert_eq!(first.parents, std::slice::from_ref(&base.commit.commit));
        assert_eq!(fixture.held_in(&first.commit, "a.txt"), Held::File(A_AFTER.to_vec()));
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn absorb_keeps_the_lines_sent_to_a_new_commit_and_the_other_lines_in_at(
        cx: &mut TestAppContext,
    ) {
        // One hunk: 2 becomes A, B and C. In @, A is bytes 2..4 and B 4..6.
        let fixture = one_file(b"1\n2\n3\n", b"1\nA\nB\nC\n3\n");
        let (started, _) = start(cx, &fixture);
        press_on_selection(cx, &started, Side::Right, 2..5, "1");
        describe(cx, &started, 1, "A and B");
        click(cx, started.window, ABSORB_ID);
        click(cx, started.window, merge_app::absorb_window::DONE_ID);
        let first = named(&fixture, "A and B");
        assert_eq!(
            fixture.held_in(&first.commit, "c.txt"),
            Held::File(b"1\n2\nA\nB\n3\n".to_vec())
        );
        let base = named(&fixture, "base");
        assert_eq!(fixture.held_in(&base.commit, "c.txt"), Held::File(b"1\n2\n3\n".to_vec()));
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.held_in(&at, "c.txt"), Held::File(b"1\nA\nB\nC\n3\n".to_vec()));
    }

    #[gpui_kit::test]
    fn absorb_after_the_repository_moved_on_keeps_the_split_view_and_its_choices(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let operation = fixture.operation_ids()[0].clone();
        // Change 3, in b.txt, goes to commit 1.
        press(cx, started.window, "secondary-down");
        press(cx, started.window, "secondary-down");
        send(cx, &started, "1");
        describe(cx, &started, 1, "Shout x");
        assert_eq!(targets(cx, &started.view), [None, None, Some(1)]);
        // A file added since the listing is change 1 now, and b.txt change 4.
        std::fs::write(fixture.root().join("0.txt"), b"0\n").expect("0.txt is written");
        let mut repo = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
        vcs::Repository::snapshot(&mut repo).expect("the snapshot");
        click(cx, started.window, ABSORB_ID);
        assert!(cx.read(|cx| started.view.read(cx).absorb_view()).is_none());
        assert!(shown(cx, started.window, SPLIT_ID));
        let short = &operation[..vcs_jj::SHORT_ID];
        let note = cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        assert_eq!(
            note,
            Some(format!(
                "checking the listing's operation: the repository changed since operation \
                 {short}; list the hunks again"
            ))
        );
        assert_eq!(targets(cx, &started.view), [None, None, Some(1)], "the choices stay");
        assert!(fixture.visible_commits().iter().all(|v| v.description != "Shout x"));
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn routes_and_descriptions_wait_while_the_absorb_listing_runs(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        // One update holds the click and the edits, so the listing cannot land between them.
        let changes = cx.read(|cx| started.view.read(cx).changes_focus_handle());
        crate::common::act(cx, started.window, gpui_kit::test::TestWindowExt::render_frame);
        crate::common::act(cx, started.window, |window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            window.click(ABSORB_ID, cx);
            window.click(description_id(1), cx);
            window.input(" later", cx);
            window.focus(&changes, cx);
            window.press("1", cx);
        });
        assert_eq!(targets(cx, &started.view), [Some(1), None, None], "change 2 stays");
        cx.run_until_parked();
        assert!(cx.read(|cx| started.view.read(cx).absorb_view()).is_some());
        click(cx, started.window, merge_app::absorb_window::DONE_ID);
        let first = named(&fixture, "Spell out two");
        assert_eq!(fixture.held_in(&first.commit, "a.txt"), Held::File(A_AFTER.to_vec()));
        let base = named(&fixture, "base");
        assert_eq!(
            fixture.held_in(&base.commit, "a.txt"),
            Held::File(b"1\n2\n3\n4\n5\nSIX\n7\n".to_vec()),
            "change 2 goes into base, where its lines were written"
        );
    }

    #[gpui_kit::test]
    fn closing_while_the_absorb_listing_runs_asks_and_discard_ends_the_run(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let commits = fixture.visible_commits().len();
        send(cx, &started, "1");
        crate::common::click_rendered(cx, started.window, ABSORB_ID);
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
        // The listing lands while the question waits: the split view stays.
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [], "the question holds the run");
        cx.simulate_prompt_answer("Discard");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert!(!is_open(cx, &started));
        assert_eq!(fixture.visible_commits().len(), commits, "nothing is written");
    }

    #[gpui_kit::test]
    fn keep_editing_while_the_absorb_listing_runs_keeps_the_split_view_and_its_choices(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        crate::common::click_rendered(cx, started.window, ABSORB_ID);
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        assert!(cx.read(|cx| started.view.read(cx).absorb_view()).is_none());
        assert!(shown(cx, started.window, SPLIT_ID));
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
        // The draft is open again: a route and a second Absorb take effect.
        send(cx, &started, "1");
        assert_eq!(targets(cx, &started.view), [Some(1), Some(1), None]);
        click(cx, started.window, ABSORB_ID);
        assert!(cx.read(|cx| started.view.read(cx).absorb_view()).is_some());
    }

    #[gpui_kit::test]
    fn undo_in_the_absorb_view_undoes_the_save_of_the_split_view(cx: &mut TestAppContext) {
        let (fixture, base) = working_copy();
        let (started, reports) = start(cx, &fixture);
        let before = fixture.working_copy_commit();
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        click(cx, started.window, ABSORB_ID);
        let absorb = cx.read(|cx| started.view.read(cx).absorb_view()).expect("the absorb view");
        click(cx, started.window, UNDO_ID);
        let at = fixture.working_copy_commit();
        assert_eq!(at.commit, before.commit);
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&base.commit));
        assert!(fixture.visible_commits().iter().all(|v| v.description != "Spell out two"));
        assert_eq!(reports.borrow()[1..], ["The split is undone"]);
        let note = cx.read(|cx| absorb.read(cx).note().map(str::to_owned));
        assert_eq!(note.as_deref(), Some("The split is undone"));
        assert_eq!(cx.read(|cx| absorb.read(cx).hunks().len()), 3, "the absorb view lists again");
        assert_eq!(started.finished.codes(), [], "the run goes on");
    }

    #[gpui_kit::test]
    fn the_absorb_view_keeps_the_rows_of_the_commits_that_save_wrote(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        // In parallel, the saved commit stands beside @: absorb lists it as no destination.
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, PLACEMENT_ID);
        click(cx, started.window, SAVE_ID);
        let first = named(&fixture, "Spell out two");
        click(cx, started.window, ABSORB_ID);
        let id = &first.commit.change_id[..8];
        assert_eq!(label(cx, started.window, saved_id(0)), format!("{id} Spell out two · 1 hunk"));
    }

    /// `base` holds `c.txt`; `@` on it changes the file on disk to `after`.
    fn one_file(before: &[u8], after: &[u8]) -> Fixture {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("c.txt", before)]);
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), after).expect("c.txt is written");
        fixture
    }

    /// Select `bytes` in the shown file's `side` pane, with the pane focused, and press `key`.
    fn press_on_selection(
        cx: &mut TestAppContext,
        started: &Started,
        side: Side,
        bytes: std::ops::Range<usize>,
        key: &str,
    ) {
        use gpui_kit::Focusable as _;
        let pane = editor(cx, started, side);
        crate::common::act(cx, started.window, |window, cx| {
            pane.read(cx).focus_handle(cx).focus(window, cx);
        });
        pane.update(cx, |state, cx| state.set_selected_range(bytes, cx));
        cx.run_until_parked();
        press(cx, started.window, key);
    }

    #[gpui_kit::test]
    fn a_digit_sends_the_selected_added_lines_of_a_hunk_and_the_hunk_stays_current(
        cx: &mut TestAppContext,
    ) {
        // One hunk: 2 becomes A, B and C. In @, "1\n" is bytes 0..2, A 2..4 and B 4..6.
        let fixture = one_file(b"1\n2\n3\n", b"1\nA\nB\nC\n3\n");
        let (started, reports) = start(cx, &fixture);
        press_on_selection(cx, &started, Side::Right, 2..5, "1");
        assert_eq!(current(cx, &started.view), Some(0));
        let commit_one = cx.read(|cx| {
            use gpui_kit::component::ActiveTheme as _;
            let alpha = if cx.theme().is_dark() { 0.28 } else { 0.18 };
            gpui_kit::Hsla { a: alpha, ..split_window::COMMIT_COLOURS[0] }
        });
        assert_eq!(band_at(cx, &started, Side::Right, 1), Some(commit_one), "A");
        assert_eq!(band_at(cx, &started, Side::Right, 2), Some(commit_one), "B");
        assert_ne!(band_at(cx, &started, Side::Right, 3), Some(commit_one), "C stays");
        // Commit 1 takes only lines, and that is a change.
        assert_eq!(label(cx, started.window, commit_id(1)), "Commit 1 · 1 hunk");
        describe(cx, &started, 1, "A and B");
        click(cx, started.window, SPLIT_ID);
        let first = named(&fixture, "A and B");
        assert_eq!(
            fixture.held_in(&first.commit, "c.txt"),
            Held::File(b"1\n2\nA\nB\n3\n".to_vec())
        );
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.held_in(&at, "c.txt"), Held::File(b"1\nA\nB\nC\n3\n".to_vec()));
        assert_eq!(*reports.borrow(), ["Split 1 change into 1 commit"]);
    }

    #[gpui_kit::test]
    fn a_digit_in_at_minus_sends_the_selected_removed_lines(cx: &mut TestAppContext) {
        // One hunk: 2 and 3 become X. In @-, "1\n2\n" is bytes 0..4 and 3 is 4..6.
        let fixture = one_file(b"1\n2\n3\n4\n", b"1\nX\n4\n");
        let (started, _) = start(cx, &fixture);
        press_on_selection(cx, &started, Side::Left, 4..5, "1");
        assert_eq!(current(cx, &started.view), Some(0), "the hunk stays current");
        // STYLE.md: @- takes grey 737373 light and a6a6a6 dark, under bands of 0.18 light and
        // 0.28 dark. @- stays grey, as in absorb: the commit colour is on the @ side alone.
        let grey = cx.read(|cx| {
            use gpui_kit::component::ActiveTheme as _;
            let (hex, alpha) =
                if cx.theme().is_dark() { (0xa6_a6_a6, 0.28) } else { (0x73_73_73, 0.18) };
            gpui_kit::Hsla { a: alpha, ..gpui_kit::Hsla::from(gpui_kit::rgb(hex)) }
        });
        assert_eq!(band_at(cx, &started, Side::Left, 2), Some(grey), "3 goes");
        assert_eq!(band_at(cx, &started, Side::Left, 1), Some(grey), "2 stays");
        describe(cx, &started, 1, "Drop three");
        click(cx, started.window, SPLIT_ID);
        let first = named(&fixture, "Drop three");
        assert_eq!(fixture.held_in(&first.commit, "c.txt"), Held::File(b"1\n2\n4\n".to_vec()));
    }

    #[gpui_kit::test]
    fn a_digit_without_a_selection_sends_the_whole_hunk_again(cx: &mut TestAppContext) {
        let fixture = one_file(b"1\n2\n3\n", b"1\nA\nB\nC\n3\n");
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        press_on_selection(cx, &started, Side::Right, 2..5, "1");
        // A caret is no selection: the whole hunk goes to commit 2.
        press_on_selection(cx, &started, Side::Right, 6..6, "2");
        assert_eq!(targets(cx, &started.view), [Some(2)]);
        let commit_two = cx.read(|cx| {
            use gpui_kit::component::ActiveTheme as _;
            let alpha = if cx.theme().is_dark() { 0.28 } else { 0.18 };
            gpui_kit::Hsla { a: alpha, ..split_window::COMMIT_COLOURS[1] }
        });
        for line in 1..4 {
            assert_eq!(band_at(cx, &started, Side::Right, line), Some(commit_two), "{line}");
        }
        // Commit 1 has nothing left.
        assert_eq!(label(cx, started.window, commit_id(1)), "Commit 1 · 0 hunks");
        assert_eq!(label(cx, started.window, commit_id(2)), "Commit 2 · 1 hunk");
    }

    #[gpui_kit::test]
    fn the_menu_of_a_file_sends_all_its_changes_to_a_commit_or_keeps_them(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        right_click(cx, &started, file_id(0));
        // Commit 1, commit 2, a separator, then @.
        assert_eq!(label(cx, started.window, menu_item(1)), "Send to commit 2");
        assert_eq!(label(cx, started.window, menu_item(3)), "Keep in @");
        click(cx, started.window, menu_item(1));
        assert_eq!(targets(cx, &started.view), [Some(2), Some(2), None]);
        right_click(cx, &started, file_id(0));
        click(cx, started.window, menu_item(3));
        assert_eq!(targets(cx, &started.view), [None, None, None]);
    }

    #[gpui_kit::test]
    fn shifted_digits_send_the_file_of_the_current_change(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        press(cx, started.window, "shift-1");
        assert_eq!(targets(cx, &started.view), [Some(1), Some(1), None]);
        assert_eq!(current(cx, &started.view), Some(0), "the file stays current");
        // No commit 2 yet: the key does nothing.
        press(cx, started.window, "shift-2");
        assert_eq!(targets(cx, &started.view), [Some(1), Some(1), None]);
        press(cx, started.window, "shift-0");
        assert_eq!(targets(cx, &started.view), [None, None, None]);
    }

    #[gpui_kit::test]
    fn done_after_a_save_with_nothing_sent_closes_and_writes_nothing(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, reports) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        let saved = fixture.working_copy_commit();
        click(cx, started.window, SPLIT_ID);
        assert_eq!(fixture.working_copy_commit().commit, saved.commit);
        assert_eq!(*reports.borrow(), ["Split 1 change into 1 commit"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn done_after_a_save_writes_the_lines_sent_to_a_commit(cx: &mut TestAppContext) {
        // Two hunks: 2 becomes TWO, and 6 becomes A and B.
        let after = b"1\nTWO\n3\n4\n5\nA\nB\n7\n";
        let fixture = one_file(b"1\n2\n3\n4\n5\n6\n7\n", after);
        let (started, reports) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        // In @, "1\nTWO\n3\n4\n5\n" is bytes 0..12 and A is 12..14.
        press_on_selection(cx, &started, Side::Right, 12..13, "1");
        describe(cx, &started, 1, "Add A");
        click(cx, started.window, SPLIT_ID);
        let second = named(&fixture, "Add A");
        assert_eq!(
            fixture.held_in(&second.commit, "c.txt"),
            Held::File(b"1\nTWO\n3\n4\n5\n6\nA\n7\n".to_vec())
        );
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&second.commit.commit));
        assert_eq!(fixture.held_in(&at, "c.txt"), Held::File(after.to_vec()));
        assert_eq!(
            *reports.borrow(),
            ["Split 1 change into 1 commit", "Split 1 change into 1 commit"]
        );
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn after_a_save_done_waits_while_a_change_goes_to_a_commit_without_a_description(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        send(cx, &started, "1");
        let saved = fixture.working_copy_commit();
        click(cx, started.window, SPLIT_ID);
        assert_eq!(fixture.working_copy_commit().commit, saved.commit);
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn after_a_save_done_keeps_a_new_description_that_has_no_change(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        describe(cx, &started, 1, "Draft");
        let blocked = cx.read(|cx| started.view.read(cx).split_blocked(cx).map(|t| t.to_string()));
        assert_eq!(blocked.as_deref(), Some("Commit 1 has no change"));
        click(cx, started.window, SPLIT_ID);
        assert_eq!(started.finished.codes(), [], "Done does not drop the draft");
        assert!(is_open(cx, &started));
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
    }

    #[gpui_kit::test]
    fn parallel_puts_each_new_commit_on_the_parents_of_at(cx: &mut TestAppContext) {
        let (fixture, base) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        send(cx, &started, "1");
        send(cx, &started, "0");
        send(cx, &started, "2");
        describe(cx, &started, 1, "Spell out two");
        describe(cx, &started, 2, "Shout x");
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Parallel");
        click(cx, started.window, SPLIT_ID);
        for description in ["Spell out two", "Shout x"] {
            assert_eq!(named(&fixture, description).parents, std::slice::from_ref(&base.commit));
        }
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&base.commit));
        let six = b"1\n2\n3\n4\n5\nSIX\n7\n";
        assert_eq!(fixture.held_in(&at, "a.txt"), Held::File(six.to_vec()));
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// A refresh that finds children of the source keeps `Parallel` and blocks the write
    /// until the user chooses `Under @` (spec §7.5.6).
    #[gpui_kit::test]
    fn a_source_that_gains_children_blocks_parallel_until_the_user_changes_it(
        cx: &mut TestAppContext,
    ) {
        const BLOCKED: &str = "@ has children: choose “Under @”, not “Parallel”";
        let (fixture, base) = working_copy();
        let (started, reports) = start(cx, &fixture);
        click(cx, started.window, PLACEMENT_ID);
        let at = fixture.working_copy_commit();
        fixture.commit_over(&[&at], "child", &[]);
        click(cx, started.window, REFRESH_ID);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Parallel");
        assert_eq!(label(cx, started.window, split_window::NOTE_ID), BLOCKED);
        for write in [SAVE_ID, SPLIT_ID] {
            click(cx, started.window, write);
        }
        assert_eq!(*reports.borrow(), Vec::<String>::new(), "nothing is written");
        assert_eq!(started.finished.codes(), []);
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Under @");
        click(cx, started.window, PLACEMENT_ID);
        assert_eq!(label(cx, started.window, PLACEMENT_ID), "Under @", "Parallel is off");
        click(cx, started.window, SPLIT_ID);
        let written = named(&fixture, "Spell out two");
        assert_eq!(written.parents, std::slice::from_ref(&base.commit));
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.parents_of(&at), std::slice::from_ref(&written.commit.commit));
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// `base` holds `a.txt` and `c.txt`. `work` on it changes line 2 of `a.txt` and deletes
    /// lines 2 and 3 of `c.txt`: changes 1 and 2. `@` on `work` adds `top.txt`.
    fn stack() -> (Fixture, Committed, Committed) {
        let fixture = Fixture::new();
        let c_before: &[u8] = b"keep\nold 1\nold 2\nend\n";
        let base = fixture.commit_on(&[], "base", &[("a.txt", A_BEFORE), ("c.txt", c_before)]);
        let a_work: &[u8] = b"1\nTWO\n3\n4\n5\n6\n7\n";
        let work =
            fixture.commit_on(&[&base], "work", &[("a.txt", a_work), ("c.txt", b"keep\nend\n")]);
        let top = fixture.commit_on(&[&work], "top", &[("top.txt", b"t\n")]);
        fixture.edit(&top);
        fixture.check_out_to_disk();
        (fixture, base, work)
    }

    #[gpui_kit::test]
    fn a_revision_names_its_change_where_at_would_show(cx: &mut TestAppContext) {
        const SHORT: usize = vcs_jj::SHORT_ID;
        let (fixture, base, work) = stack();
        let (started, _) = start_on(cx, &fixture, Some("@-"));
        let id = &work.change_id[..SHORT];
        assert_eq!(label(cx, started.window, SUMMARY_ID), "2 hunks");
        let title = cx.read(|cx| {
            let view = started.view.read(cx);
            let diff = view.shown_diff(cx).expect("a file shows").read(cx);
            diff.heading_text(Side::Right).title.to_string()
        });
        assert_eq!(title, id);
        assert_eq!(label(cx, started.window, KEEP_ID), format!("{id} work · 2 hunks"));
        assert_eq!(label(cx, started.window, dot_id(0, 0)), format!("Change 1 stays in {id}"));
        let keep = (format!("Keep in {id}"), true);
        assert_eq!(change_choices(cx, &started), [("Send to commit 1".to_owned(), false), keep]);
        let base_id = &base.change_id[..SHORT];
        assert_eq!(
            label(cx, started.window, split_window::RESULT_ID),
            format!("{id} ← 1 ← {base_id}")
        );
        // With two commits, a change that stays takes jj's mark of a commit, not @.
        click(cx, started.window, ADD_ID);
        click(cx, started.window, file_id(1));
        assert_eq!(gap_marks(cx, &started, Side::Right), [("○".to_owned(), None)]);
    }

    #[gpui_kit::test]
    fn done_on_a_revision_writes_under_it_and_at_follows(cx: &mut TestAppContext) {
        let (fixture, base, work) = stack();
        let (started, reports) = start_on(cx, &fixture, Some("@-"));
        let at = fixture.working_copy_commit();
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SPLIT_ID);
        let first = named(&fixture, "Spell out two");
        assert_eq!(first.parents, std::slice::from_ref(&base.commit));
        let source = named(&fixture, "work");
        assert_eq!(source.commit.change_id, work.change_id);
        assert_eq!(source.parents, std::slice::from_ref(&first.commit.commit));
        let now = fixture.working_copy_commit();
        assert_eq!(now.change_id, at.change_id);
        assert_eq!(fixture.parents_of(&now), std::slice::from_ref(&source.commit.commit));
        assert_eq!(*reports.borrow(), ["Split 1 change into 1 commit"]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn save_on_a_revision_lists_what_stays_in_it_and_not_in_at(cx: &mut TestAppContext) {
        let (fixture, base, work) = stack();
        let (started, _) = start_on(cx, &fixture, Some("@-"));
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        // @ is still top, on work: the listing follows work's change, not @-.
        assert_eq!(label(cx, started.window, SUMMARY_ID), "1 hunk");
        let id = &work.change_id[..vcs_jj::SHORT_ID];
        assert_eq!(label(cx, started.window, KEEP_ID), format!("{id} work · 1 hunk"));
        // @- now names base: a refresh still lists work.
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        click(cx, started.window, REFRESH_ID);
        let note = cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        assert_eq!(note.as_deref(), Some("Split 1 change into 1 commit"), "the refresh lists");
        assert_eq!(label(cx, started.window, KEEP_ID), format!("{id} work · 1 hunk"));
        assert_eq!(started.finished.codes(), []);
    }

    /// The change ID of a divergent source names two commits: the window lists it again by
    /// the commit ID it has after each write.
    #[gpui_kit::test]
    fn save_on_a_divergent_revision_by_commit_id_lists_what_stays(cx: &mut TestAppContext) {
        let (fixture, base, work) = stack();
        fixture.divergent_copy(&work, &[&base], "work copy");
        let (started, _) = start_on(cx, &fixture, Some(&work.commit));
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        let note = cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        assert_eq!(note.as_deref(), Some("Split 1 change into 1 commit"));
        assert_eq!(label(cx, started.window, SUMMARY_ID), "1 hunk");
        click(cx, started.window, REFRESH_ID);
        let note = cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        assert_eq!(note.as_deref(), Some("Split 1 change into 1 commit"), "the refresh lists");
        assert_eq!(label(cx, started.window, SUMMARY_ID), "1 hunk");
        // Undo brings back the commit the write replaced, and the window lists it.
        click(cx, started.window, UNDO_ID);
        let note = cx.read(|cx| started.view.read(cx).note().map(str::to_owned));
        assert_eq!(note.as_deref(), Some("The split is undone"));
        assert_eq!(label(cx, started.window, SUMMARY_ID), "2 hunks");
    }

    /// Lines in the file of the reveal tests.
    const REVEAL_LINES: usize = 300;
    /// The second change of the reveal tests: six lines that `@` rewrites. The first is line 5.
    const FAR_CHANGE: std::ops::Range<usize> = 150..156;

    /// The file of the reveal tests, with `@`'s text when `at` is true.
    fn far_text(at: bool) -> Vec<u8> {
        (0..REVEAL_LINES)
            .map(|n| {
                let changed = at && (n == 5 || FAR_CHANGE.contains(&n));
                if changed { format!("R{n}\n") } else { format!("l{n}\n") }
            })
            .collect::<String>()
            .into_bytes()
    }

    /// The byte where line `line`, from 0, of `@`'s text starts.
    fn far_byte(line: usize) -> usize {
        let text = far_text(true);
        text.split_inclusive(|&b| b == b'\n').take(line).map(<[u8]>::len).sum()
    }

    /// The scroll top of each pane of the shown file, and the line height.
    fn pane_tops(
        cx: &mut TestAppContext,
        started: &Started,
    ) -> (gpui_kit::Pixels, gpui_kit::Pixels, gpui_kit::Pixels) {
        let [left, right] = [Side::Left, Side::Right].map(|side| editor(cx, started, side));
        cx.read(|cx| {
            let top = |e: &Entity<EditorState>| -e.read(cx).scroll_offset().y;
            let line = right.read(cx).line_height().expect("laid out");
            (top(&left), top(&right), line)
        })
    }

    /// Scroll the shown file's panes to `top`, through the `@` pane, as a wheel does.
    fn scroll_panes_to(cx: &mut TestAppContext, started: &Started, top: gpui_kit::Pixels) {
        let right = editor(cx, started, Side::Right);
        right.update(cx, |state, cx| {
            let offset = state.scroll_offset();
            state.set_scroll_offset(gpui_kit::point(offset.x, -top), cx);
        });
        crate::common::settle_scroll(cx, started.window);
    }

    /// The far change is current after a click at `click` in it, the panes standing at `from`
    /// before it; where the panes stand after, and the `@` pane's selection.
    fn click_in_far_change(
        cx: &mut TestAppContext,
        from: impl Fn(gpui_kit::Pixels, gpui_kit::Pixels) -> gpui_kit::Pixels,
        click: std::ops::Range<usize>,
    ) -> (
        gpui_kit::Pixels,
        gpui_kit::Pixels,
        gpui_kit::Pixels,
        gpui_kit::Pixels,
        std::ops::Range<usize>,
    ) {
        let fixture = one_file(&far_text(false), &far_text(true));
        let (started, _) = start(cx, &fixture);
        crate::common::settle_scroll(cx, started.window);
        assert_eq!(current(cx, &started.view), Some(0));
        let line = pane_tops(cx, &started).2;
        let right = editor(cx, &started, Side::Right);
        let height = cx.read(|cx| right.read(cx).input_bounds().size.height);
        let top = from(line, height);
        scroll_panes_to(cx, &started, top);
        assert_eq!(pane_tops(cx, &started), (top, top, line), "the panes stand at the start");
        right.update(cx, |state, cx| state.set_selected_range(click.clone(), cx));
        crate::common::settle_scroll(cx, started.window);
        assert_eq!(current(cx, &started.view), Some(1));
        let (left_top, right_top, _) = pane_tops(cx, &started);
        let selected = cx.read(|cx| right.read(cx).selected_range());
        (left_top, right_top, line, height, selected)
    }

    #[gpui_kit::test]
    fn a_click_in_a_change_cut_off_by_the_foot_scrolls_it_up_to_the_foot_and_keeps_the_selection(
        cx: &mut TestAppContext,
    ) {
        // The view ends two lines into the change: its lines 150 and 151 show.
        let foot = |line: gpui_kit::Pixels, height| line * 152. - height;
        let start = far_byte(FAR_CHANGE.start);
        let (left, right, line, height, selected) = click_in_far_change(cx, foot, start..start + 2);
        // The change's last line, 155, ends at the foot of the view.
        let end_at_foot = line * 156. - height;
        assert_eq!((left, right), (end_at_foot, end_at_foot));
        assert_eq!(selected, start..start + 2, "the selection stays");
    }

    #[gpui_kit::test]
    fn a_click_in_a_change_in_view_leaves_the_panes_still(cx: &mut TestAppContext) {
        let ten_above = |line: gpui_kit::Pixels, _| line * 140.;
        let start = far_byte(FAR_CHANGE.start);
        let (left, right, line, height, selected) =
            click_in_far_change(cx, ten_above, start..start);
        assert!(line * 16. <= height, "the view shows lines 140-155");
        assert_eq!((left, right), (line * 140., line * 140.));
        assert_eq!(selected, start..start);
    }

    /// The question before a close loses choices, and its detail.
    fn close_question() -> (String, String) {
        (
            "Close without writing the choices?".to_owned(),
            "Discard closes the window and writes nothing.".to_owned(),
        )
    }

    /// The question before Refresh loses choices, and its detail.
    fn refresh_question() -> (String, String) {
        (
            "List the changes again?".to_owned(),
            "Refresh drops the choices made since the last listing.".to_owned(),
        )
    }

    fn is_open(cx: &mut TestAppContext, started: &Started) -> bool {
        cx.update(|cx| cx.windows().contains(&started.window))
    }

    #[gpui_kit::test]
    fn closing_with_a_change_sent_asks_and_keep_editing_keeps_the_choices(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        assert!(is_open(cx, &started));
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
    }

    #[gpui_kit::test]
    fn cancel_with_a_change_sent_asks_and_discard_ends_the_run_with_0_and_writes_nothing(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        let commits = fixture.visible_commits().len();
        send(cx, &started, "1");
        press(cx, started.window, "secondary-w");
        assert_eq!(cx.pending_prompt(), Some(close_question()));
        assert_eq!(started.finished.codes(), [], "the question holds the run");
        cx.simulate_prompt_answer("Discard");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert!(!is_open(cx, &started));
        assert_eq!(fixture.visible_commits().len(), commits, "nothing is written");
        let at = fixture.working_copy_commit();
        assert_eq!(fixture.held_in(&at, "a.txt"), Held::File(A_AFTER.to_vec()));
    }

    #[gpui_kit::test]
    fn done_in_the_close_question_writes_the_choices_and_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, reports) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        let first = named(&fixture, "Spell out two");
        assert_eq!(
            fixture.held_in(&first.commit, "a.txt"),
            Held::File(b"1\nTWO\n3\n4\n5\n6\n7\n".to_vec())
        );
        assert_eq!(*reports.borrow(), ["Split 1 change into 1 commit"]);
    }

    #[gpui_kit::test]
    fn a_description_alone_or_an_added_commit_alone_asks_before_a_close(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        describe(cx, &started, 1, "Only words");
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
    }

    #[gpui_kit::test]
    fn a_description_of_spaces_alone_closes_without_a_question(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        describe(cx, &started, 1, "   ");
        assert!(gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(cx.pending_prompt(), None);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_change_sent_and_sent_back_closes_without_a_question(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        press(cx, started.window, "secondary-up");
        send(cx, &started, "0");
        assert_eq!(targets(cx, &started.view), [None, None, None]);
        assert!(gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(cx.pending_prompt(), None);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn closing_after_a_save_with_nothing_new_asks_nothing(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        describe(cx, &started, 1, "Spell out two");
        click(cx, started.window, SAVE_ID);
        assert!(gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        cx.run_until_parked();
        assert_eq!(cx.pending_prompt(), None);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_selected_line_sent_alone_asks_before_a_close(cx: &mut TestAppContext) {
        // One hunk: 2 becomes A, B and C. In @, A is bytes 2..4.
        let fixture = one_file(b"1\n2\n3\n", b"1\nA\nB\nC\n3\n");
        let (started, _) = start(cx, &fixture);
        press_on_selection(cx, &started, Side::Right, 2..3, "1");
        assert_eq!(targets(cx, &started.view), [None], "the hunk stays, a line goes");
        assert!(!gpui_kit::VisualTestContext::from_window(started.window, cx).simulate_close());
        assert_eq!(cx.pending_prompt(), Some(close_question()));
    }

    #[gpui_kit::test]
    fn refresh_with_choices_asks_and_keeps_or_drops_them(cx: &mut TestAppContext) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        send(cx, &started, "1");
        click(cx, started.window, REFRESH_ID);
        assert_eq!(cx.pending_prompt(), Some(refresh_question()));
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(targets(cx, &started.view), [Some(1), None, None]);
        click(cx, started.window, REFRESH_ID);
        assert_eq!(cx.pending_prompt(), Some(refresh_question()));
        cx.simulate_prompt_answer("Refresh");
        cx.run_until_parked();
        assert_eq!(targets(cx, &started.view), [None, None, None]);
        assert_eq!(started.finished.codes(), []);
        // With no choices, Refresh lists at once.
        click(cx, started.window, REFRESH_ID);
        assert_eq!(cx.pending_prompt(), None);
    }

    #[gpui_kit::test]
    fn refresh_with_new_commits_and_descriptions_alone_lists_at_once_and_keeps_them(
        cx: &mut TestAppContext,
    ) {
        let (fixture, _) = working_copy();
        let (started, _) = start(cx, &fixture);
        click(cx, started.window, ADD_ID);
        describe(cx, &started, 1, "Spell out two");
        describe(cx, &started, 2, "Shout x");
        click(cx, started.window, REFRESH_ID);
        assert_eq!(cx.pending_prompt(), None, "Refresh drops no choice");
        assert_eq!(targets(cx, &started.view), [None, None, None]);
        // Both commits and their descriptions stay: each lacks only a change.
        send(cx, &started, "1");
        send(cx, &started, "0");
        send(cx, &started, "2");
        let blocked = cx.read(|cx| started.view.read(cx).split_blocked(cx).map(|t| t.to_string()));
        assert_eq!(blocked, None);
    }
}

/// The split window in git: the changes of the files on disk against `HEAD`, which the window
/// names the working copy, as git does (spec §7.5.6).
mod git_repo {
    use crate::common::{
        click_and_wait as click, label, press_and_wait as press, shown, type_text,
    };
    use gpui_kit::TestAppContext;
    use merge_app::split_window::{
        self, ABSORB_ID, KEEP_ID, PLACEMENT_ID, SAVE_ID, SPLIT_ID, SplitStart, SplitWindow,
        UNDO_ID, description_id,
    };
    use merge_app::{ExitCode, WindowSettings};
    use merge_core::diff2::Side;
    use merge_session::jj_native::{Placement, SplitRequest};
    use vcs::Repository as _;
    use vcs_git::testing::Fixture;
    use vcs_jj::config::ConfigEnv;

    const A_BEFORE: &[u8] = b"1\n2\n3\n";
    const A_AFTER: &[u8] = b"1\nTWO\n3\n";
    const B_BEFORE: &[u8] = b"x\n";
    const B_AFTER: &[u8] = b"X\n";

    type Started = crate::common::Started<SplitWindow>;

    /// `HEAD` holds `a.txt` and `b.txt`, and the files on disk change each: changes 1 and 2.
    /// The commit's ID in hex.
    fn changed() -> (Fixture, String) {
        let fixture = Fixture::new();
        fixture.append_config("[user]\n\tname = triad\n\temail = triad@example.com\n");
        let files: &[(&str, &[u8])] = &[("a.txt", A_BEFORE), ("b.txt", B_BEFORE)];
        let base = fixture.commit("base", files);
        fixture.stage(files);
        fixture.write("a.txt", A_AFTER);
        fixture.write("b.txt", B_AFTER);
        (fixture, base.to_string())
    }

    /// The window on a listing made before it opens, as the command line makes it.
    fn start(cx: &mut TestAppContext, fixture: &Fixture) -> Started {
        let root = fixture.root().as_std_path();
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        let request = SplitRequest {
            rev: None,
            paths: &[],
            commits: &[],
            to: &[],
            lines: &[],
            placement: Placement::default(),
            apply: false,
            listed_at: None,
        };
        let listed = merge_session::jj_native::split(root, &[], &request, &discovery)
            .expect("the changes list");
        let start = SplitStart {
            cwd: root.to_owned(),
            rev: None,
            paths: Vec::new(),
            listed: Some(listed),
            proposal: None,
            json: false,
            settings: WindowSettings::default(),
            discovery,
        };
        crate::common::start_tool(cx, start, |start, exit, cx| {
            split_window::start(start, |_| {}, exit, cx)
        })
    }

    fn send(cx: &mut TestAppContext, started: &Started, key: &str) {
        let focus = cx.read(|cx| started.view.read(cx).changes_focus_handle());
        crate::common::act(cx, started.window, |window, cx| window.focus(&focus, cx));
        press(cx, started.window, key);
    }

    #[gpui_kit::test]
    fn the_window_names_the_working_copy_and_head_by_its_commit(cx: &mut TestAppContext) {
        // git shows a commit ID by its first 7 characters.
        const SHORT: usize = 7;
        let (fixture, base) = changed();
        let started = start(cx, &fixture);
        let mut visual = gpui_kit::VisualTestContext::from_window(started.window, cx);
        assert_eq!(visual.window_title().as_deref(), Some("Split into commits"));
        assert_eq!(label(cx, started.window, KEEP_ID), "working copy · 2 hunks");
        let choices = cx.read(|cx| started.view.read(cx).change_choices(cx));
        let choices: Vec<String> = choices.into_iter().map(|c| c.label.to_string()).collect();
        assert_eq!(choices, ["Send to commit 1", "Keep in working copy"]);
        let title = |cx: &mut TestAppContext, side| {
            cx.read(|cx| {
                let view = started.view.read(cx);
                let diff = view.shown_diff(cx).expect("a file shows").read(cx);
                diff.heading_text(side).title.to_string()
            })
        };
        assert_eq!(title(cx, Side::Left), base[..SHORT]);
        assert_eq!(title(cx, Side::Right), "working copy");
        // git cannot put the new commits beside one another on HEAD's parents.
        let placement = crate::common::act(cx, started.window, |window, _| {
            gpui_kit::test::TestWindowExt::try_find(window, PLACEMENT_ID)
        });
        assert!(placement.is_none(), "no Parallel button");
    }

    #[gpui_kit::test]
    fn done_writes_a_commit_on_head_and_keeps_the_files(cx: &mut TestAppContext) {
        let (fixture, base) = changed();
        let started = start(cx, &fixture);
        send(cx, &started, "1");
        click(cx, started.window, description_id(1));
        type_text(cx, started.window, "Spell out two");
        cx.run_until_parked();
        click(cx, started.window, SPLIT_ID);
        let repo = fixture.open();
        let head = repo.commits("HEAD").expect("HEAD names a commit").remove(0);
        let described = repo.describe(&head).expect("HEAD is described");
        assert_eq!(described.change.summary.as_deref(), Some("Spell out two"));
        let parents = repo.parents(&head).expect("the parents");
        assert_eq!(parents, [vcs::CommitId::new(base)]);
        let on_disk = |path| std::fs::read(fixture.root().join(path)).expect("the file");
        assert_eq!((on_disk("a.txt"), on_disk("b.txt")), (A_AFTER.to_vec(), B_AFTER.to_vec()));
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn save_in_git_offers_no_undo(cx: &mut TestAppContext) {
        // git keeps no operation log to restore from (spec §1.2).
        let (fixture, _) = changed();
        let started = start(cx, &fixture);
        send(cx, &started, "1");
        click(cx, started.window, description_id(1));
        type_text(cx, started.window, "Spell out two");
        cx.run_until_parked();
        click(cx, started.window, SAVE_ID);
        assert_eq!(label(cx, started.window, split_window::SUMMARY_ID), "1 hunk");
        assert!(!shown(cx, started.window, UNDO_ID));
    }

    #[gpui_kit::test]
    fn the_window_in_git_has_no_absorb(cx: &mut TestAppContext) {
        // git rewrites no earlier commit: absorb is for jj (spec §1.2).
        let (fixture, _) = changed();
        let started = start(cx, &fixture);
        assert!(shown(cx, started.window, SPLIT_ID));
        assert!(!shown(cx, started.window, ABSORB_ID));
    }
}
