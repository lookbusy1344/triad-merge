//! Headless tests of the converge window (spec §7.5.7): the divergent changes with their
//! copies, the values the user chooses, the files of the solution, the write and the exit
//! code.

pub(crate) mod jj_repo {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AnyWindowHandle, ElementId, Entity, Pixels, Role, TestAppContext, px};
    use merge_app::ExitCode;
    use merge_app::MergeWindow;
    use merge_app::converge_window::{
        self, ConvergeStart, ConvergeWindow, EMPTY_ID, FIELD_ID, FILES_SUMMARY_ID, FOOTER_ID,
        LIST_ID, NOTE_ID, REFRESH_ID, SUMMARY_ID, WRITE_ID, change_id, copy_id, file_id,
        outside_id, reason_id, take_id, value_id,
    };
    use merge_app::diff_window::DiffWindow;
    use merge_app::notice::FAILURE_ID;
    use merge_app::stack_window::StackWindow;
    use merge_app::window::{cell_id, collapse_id, copy_chip_ids, title_box_id};
    use merge_core::diff::DiffOptions;
    use merge_core::diff2::Side;
    use merge_core::document::MergeOptions;
    use merge_core::index::RegionIx;
    use merge_core::inherited::Inherited;
    use merge_core::merge3::Source;
    use merge_session::invocation::{ConvergeChoices, ConvergeReview};
    use merge_session::jj_native::ConvergeValue;
    use merge_session::jj_native::ConvergeValue::{Author, Description, Parents};
    use merge_session::jj_native::{ConvergeMode, ConvergeRequest, DescriptionChoice, converge};
    use merge_view::marks::{self, InputLook, Mark, Tone};
    use merge_view::rows::RowIx;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Copied, Fixture};

    use crate::common::tool_window::{
        Kind, LIST_INSET, ROW_HEIGHT, SIDE, TEXT_LINE_HEIGHT, assert_frame, assert_refresh,
    };
    use crate::common::{
        act, bounds, click_and_wait as click, click_bar_foot, is_enabled, is_selected, is_toggled,
        label, only_window, press_and_wait as press, right_click, shown, type_key, type_text,
        viewport_width, windows,
    };

    const SHORT: usize = 8;
    /// The day of each commit of a fixture, which is too long ago for an age.
    const DATE: &str = "2001-02-03";
    /// STYLE.md § Controls: the height of a segmented control.
    const SEGMENT: Pixels = gpui_kit::px(22.);
    /// STYLE.md § Controls: the height of an input.
    const INPUT: Pixels = gpui_kit::px(24.);
    /// STYLE.md § Tool windows: the column of the names of the values.
    const VALUE_COLUMN: Pixels = gpui_kit::px(80.);
    /// More copies than the space over the files shows.
    const MANY: usize = 20;
    const G: &[u8] = b"a\nb\nc\nd\ne\n";
    const G_FIRST: &[u8] = b"A\nb\nc\nd\ne\n";
    const G_LAST: &[u8] = b"a\nb\nc\nd\nE\n";

    /// ⌘ on macOS, Ctrl elsewhere.
    const SECONDARY: &str = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };

    fn short(commit: &Committed) -> &str {
        &commit.commit[..SHORT]
    }

    /// A change on `base` with two copies, in the order that the window lists them.
    struct Copies {
        fixture: Fixture,
        base: Committed,
        one: Committed,
        top: Committed,
        low: Committed,
    }

    /// The copies hold these descriptions and these versions of `g`.
    fn copies([top, low]: [(&str, &[u8]); 2]) -> Copies {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G)]);
        let (top, low) = add_copies(&fixture, &base, &one, [top, low]);
        Copies { fixture, base, one, top, low }
    }

    fn add_copies(
        fixture: &Fixture,
        base: &Committed,
        one: &Committed,
        [top, low]: [(&str, &[u8]); 2],
    ) -> (Committed, Committed) {
        let copies = [(&[base][..], low.0, &[("g", low.1)][..]), (&[base], top.0, &[("g", top.1)])];
        let mut made = fixture.diverge(one, &copies);
        let top = made.remove(1);
        (top, made.remove(0))
    }

    /// jj finds each value, and the files merge.
    fn solvable() -> Copies {
        copies([("one\n", G_FIRST), ("one\n", G_LAST)])
    }

    /// The description needs a choice.
    fn undescribed() -> Copies {
        copies([("top\n\nmore\n", G_FIRST), ("low\n", G_LAST)])
    }

    /// The files conflict in `g`.
    fn conflicting() -> Copies {
        copies([("one\n", b"x\nb\nc\nd\ne\n"), ("one\n", b"y\nb\nc\nd\ne\n")])
    }

    /// The parents need a choice: the change moved onto `left` and onto `right`.
    fn moved() -> (Copies, Committed, Committed) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let left = fixture.commit_on(&[&base], "left\n", &[("g", G)]);
        let right = fixture.commit_on(&[&base], "right\n", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G)]);
        let copies: [Copied<'_>; 2] =
            [(&[&right], "one\n", &[("g", G_LAST)]), (&[&left], "one\n", &[("g", G_FIRST)])];
        let mut made = fixture.diverge(&one, &copies);
        let top = made.remove(1);
        let low = made.remove(0);
        (Copies { fixture, base, one, top, low }, left, right)
    }

    pub(crate) struct Started {
        pub(crate) window: AnyWindowHandle,
        view: Entity<ConvergeWindow>,
        finished: crate::common::Finished,
        reports: Rc<RefCell<Vec<String>>>,
        /// Keeps the user's jj config on disk, because each command of the window reads it.
        _config: Option<tempfile::TempDir>,
    }

    impl Started {
        fn reports(&self) -> Vec<String> {
            self.reports.borrow().clone()
        }
    }

    pub(crate) fn start(cx: &mut TestAppContext, fixture: &Fixture) -> Started {
        start_on(cx, fixture, &[])
    }

    fn start_on(cx: &mut TestAppContext, fixture: &Fixture, revsets: &[&str]) -> Started {
        start_and(cx, fixture, revsets, || ())
    }

    /// Start with `revset` as the user's `revsets.converge`, and no revset as an argument.
    fn start_with_setting(cx: &mut TestAppContext, fixture: &Fixture, revset: &str) -> Started {
        let config = tempfile::tempdir().expect("a temporary directory");
        let path = config.path().join("config.toml");
        std::fs::write(&path, format!("revsets.converge = \"{revset}\"\n")).expect("written");
        let path = path.to_str().expect("UTF-8").to_owned();
        let environment = std::collections::HashMap::from([("JJ_CONFIG".to_owned(), path)]);
        let env = ConfigEnv { environment, ..ConfigEnv::default() };
        let started = start_in(cx, fixture, &[], env, || ());
        Started { _config: Some(config), ..started }
    }

    /// `written` runs after each write, before the window lists again.
    fn start_and(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        revsets: &[&str],
        written: impl Fn() + 'static,
    ) -> Started {
        start_in(cx, fixture, revsets, ConfigEnv::default(), written)
    }

    fn start_in(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        revsets: &[&str],
        env: ConfigEnv,
        written: impl Fn() + 'static,
    ) -> Started {
        start_with(cx, conditions(fixture, revsets, env), written)
    }

    /// Start with the proposal of `--review`.
    fn start_review(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        choices: ConvergeChoices,
        notes: &[(ConvergeValue, &str)],
        json: bool,
    ) -> Started {
        let start = conditions(fixture, &[], ConfigEnv::default());
        let listed = merge_session::jj_native::divergences(&start.cwd, &[], &start.discovery)
            .expect("the changes list");
        let notes = notes.iter().map(|&(value, text)| (value, text.to_owned())).collect();
        let listed_at = listed.changes[0].listing.clone();
        let review = ConvergeReview { choices, listed_at, notes, json };
        let start = ConvergeStart { listed: Some(listed), review: Some(review), ..start };
        start_with(cx, start, || ())
    }

    fn conditions(fixture: &Fixture, revsets: &[&str], env: ConfigEnv) -> ConvergeStart {
        ConvergeStart {
            cwd: fixture.root().as_std_path().to_owned(),
            revsets: revsets.iter().map(|&revset| revset.to_owned()).collect(),
            options: MergeOptions::default(),
            listed: None,
            diff: DiffOptions::default(),
            settings: crate::common::settings(),
            discovery: merge_session::repository::Discovery::new(env),
            watch: false,
            review: None,
        }
    }

    fn start_with(
        cx: &mut TestAppContext,
        start: ConvergeStart,
        written: impl Fn() + 'static,
    ) -> Started {
        let reports = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&reports);
        let print = move |report: &str| {
            record.borrow_mut().push(report.to_owned());
            written();
        };
        let started = crate::common::start_tool(cx, start, |start, exit, cx| {
            converge_window::start(start, print, exit, cx)
        });
        let crate::common::Started { window, view, finished } = started;
        Started { window, view, finished, reports, _config: None }
    }

    /// The visible commits of `commit`'s change.
    fn visible(fixture: &Fixture, commit: &Committed) -> Vec<Committed> {
        let all = fixture.visible_commits().into_iter().map(|one| one.commit);
        all.filter(|one| one.change_id == commit.change_id).collect()
    }

    /// The one visible commit of `commit`'s change, with its description.
    fn solution(fixture: &Fixture, commit: &Committed) -> (Committed, String) {
        let mut found = visible(fixture, commit);
        assert_eq!(found.len(), 1, "the commits of the change: {found:?}");
        let found = found.remove(0);
        let description = fixture.description(&found);
        (found, description)
    }

    fn dots(cx: &mut TestAppContext, started: &Started, value: ConvergeValue) -> [bool; 2] {
        [0, 1].map(|copy| is_toggled(cx, started.window, take_id(copy, value)))
    }

    #[gpui_kit::test]
    fn the_window_lists_a_change_with_its_solution_and_its_copies(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        fixture.set_bookmark("topic", &low);
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(label(cx, window, SUMMARY_ID), "1 divergent change");
        let change = &top.change_id[..SHORT];
        assert_eq!(label(cx, window, change_id(0)), format!("{change} one 2 copies"));
        assert_eq!(label(cx, window, value_id(Description)), "Description: same in both copies");
        // Parents and an author that the copies share give nothing to decide.
        assert!(!shown(cx, window, value_id(Parents)));
        assert!(!shown(cx, window, value_id(Author)));
        assert_eq!(label(cx, window, copy_id(0)), format!("/0 {} one {DATE}", short(&top)));
        assert_eq!(label(cx, window, copy_id(1)), format!("/1 {} topic one {DATE}", short(&low)));
        assert!(is_selected(cx, window, copy_id(0)));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "one");
        assert_eq!(label(cx, window, FILES_SUMMARY_ID), "Merged commit: 1 file changed");
        assert_eq!(label(cx, window, file_id(0)), "g modified");
        assert_eq!(label(cx, window, FOOTER_ID), "Preview: No conflicts, no descendants to rebase");
        assert!(is_enabled(cx, window, WRITE_ID));
    }

    #[gpui_kit::test]
    fn converge_writes_the_solution_and_ends_the_run(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = solvable();
        let started = start(cx, &fixture);
        click(cx, started.window, WRITE_ID);
        let (commit, description) = solution(&fixture, &top);
        assert_eq!(description, "one\n");
        assert_eq!(fixture.tree_text(&commit)["g"], "A\nb\nc\nd\nE\n");
        assert_eq!(
            started.reports(),
            [format!("converged 2 copies of {} into {}", &top.change_id[..SHORT], short(&commit))]
        );
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn the_newest_copy_gives_a_description_that_jj_does_not_find(cx: &mut TestAppContext) {
        let Copies { fixture, low, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(dots(cx, &started, Description), [true, false]);
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "top\n\nmore");
        assert!(!shown(cx, window, NOTE_ID));
        assert!(is_enabled(cx, window, WRITE_ID));
        click(cx, window, take_id(1, Description));
        assert_eq!(dots(cx, &started, Description), [false, true]);
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "low");
        click(cx, window, take_id(0, Description));
        // A button takes a value and leaves the selection.
        assert!(is_selected(cx, window, copy_id(0)));
        press(cx, window, "enter");
        assert_eq!(solution(&fixture, &low).1, "top\n\nmore\n");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// The first copy that jj lists is not always the newest.
    #[gpui_kit::test]
    fn the_newest_copy_is_the_one_with_the_latest_time(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = undescribed();
        // jj lists the commit that it wrote last first.
        let _ = fixture.committed_earlier(&low, 60);
        let started = start(cx, &fixture);
        assert!(label(cx, started.window, copy_id(1)).contains(short(&top)));
        assert_eq!(dots(cx, &started, Description), [false, true]);
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "top\n\nmore");
    }

    #[gpui_kit::test]
    fn an_empty_field_keeps_converge_off_and_a_banner_says_why(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-a"));
        press(cx, window, "backspace");
        assert_eq!(label(cx, window, NOTE_ID), "Choose the description");
        assert_eq!(crate::common::role(cx, window, NOTE_ID), Some(Role::Alert));
        assert!(!is_enabled(cx, window, WRITE_ID));
        click(cx, window, WRITE_ID);
        assert_eq!(visible(&fixture, &top).len(), 2);
    }

    #[gpui_kit::test]
    fn the_description_takes_a_typed_text(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-a"));
        // P, D and A are text in the field.
        type_text(cx, window, "pda typed");
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "pda typed");
        assert_eq!(dots(cx, &started, Description), [false, false]);
        assert!(is_enabled(cx, window, WRITE_ID));
        // An empty field is no choice again.
        press(cx, window, &format!("{SECONDARY}-a"));
        press(cx, window, "backspace");
        assert!(!is_enabled(cx, window, WRITE_ID));
        type_text(cx, window, "typed again");
        cx.run_until_parked();
        click(cx, window, WRITE_ID);
        assert_eq!(solution(&fixture, &top).1, "typed again\n");
    }

    #[gpui_kit::test]
    fn an_empty_description_of_a_copy_is_a_choice(cx: &mut TestAppContext) {
        let Copies { fixture, low, .. } = copies([("top", b"1\n"), ("", b"1\n")]);
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(dots(cx, &started, Description), [true, false]);
        click(cx, window, take_id(1, Description));
        assert_eq!(dots(cx, &started, Description), [false, true]);
        click(cx, window, WRITE_ID);
        assert_eq!(solution(&fixture, &low).1, "");
    }

    #[gpui_kit::test]
    fn an_undo_in_the_field_takes_back_the_description_of_a_copy(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-a"));
        type_text(cx, window, "typed");
        cx.run_until_parked();
        click(cx, window, take_id(0, Description));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "top\n\nmore");
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-z"));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "typed");
        assert_eq!(dots(cx, &started, Description), [false, false]);
    }

    #[gpui_kit::test]
    fn the_newest_copy_gives_the_parents_until_the_user_takes_others(cx: &mut TestAppContext) {
        let (Copies { fixture, top, .. }, left, right) = moved();
        let started = start(cx, &fixture);
        let window = started.window;
        let label_of = |cx: &mut TestAppContext| label(cx, window, value_id(Parents));
        assert!(!shown(cx, window, NOTE_ID));
        assert_eq!(label_of(cx), format!("Parents: {}", short(&left)));
        assert_eq!(dots(cx, &started, Parents), [true, false]);
        press(cx, window, "down");
        press(cx, window, "p");
        assert_eq!(label_of(cx), format!("Parents: {}", short(&right)));
        assert_eq!(dots(cx, &started, Parents), [false, true]);
        assert_eq!(label(cx, window, file_id(0)), "g modified");
        click(cx, window, take_id(0, Parents));
        assert_eq!(label_of(cx), format!("Parents: {}", short(&left)));
        click(cx, window, WRITE_ID);
        let (commit, _) = solution(&fixture, &top);
        assert_eq!(fixture.parents_of(&commit), [left.commit]);
        assert_eq!(fixture.tree_text(&commit)["g"], "A\nb\nc\nd\nE\n");
    }

    #[gpui_kit::test]
    fn a_copy_that_descends_from_another_cannot_give_the_parents(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G_FIRST)]);
        let _child = fixture.divergent_copy(&one, &[&one], "one\n");
        let started = start(cx, &fixture);
        let window = started.window;
        assert!(!is_enabled(cx, window, take_id(0, Parents)));
        assert!(is_enabled(cx, window, take_id(1, Parents)));
        press(cx, window, "p");
        assert!(!is_toggled(cx, window, take_id(0, Parents)));
    }

    #[gpui_kit::test]
    fn the_author_of_a_copy_goes_into_the_solution(cx: &mut TestAppContext) {
        let Copies { fixture, low, .. } = solvable();
        let renamed = fixture.reauthor(&low, "Other", "other@example.com");
        let started = start(cx, &fixture);
        let window = started.window;
        // jj finds the author: one copy alone changed it.
        assert!(label(cx, window, value_id(Author)).ends_with("Author: Other"));
        let other = usize::from(!is_toggled(cx, window, take_id(0, Author)));
        assert!(is_toggled(cx, window, take_id(other, Author)));
        press(cx, window, if other == 0 { "down" } else { "up" });
        press(cx, window, "a");
        assert!(!label(cx, window, value_id(Author)).ends_with("Author: Other"));
        assert!(is_enabled(cx, window, WRITE_ID));
        click(cx, window, WRITE_ID);
        assert_eq!(visible(&fixture, &renamed).len(), 1);
    }

    /// Open the first file, which merged.
    fn open_merged(cx: &mut TestAppContext, started: &Started) -> AnyWindowHandle {
        click(cx, started.window, file_id(0));
        only_window::<DiffWindow>(cx).0
    }

    #[gpui_kit::test]
    fn a_merged_file_opens_beside_its_parent(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = solvable();
        let started = start(cx, &fixture);
        click(cx, started.window, file_id(0));
        let (_, diff) = only_window::<DiffWindow>(cx);
        let texts = [Side::Left, Side::Right]
            .map(|side| cx.read(|cx| diff.read(cx).document().text(side).to_string()));
        assert_eq!(texts, ["a\nb\nc\nd\ne\n", "A\nb\nc\nd\nE\n"]);
        // Close brings the open window forward and stays.
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn an_edit_of_a_merged_file_goes_into_the_commit(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = solvable();
        let started = start(cx, &fixture);
        let operations = fixture.operation_count();
        let window = open_merged(cx, &started);
        let (_, diff) = only_window::<DiffWindow>(cx);
        click(cx, window, merge_app::diff_window::pane_id(Side::Right));
        diff.update(cx, |view, cx| {
            view.editor(Side::Right).update(cx, |state, cx| state.set_selected_range(0..0, cx));
        });
        type_text(cx, window, "new ");
        cx.run_until_parked();
        // Done brings the file with the edit that is not saved forward.
        click(cx, started.window, WRITE_ID);
        assert_eq!(fixture.operation_count(), operations);
        press(cx, window, &format!("{SECONDARY}-s"));
        // The window has the saved text only after its close.
        click(cx, started.window, WRITE_ID);
        assert_eq!(fixture.operation_count(), operations);
        press(cx, window, &format!("{SECONDARY}-w"));
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
        click(cx, started.window, WRITE_ID);
        let (commit, _) = solution(&fixture, &top);
        assert_eq!(fixture.tree_text(&commit)["g"], "new A\nb\nc\nd\nE\n");
    }

    /// An open file without an edit has nothing to lose.
    #[gpui_kit::test]
    fn a_merged_file_that_is_only_open_does_not_stop_the_converge(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = solvable();
        let started = start(cx, &fixture);
        let _ = open_merged(cx, &started);
        click(cx, started.window, WRITE_ID);
        assert_eq!(visible(&fixture, &top).len(), 1);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_resolved_conflict_moves_to_the_merged_files(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = conflicting();
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(label(cx, window, "files-conflicted"), "Conflicted");
        assert!(!shown(cx, window, "files-merged"));
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        assert!(!shown(cx, window, "files-conflicted"));
        assert_eq!(label(cx, window, "files-merged"), "Merged");
        // It opens again to adjust.
        let _ = open_merged(cx, &started);
    }

    #[gpui_kit::test]
    fn a_conflicted_file_comes_first_and_opens_in_the_merge_window(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("a", b"1\n"), ("g", b"1\n")]);
        let one = fixture.commit_on(&[&base], "one\n", &[("a", b"1\n"), ("g", b"1\n")]);
        let copies: [Copied<'_>; 2] = [
            (&[&base], "one\n", &[("a", b"2\n"), ("g", b"x\n")]),
            (&[&base], "one\n", &[("a", b"1\n"), ("g", b"y\n")]),
        ];
        let _ = fixture.diverge(&one, &copies);
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(label(cx, window, file_id(0)), "g modified, Conflicted");
        assert_eq!(label(cx, window, file_id(1)), "a modified");
        let tops = ["files-conflicted", "files-merged"].map(|id| bounds(cx, window, id).top());
        let files = [0, 1].map(|file| bounds(cx, window, file_id(file)).top());
        assert!(tops[0] < files[0] && files[0] < tops[1] && tops[1] < files[1]);
        assert_eq!(label(cx, window, FOOTER_ID), "Preview: 1 conflict");
        click(cx, window, file_id(0));
        assert_eq!(windows::<MergeWindow>(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn the_tooltip_of_done_tells_how_many_changes_it_converges(cx: &mut TestAppContext) {
        let (fixture, _) = both();
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, WRITE_ID), "Done");
        assert_eq!(tip(cx, &started), "Converges 2 changes in one operation");
        let Copies { fixture, .. } = conflicting();
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, WRITE_ID), "Done");
        assert_eq!(tip(cx, &started), "Fix the conflict: click the red file");
        let (window, _) = open_conflict(cx, &started);
        resolve_left(cx, window);
        assert_eq!(tip(cx, &started), "Converges 1 change in one operation");
    }

    /// A conflict in a change that is not selected counts too.
    #[gpui_kit::test]
    fn the_conflicts_of_each_change_count(cx: &mut TestAppContext) {
        let Copies { fixture, base, .. } = conflicting();
        let next = fixture.commit_on(&[&base], "next\n", &[("g", G)]);
        add_copies(&fixture, &base, &next, [("next\n", G_FIRST), ("next\n", G_LAST)]);
        let started = start(cx, &fixture);
        click(cx, started.window, change_id(0));
        assert_eq!(label(cx, started.window, file_id(0)), "g modified");
        // The row of the other change tells where the conflict is.
        let row = label(cx, started.window, change_id(1));
        assert!(row.ends_with(" 1 conflict · 2 copies"), "{row}");
        assert_eq!(label(cx, started.window, FOOTER_ID), "Preview: 1 conflict");
        assert_conflict_icon_in(cx, started.window, change_id(1));
        // The change keeps the count and the icon while it is open.
        click(cx, started.window, change_id(1));
        let heading = label(cx, started.window, change_id(1));
        assert!(heading.ends_with(" 1 conflict · 2 copies"), "{heading}");
        assert_conflict_icon_in(cx, started.window, change_id(1));
        let (window, _) = open_conflict(cx, &started);
        resolve_left(cx, window);
        let heading = label(cx, started.window, change_id(1));
        assert!(heading.ends_with(" 2 copies") && !heading.contains("conflict"), "{heading}");
        assert!(!shown(cx, started.window, CONFLICT_ICON));
    }

    /// The icon before the count of conflicts of a change.
    const CONFLICT_ICON: &str = "row-trail-status";

    /// Check that the conflict icon, the only one in the window, is in the row `id`, in the
    /// half where the counts are.
    fn assert_conflict_icon_in(cx: &mut TestAppContext, window: AnyWindowHandle, id: ElementId) {
        let row = bounds(cx, window, id);
        let icon = bounds(cx, window, CONFLICT_ICON);
        assert!(row.contains(&icon.center()) && icon.left() > row.center().x, "{icon:?} {row:?}");
    }

    #[gpui_kit::test]
    fn converge_all_writes_each_change_in_one_operation_and_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, [next, first]) = both();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(1));
        click(cx, window, take_id(1, Description));
        let operations = fixture.operation_count();
        click(cx, window, WRITE_ID);
        assert_eq!(fixture.operation_count(), operations + 1);
        let (one, text) = solution(&fixture, &next);
        assert_eq!(
            (text.as_str(), fixture.tree_text(&one)["g"].as_str()),
            ("next\n", "A\nb\nc\nd\nE\n")
        );
        let (other, text) = solution(&fixture, &first);
        assert_eq!(text, "low\n");
        let line = |change: &Committed, commit: &Committed| {
            format!("converged 2 copies of {} into {}", &change.change_id[..SHORT], short(commit))
        };
        assert_eq!(started.reports(), [[line(&next, &one), line(&first, &other)].join("\n")]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// A change over another one, both copied. Each has a conflict: `g` below, `h` above.
    fn stack() -> (Fixture, [Committed; 2]) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", b"1\n"), ("h", b"1\n")]);
        let below = fixture.commit_on(&[&base], "below\n", &[("g", b"1\n"), ("h", b"1\n")]);
        let above = fixture.commit_on(&[&base], "above\n", &[("g", b"1\n"), ("h", b"1\n")]);
        let copies: [Copied<'_>; 2] = [
            (&[&base], "below\n", &[("g", b"x\n"), ("h", b"1\n")]),
            (&[&base], "below\n", &[("g", b"y\n"), ("h", b"1\n")]),
        ];
        let low = fixture.diverge(&below, &copies);
        let copies: [Copied<'_>; 2] = [
            (&[&low[0]], "above\n", &[("g", b"x\n"), ("h", b"x\n")]),
            (&[&low[1]], "above\n", &[("g", b"y\n"), ("h", b"y\n")]),
        ];
        let _ = fixture.diverge(&above, &copies);
        (fixture, [below, above])
    }

    #[gpui_kit::test]
    fn a_stack_rewritten_in_two_places_converges_with_the_fixes_of_each_change(
        cx: &mut TestAppContext,
    ) {
        let (fixture, [below, above]) = stack();
        let started = start(cx, &fixture);
        let window = started.window;
        // The change above is first in the list. Select the one below.
        assert!(label(cx, window, change_id(0)).starts_with(&above.change_id[..SHORT]));
        click(cx, window, change_id(1));
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        click(cx, window, change_id(0));
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        assert!(is_enabled(cx, window, WRITE_ID));
        click(cx, window, WRITE_ID);
        let (low, _) = solution(&fixture, &below);
        let (high, _) = solution(&fixture, &above);
        assert_eq!(fixture.parents_of(&high), [low.commit.as_str()]);
        let (low, high) = (fixture.tree_text(&low), fixture.tree_text(&high));
        assert!(["x\n", "y\n"].contains(&low["g"].as_str()), "{low:?}");
        assert_eq!(high["g"], low["g"]);
        assert!(["x\n", "y\n"].contains(&high["h"].as_str()), "{high:?}");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// Three changes, each over the one before, all rewritten in two places. The lowest has a
    /// conflict in `g`, the middle one in `h`, and the top one has none of its own.
    fn three() -> (Fixture, [Committed; 3]) {
        const OLD: &[u8] = b"1\n";
        const NEW: &[u8] = b"2\n";
        let fixture = Fixture::new();
        let old = [("g", OLD), ("h", OLD), ("i", OLD)];
        let base = fixture.commit_on(&[], "base\n", &old);
        let [low, middle, top] =
            ["low\n", "middle\n", "top\n"].map(|text| fixture.commit_on(&[&base], text, &old));
        let sides: [&[u8]; 2] = [b"x\n", b"y\n"];
        let [x, y] = sides.map(|side| [("g", side), ("h", OLD), ("i", OLD)]);
        let lows = fixture.diverge(&low, &[(&[&base], "low\n", &x), (&[&base], "low\n", &y)]);
        let [x, y] = sides.map(|side| [("g", side), ("h", side), ("i", OLD)]);
        let middles = fixture
            .diverge(&middle, &[(&[&lows[0]], "middle\n", &x), (&[&lows[1]], "middle\n", &y)]);
        let [x, y] = sides.map(|side| [("g", side), ("h", side), ("i", NEW)]);
        let _ =
            fixture.diverge(&top, &[(&[&middles[0]], "top\n", &x), (&[&middles[1]], "top\n", &y)]);
        (fixture, [low, middle, top])
    }

    /// The text of the row of each change after its ID, from the top of the list.
    fn rows(cx: &mut TestAppContext, window: AnyWindowHandle) -> [String; 3] {
        [0, 1, 2].map(|change| {
            let row = label(cx, window, change_id(change));
            row.split_once(' ').expect("an ID, then the text").1.to_owned()
        })
    }

    /// Each conflict counts in the change where the user fixes it, and nowhere else.
    #[gpui_kit::test]
    fn a_stack_of_three_converges_with_one_fix_for_each_conflict(cx: &mut TestAppContext) {
        let (fixture, [low, middle, top]) = three();
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(
            rows(cx, window),
            [
                "top 2 inherited conflicts · 2 copies",
                "middle 1 conflict · 2 copies",
                "low 1 conflict · 2 copies"
            ]
        );
        assert_eq!(label(cx, window, FOOTER_ID), "Preview: 2 conflicts");
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        assert_eq!(
            rows(cx, window),
            ["top 1 inherited conflict · 2 copies", "middle 1 conflict · 2 copies", "low 2 copies"]
        );
        assert_eq!(label(cx, window, FOOTER_ID), "Preview: 1 conflict");
        assert_conflict_icon_in(cx, window, change_id(1));
        click(cx, window, change_id(1));
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        assert_eq!(rows(cx, window), ["top 2 copies", "middle 2 copies", "low 2 copies"]);
        // The user did not open the change at the top.
        click(cx, window, WRITE_ID);
        let [low, middle, top] = [low, middle, top].map(|one| solution(&fixture, &one).0);
        assert_eq!(fixture.parents_of(&top), [middle.commit.as_str()]);
        assert_eq!(fixture.parents_of(&middle), [low.commit.as_str()]);
        let (low, top) = (fixture.tree_text(&low), fixture.tree_text(&top));
        assert!(["x\n", "y\n"].contains(&low["g"].as_str()), "{low:?}");
        assert_eq!(top["g"], low["g"]);
        assert!(["x\n", "y\n"].contains(&top["h"].as_str()), "{top:?}");
        assert_eq!(top["i"], "2\n");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// The conflict to fix comes first. The other one tells where to fix it.
    #[gpui_kit::test]
    fn an_inherited_conflict_names_the_change_that_it_comes_from(cx: &mut TestAppContext) {
        let (fixture, [low, ..]) = three();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(1));
        assert_eq!(label(cx, window, file_id(0)), "h modified, Conflicted");
        assert_eq!(label(cx, window, file_id(1)), "g modified, Conflicted (inherited)");
        click(cx, window, file_id(1));
        let (_, merging) = only_window::<MergeWindow>(cx);
        let notice = cx.read(|cx| merging.read(cx).notice().map(ToString::to_string));
        let origin = &low.change_id[..SHORT];
        let banner = format!("g inherits its conflict from {origin}: resolve it there first");
        assert_eq!(notice, Some(banner));
    }

    /// The window takes the description of the newest copy, which drops the other one.
    #[gpui_kit::test]
    fn a_row_tells_that_the_descriptions_differ_until_the_user_chooses(cx: &mut TestAppContext) {
        let (fixture, _) = both();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(0));
        let row = label(cx, window, change_id(1));
        assert!(row.ends_with(" top descriptions differ · 2 copies"), "{row}");
        // The descriptions of the other change are the same.
        click(cx, window, change_id(1));
        let row = label(cx, window, change_id(0));
        assert!(row.ends_with(" next 2 copies"), "{row}");
        // The open change shows its descriptions.
        let heading = label(cx, window, change_id(1));
        assert!(heading.ends_with(" top 2 copies"), "{heading}");
        click(cx, window, take_id(1, Description));
        click(cx, window, change_id(0));
        let row = label(cx, window, change_id(1));
        assert!(row.ends_with(" 2 copies") && !row.contains("differ"), "{row}");
    }

    /// The commit does not change `g`, whose conflict it has from its parent.
    #[gpui_kit::test]
    fn a_conflict_that_the_parent_has_too_shows_with_the_files(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", b"1\n")]);
        let left = fixture.commit_on(&[&base], "left\n", &[("g", b"x\n")]);
        let right = fixture.commit_on(&[&base], "right\n", &[("g", b"y\n")]);
        let merge = fixture.commit_merged(&[&left, &right], "merge\n", &[]);
        let one = fixture.commit_merged(&[&merge], "one\n", &[]);
        fixture.divergent_copy(&one, &[&merge], "two\n");
        let started = start(cx, &fixture);
        assert_eq!(label(cx, started.window, file_id(0)), "g modified, Conflicted");
    }

    /// The files of a change over another one follow the fixes of the one below.
    #[gpui_kit::test]
    fn a_fix_below_takes_back_the_fixes_above_and_says_so(cx: &mut TestAppContext) {
        let (fixture, _) = stack();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(0));
        let conflicts = |cx: &mut TestAppContext| label(cx, window, FOOTER_ID);
        let before = conflicts(cx);
        let above = (0..2)
            .find(|&file| label(cx, window, file_id(file)).starts_with("h "))
            .expect("h is listed");
        click(cx, window, file_id(above));
        let (merging, _) = only_window::<MergeWindow>(cx);
        resolve_left(cx, merging);
        assert_ne!(conflicts(cx), before);
        click(cx, window, change_id(1));
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        assert_eq!(label(cx, window, NOTE_ID), "The merge changed: fix the files again");
        // The conflict in `h` is back, and that in `g` is resolved in both changes.
        assert_eq!(conflicts(cx), "Preview: 1 conflict");
    }

    /// Open `h` of the change above, the first of [`stack`].
    fn fix_above(cx: &mut TestAppContext, window: AnyWindowHandle) -> AnyWindowHandle {
        click(cx, window, change_id(0));
        let above = (0..2)
            .find(|&file| label(cx, window, file_id(file)).starts_with("h "))
            .expect("h is listed");
        click(cx, window, file_id(above));
        only_window::<MergeWindow>(cx).0
    }

    /// The files above depend on the parents below, also before the preview tells the files.
    #[gpui_kit::test]
    fn other_parents_below_ask_about_a_fix_above_while_the_preview_runs(cx: &mut TestAppContext) {
        const MOST_TASKS: usize = 1000;
        let fixture = Fixture::new();
        let files: &[(&str, &[u8])] = &[("g", b"1\n"), ("h", b"1\n")];
        let base = fixture.commit_on(&[], "base\n", files);
        let left = fixture.commit_on(&[&base], "left\n", files);
        let right = fixture.commit_on(&[&base], "right\n", files);
        let below = fixture.commit_on(&[&base], "below\n", files);
        let above = fixture.commit_on(&[&base], "above\n", files);
        let low =
            fixture.diverge(&below, &[(&[&left], "below\n", files), (&[&right], "below\n", files)]);
        let copies: [Copied<'_>; 2] = [
            (&[&low[0]], "above\n", &[("g", b"1\n"), ("h", b"x\n")]),
            (&[&low[1]], "above\n", &[("g", b"1\n"), ("h", b"y\n")]),
        ];
        let _ = fixture.diverge(&above, &copies);
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(0));
        let (merging, _) = open_conflict(cx, &started);
        press(cx, merging, "secondary-alt-down");
        press(cx, merging, "secondary-1");
        crate::common::press(cx, merging, "secondary-q");
        let running = "Previewing the merge…";
        let ticks =
            (0..MOST_TASKS).take_while(|_| tip(cx, &started) != running && cx.executor().tick());
        let _ = ticks.count();
        assert_eq!(tip(cx, &started), running);
        crate::common::click_rendered(cx, window, change_id(1));
        let other = usize::from(is_toggled(cx, window, take_id(0, Parents)));
        crate::common::click_rendered(cx, window, take_id(other, Parents));
        assert_eq!(tip(cx, &started), running);
        assert!(cx.has_pending_prompt());
    }

    /// The copies above are as before, but the merge below them is another one.
    #[gpui_kit::test]
    fn a_refresh_drops_a_fix_above_when_the_change_below_has_another_copy(cx: &mut TestAppContext) {
        let (fixture, [below, _]) = stack();
        let base = fixture.commit_on(&[], "other base\n", &[("g", b"1\n"), ("h", b"1\n")]);
        let started = start(cx, &fixture);
        let window = started.window;
        let merging = fix_above(cx, window);
        resolve_left(cx, merging);
        let _ = fixture.divergent_copy(&below, &[&base], "below\n");
        click(cx, window, REFRESH_ID);
        assert_eq!(label(cx, window, NOTE_ID), "The merge changed: fix the files again");
        press(cx, window, "secondary-w");
        assert!(!cx.has_pending_prompt(), "no fix is left to lose");
    }

    /// The window of the file would show the merge of the old copies.
    #[gpui_kit::test]
    fn a_refresh_does_not_start_while_a_file_loads(cx: &mut TestAppContext) {
        let Copies { fixture, base, top, .. } = conflicting();
        let started = start(cx, &fixture);
        let _ = fixture.divergent_copy(&top, &[&base], "two\n");
        act(cx, started.window, |window, cx| {
            window.click(file_id(0), cx);
            window.click(REFRESH_ID, cx);
        });
        cx.run_until_parked();
        assert_eq!(windows::<MergeWindow>(cx).len(), 1);
        assert!(!shown(cx, started.window, copy_id(2)));
    }

    #[gpui_kit::test]
    fn a_file_does_not_open_while_the_changes_list(cx: &mut TestAppContext) {
        let Copies { fixture, base, top, .. } = conflicting();
        let started = start(cx, &fixture);
        let _ = fixture.divergent_copy(&top, &[&base], "two\n");
        act(cx, started.window, |window, cx| {
            window.click(REFRESH_ID, cx);
            window.click(file_id(0), cx);
        });
        cx.run_until_parked();
        assert_eq!(windows::<MergeWindow>(cx).len(), 0);
        assert!(shown(cx, started.window, copy_id(2)));
    }

    #[gpui_kit::test]
    fn the_parents_stay_while_a_file_loads(cx: &mut TestAppContext) {
        let (Copies { fixture, .. }, ..) = moved();
        let started = start(cx, &fixture);
        let before = dots(cx, &started, Parents);
        let other = usize::from(before[0]);
        act(cx, started.window, |window, cx| {
            window.click(file_id(0), cx);
            window.click(take_id(other, Parents), cx);
        });
        cx.run_until_parked();
        assert_eq!(windows::<DiffWindow>(cx).len(), 1);
        assert_eq!(dots(cx, &started, Parents), before);
    }

    #[gpui_kit::test]
    fn a_refresh_that_changes_nothing_keeps_a_fix_above(cx: &mut TestAppContext) {
        let (fixture, _) = stack();
        let started = start(cx, &fixture);
        let window = started.window;
        let merging = fix_above(cx, window);
        resolve_left(cx, merging);
        let before = label(cx, window, FOOTER_ID);
        click(cx, window, REFRESH_ID);
        assert_eq!(label(cx, window, FOOTER_ID), before);
        assert!(!shown(cx, window, NOTE_ID));
        press(cx, window, "secondary-w");
        assert!(cx.has_pending_prompt());
    }

    /// A save there is of the merge that the list had when the file opened.
    #[gpui_kit::test]
    fn a_refresh_waits_for_the_window_of_a_file(cx: &mut TestAppContext) {
        let Copies { fixture, base, top, .. } = conflicting();
        let started = start(cx, &fixture);
        let (merging, _) = open_conflict(cx, &started);
        let _ = fixture.divergent_copy(&top, &[&base], "two\n");
        click(cx, started.window, REFRESH_ID);
        assert!(!shown(cx, started.window, copy_id(2)));
        press(cx, merging, "secondary-w");
        click(cx, started.window, REFRESH_ID);
        assert!(shown(cx, started.window, copy_id(2)));
    }

    /// Open the conflict of the first file, and give its merge window.
    fn open_conflict(
        cx: &mut TestAppContext,
        started: &Started,
    ) -> (AnyWindowHandle, Entity<MergeWindow>) {
        click(cx, started.window, file_id(0));
        only_window::<MergeWindow>(cx)
    }

    /// A change with three copies, which conflict in `g`, in the order that the window lists
    /// them. All three change `a`. The first two change `c`, and the third keeps it.
    pub(crate) fn three_conflicting() -> (Fixture, [Committed; 3]) {
        three_conflicting_with("one\n")
    }

    /// [`three_conflicting`], each copy with the description `message`.
    fn three_conflicting_with(message: &str) -> (Fixture, [Committed; 3]) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let one = fixture.commit_on(&[&base], message, &[("g", G)]);
        let copies: [Copied<'_>; 3] = [
            (&[&base], message, &[("g", b"z\nb\nc\nd\ne\n")]),
            (&[&base], message, &[("g", b"y\nb\nY\nd\ne\n")]),
            (&[&base], message, &[("g", b"x\nb\nX\nd\ne\n")]),
        ];
        let made = fixture.diverge(&one, &copies);
        let [low, middle, top] = <[Committed; 3]>::try_from(made).expect("three copies");
        (fixture, [top, middle, low])
    }

    #[gpui_kit::test]
    fn a_conflict_of_three_copies_opens_one_pane_for_each_copy(cx: &mut TestAppContext) {
        let (fixture, copies) = three_conflicting();
        let started = start(cx, &fixture);
        let (window, view) = open_conflict(cx, &started);
        let titles: Vec<String> =
            cx.read(|cx| view.read(cx).pane_titles().map(ToString::to_string).collect());
        // The number of the copy, then jj's short ID of its commit.
        let expected: Vec<String> =
            copies.iter().enumerate().map(|(n, copy)| numbered(copy, n)).collect();
        assert_eq!(titles, expected);
        // The IDs are on chips, before the summary.
        for (pane, copy) in copies.iter().enumerate() {
            let chips = copy_chip_ids(pane).map(|id| label(cx, window, id));
            assert_eq!(chips, [format!("/{pane}"), short(copy).to_string()]);
            // One box holds them, apart from the collapse button.
            let group = bounds(cx, window, title_box_id(pane));
            let button = bounds(cx, window, collapse_id(Source::Side(pane)));
            let [number, commit] = copy_chip_ids(pane).map(|id| bounds(cx, window, id));
            assert_eq!(button.left() - group.right(), px(4.));
            assert_eq!(number.left() - group.left(), px(4.));
            assert_eq!(group.size.height, button.size.height);
            assert!(group.right() > commit.right());
            let shown = cx.read(|cx| view.read(cx).heading_text(pane)).expect("a pane");
            assert_eq!(shown.title, "\"one\"");
        }
        // `SIDE 1` beside `/0` would give one copy two numbers.
        let roles = [0, 1, 2]
            .map(|pane| cx.read(|cx| view.read(cx).heading_role(pane).map(ToString::to_string)));
        assert_eq!(roles, [None, None, None]);
    }

    #[gpui_kit::test]
    fn a_long_description_leaves_the_ids_and_the_collapse_button_in_view(cx: &mut TestAppContext) {
        let message = format!("{}\n", "a long description ".repeat(20));
        let (fixture, _) = three_conflicting_with(&message);
        let started = start(cx, &fixture);
        let (window, _) = open_conflict(cx, &started);
        for width in [1400., 700., 480.] {
            cx.simulate_window_resize(window, gpui_kit::size(px(width), px(600.)));
            for pane in 0..3 {
                let column = bounds(cx, window, cell_id(pane, RowIx::new(0)));
                let [_, commit] = copy_chip_ids(pane).map(|id| bounds(cx, window, id));
                let group = bounds(cx, window, title_box_id(pane));
                let button = bounds(cx, window, collapse_id(Source::Side(pane)));
                assert_eq!(button.size.width, px(18.), "{width}, {pane}");
                assert!(commit.right() <= group.right(), "{width}, {pane}");
                assert_eq!(button.left() - group.right(), px(4.), "{width}, {pane}");
                assert!(button.right() + px(8.) <= column.right(), "{width}, {pane}");
            }
        }
    }

    #[gpui_kit::test]
    fn the_result_marks_a_picked_copy_with_its_number(cx: &mut TestAppContext) {
        let (fixture, _) = three_conflicting();
        let started = start(cx, &fixture);
        let (window, view) = open_conflict(cx, &started);
        press(cx, window, "secondary-1");
        let label = cx.read(|cx| {
            let doc = view.read(cx).document();
            marks::mark(doc, RegionIx::new(0), &Inherited::NONE).map(|mark| mark.label)
        });
        assert_eq!(label, Some("0"));
    }

    /// The title of the pane of `copy`, which has the number `offset` and the description `one`.
    fn numbered(copy: &Committed, offset: usize) -> String {
        format!("/{offset} {} \"one\"", short(copy))
    }

    #[gpui_kit::test]
    fn a_pane_of_a_copy_with_other_parents_keeps_the_note_of_the_rebase(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let left = fixture.commit_on(&[&base], "left\n", &[("g", G), ("l", b"l\n")]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G)]);
        let copies: [Copied<'_>; 2] = [
            (&[&base], "one\n", &[("g", b"y\nb\nc\nd\ne\n")]),
            (&[&left], "one\n", &[("g", b"x\nb\nc\nd\ne\n"), ("l", b"l\n")]),
        ];
        let made = fixture.diverge(&one, &copies);
        let started = start(cx, &fixture);
        let (_, view) = open_conflict(cx, &started);
        let titles: Vec<String> =
            cx.read(|cx| view.read(cx).pane_titles().map(ToString::to_string).collect());
        // Only the first copy moved, so jj takes its parents.
        let rebased = format!("tree of {} rebased onto parents", numbered(&made[0], 1));
        assert_eq!(titles, [numbered(&made[1], 0), rebased]);
        let shown = cx.read(|cx| view.read(cx).heading_text(1)).expect("a pane");
        let before = shown.copy.map(|copy| copy.before.to_string());
        assert_eq!(before.as_deref(), Some("tree of"));
        assert_eq!(shown.title, "\"one\" rebased onto parents");
    }

    /// The ID that the origin column gives for each line of `pane`. A line that continues the
    /// run of the line over it has an empty ID, and a line without an origin has none.
    fn origins(
        cx: &TestAppContext,
        view: &Entity<MergeWindow>,
        pane: usize,
    ) -> [Option<String>; 5] {
        std::array::from_fn(|row| {
            let cell = cx.read(|cx| view.read(cx).origin_cell(pane, RowIx::new(row)))?;
            Some(cell.label.map_or_default(|label| label.to_string()))
        })
    }

    /// Spec §7.3: the ID of a line, cut to eight characters, with the number of a copy.
    fn origin_id(commit: &Committed, copy: Option<usize>) -> String {
        const WITH_NUMBER: usize = 6;
        match copy {
            Some(offset) => format!("{}/{offset}", &commit.change_id[..WITH_NUMBER]),
            None => commit.change_id[..SHORT].to_owned(),
        }
    }

    #[gpui_kit::test]
    fn a_conflict_shows_the_copy_that_wrote_each_line(cx: &mut TestAppContext) {
        let copies = conflicting();
        let started = start(cx, &copies.fixture);
        let (_, view) = open_conflict(cx, &started);
        let same = Some(String::new());
        for pane in [0, 1] {
            let copy = Some(origin_id(&copies.one, Some(pane)));
            let base = Some(origin_id(&copies.base, None));
            let expected = [copy, base, same.clone(), same.clone(), same.clone()];
            assert_eq!(origins(cx, &view, pane), expected, "pane {pane}");
        }
    }

    #[gpui_kit::test]
    fn a_line_that_the_rebase_of_a_copy_brought_has_no_origin(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let left = fixture.commit_on(&[&base], "left\n", &[("g", G_LAST)]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G)]);
        let copies: [Copied<'_>; 2] = [
            (&[&base], "one\n", &[("g", b"y\nb\nc\nd\ne\n")]),
            (&[&left], "one\n", &[("g", b"x\nb\nc\nd\nE\n")]),
        ];
        assert_eq!(fixture.diverge(&one, &copies).len(), 2);
        let started = start(cx, &fixture);
        let (_, view) = open_conflict(cx, &started);
        let same = Some(String::new());
        let (copy, from_base) = (|n| Some(origin_id(&one, Some(n))), Some(origin_id(&base, None)));
        // The copy on `left` keeps its parents. The other one goes there, and gets `E`.
        let kept =
            [copy(0), from_base.clone(), same.clone(), same.clone(), Some(origin_id(&left, None))];
        assert_eq!(origins(cx, &view, 0), kept);
        assert_eq!(origins(cx, &view, 1), [copy(1), from_base, same.clone(), same, None]);
    }

    #[gpui_kit::test]
    fn a_copy_that_keeps_the_base_has_no_mark_in_a_conflict_of_the_others(cx: &mut TestAppContext) {
        let (fixture, _) = three_conflicting();
        let started = start(cx, &fixture);
        let (_, view) = open_conflict(cx, &started);
        let looks = |row| {
            [0, 1, 2].map(|pane| cx.read(|cx| view.read(cx).input_look(pane, RowIx::new(row))))
        };
        let mark = Some(Mark { label: "!", tone: Tone::Conflict });
        let look = |tone| InputLook { tone: Some(tone), mark };
        let sides = [Tone::Left, Tone::Right, Tone::Side3].map(look);
        // Line 1 is different in each copy.
        assert_eq!(looks(0), sides.map(Some));
        // Line 3 is `c` in the base and in the third copy.
        assert_eq!(looks(2), [sides[0], sides[1], InputLook::default()].map(Some));
    }

    /// Resolve the one conflict with its left side, then save and close.
    fn resolve_left(cx: &mut TestAppContext, merging: AnyWindowHandle) {
        press(cx, merging, "secondary-alt-down");
        press(cx, merging, "secondary-1");
        press(cx, merging, "secondary-q");
        assert_eq!(windows::<MergeWindow>(cx).len(), 0);
    }

    #[gpui_kit::test]
    fn a_conflict_resolved_before_the_converge_goes_into_the_commit(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = conflicting();
        let started = start(cx, &fixture);
        let operations = fixture.operation_count();
        let (window, _) = open_conflict(cx, &started);
        resolve_left(cx, window);
        // The fix is in the window alone until Done.
        assert_eq!(fixture.operation_count(), operations);
        assert_eq!(
            label(cx, started.window, FOOTER_ID),
            "Preview: No conflicts, no descendants to rebase"
        );
        click(cx, started.window, WRITE_ID);
        let (commit, _) = solution(&fixture, &top);
        let text = &fixture.tree_text(&commit)["g"];
        assert!(["x\nb\nc\nd\ne\n", "y\nb\nc\nd\ne\n"].contains(&text.as_str()), "{text}");
        assert_eq!(windows::<StackWindow>(cx).len(), 0);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_cancelled_merge_leaves_the_conflict(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = conflicting();
        let started = start(cx, &fixture);
        let (window, _) = open_conflict(cx, &started);
        press(cx, window, "secondary-w");
        assert_eq!(windows::<MergeWindow>(cx).len(), 0);
        assert_eq!(label(cx, started.window, FOOTER_ID), "Preview: 1 conflict");
    }

    #[gpui_kit::test]
    fn converge_waits_for_the_open_merge(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = conflicting();
        let started = start(cx, &fixture);
        let _ = open_conflict(cx, &started);
        click(cx, started.window, WRITE_ID);
        assert_eq!(visible(&fixture, &top).len(), 2);
        assert_eq!(windows::<MergeWindow>(cx).len(), 1);
    }

    #[gpui_kit::test]
    fn a_close_with_a_fix_that_is_not_written_asks_first(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = conflicting();
        let started = start(cx, &fixture);
        let (window, _) = open_conflict(cx, &started);
        resolve_left(cx, window);
        press(cx, started.window, "secondary-w");
        assert!(cx.has_pending_prompt());
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn other_parents_drop_a_fix_only_after_the_user_agrees(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let left = fixture.commit_on(&[&base], "left\n", &[("g", G)]);
        let right = fixture.commit_on(&[&base], "right\n", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G)]);
        let copies: [Copied<'_>; 2] = [
            (&[&right], "one\n", &[("g", b"x\nb\nc\nd\ne\n")]),
            (&[&left], "one\n", &[("g", b"y\nb\nc\nd\ne\n")]),
        ];
        let _ = fixture.diverge(&one, &copies);
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, take_id(0, Parents));
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        let footer = |cx: &mut TestAppContext| label(cx, window, FOOTER_ID);
        assert_eq!(footer(cx), "Preview: No conflicts, no descendants to rebase");
        click(cx, window, take_id(1, Parents));
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(dots(cx, &started, Parents), [true, false]);
        assert_eq!(footer(cx), "Preview: No conflicts, no descendants to rebase");
        click(cx, window, take_id(1, Parents));
        cx.simulate_prompt_answer("Discard");
        cx.run_until_parked();
        assert_eq!(dots(cx, &started, Parents), [false, true]);
        assert_eq!(footer(cx), "Preview: 1 conflict");
    }

    #[gpui_kit::test]
    fn the_footer_counts_the_descendants_and_their_new_conflicts(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        // The solution changes the first line under the child of `low`, which changes it too.
        fixture.commit_on(&[&low], "clash\n", &[("g", b"z\nb\nc\nd\nE\n")]);
        fixture.commit_on(&[&top], "clean\n", &[("g", G_FIRST), ("h", b"h\n")]);
        let started = start(cx, &fixture);
        assert_eq!(
            label(cx, started.window, FOOTER_ID),
            "Preview: 2 descendants rebase · 1 gets a conflict"
        );
    }

    #[gpui_kit::test]
    fn a_repository_that_moved_since_the_preview_is_not_written(cx: &mut TestAppContext) {
        let Copies { fixture, base, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, take_id(0, Description));
        fixture.commit_on(&[&base], "elsewhere\n", &[("g", G)]);
        click(cx, window, WRITE_ID);
        assert_eq!(visible(&fixture, &top).len(), 2);
        assert_eq!(started.reports(), [""; 0]);
        let note = label(cx, window, FAILURE_ID);
        assert!(note.contains("nothing is written"), "{note}");
        assert!(!is_enabled(cx, window, WRITE_ID));
        // Refresh keeps the choice.
        click(cx, window, REFRESH_ID);
        assert_eq!(dots(cx, &started, Description), [true, false]);
        click(cx, window, WRITE_ID);
        assert_eq!(solution(&fixture, &top).1, "top\n\nmore\n");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn converge_stays_off_until_each_conflict_is_fixed(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = conflicting();
        let started = start(cx, &fixture);
        let window = started.window;
        // The heading of the change counts the conflict, so no banner repeats it.
        assert!(!shown(cx, window, NOTE_ID));
        assert_eq!(tip(cx, &started), "Fix the conflict: click the red file");
        assert!(!is_enabled(cx, window, WRITE_ID));
        click(cx, window, WRITE_ID);
        press(cx, window, "enter");
        assert!(!cx.has_pending_prompt());
        assert_eq!(visible(&fixture, &top).len(), 2);
        let (merging, _) = open_conflict(cx, &started);
        resolve_left(cx, merging);
        assert!(!shown(cx, window, NOTE_ID));
        assert!(is_enabled(cx, window, WRITE_ID));
        click(cx, window, WRITE_ID);
        assert!(!cx.has_pending_prompt());
        assert_eq!(visible(&fixture, &top).len(), 1);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// Whether the change at place `change` is open: its copies are under its heading, and over
    /// the next change.
    fn is_open(cx: &mut TestAppContext, window: AnyWindowHandle, change: usize) -> bool {
        let copy = bounds(cx, window, copy_id(0)).top();
        let next = change_id(change + 1);
        bounds(cx, window, change_id(change)).top() < copy
            && (!shown(cx, window, next.clone()) || copy < bounds(cx, window, next).top())
    }

    /// A fix below takes back the fixes above, so the user starts with the lowest change.
    #[gpui_kit::test]
    fn the_window_opens_on_the_lowest_change(cx: &mut TestAppContext) {
        let (fixture, [below, _]) = stack();
        let started = start(cx, &fixture);
        let window = started.window;
        assert!(label(cx, window, change_id(1)).starts_with(&below.change_id[..SHORT]));
        assert!(is_open(cx, window, 1));
        assert!(is_selected(cx, window, copy_id(0)));
    }

    #[gpui_kit::test]
    fn a_refresh_keeps_the_selected_change(cx: &mut TestAppContext) {
        let (fixture, _) = stack();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(0));
        click(cx, window, REFRESH_ID);
        assert!(is_open(cx, window, 0));
    }

    /// The lowest change is at the end of a list longer than its space.
    #[gpui_kit::test]
    fn the_window_opens_with_all_the_copies_of_the_lowest_change_in_view(cx: &mut TestAppContext) {
        let started = start(cx, &diverged(MANY));
        let window = started.window;
        assert!(is_open(cx, window, MANY - 1));
        let space = bounds(cx, window, LIST_ID);
        let heading = bounds(cx, window, change_id(MANY - 1));
        let copy = bounds(cx, window, copy_id(1));
        assert!(heading.top() >= space.top(), "{heading:?} in {space:?}");
        assert!(copy.bottom() <= space.bottom(), "{copy:?} in {space:?}");
    }

    /// The change below comes first, as a fix there takes back the fixes above.
    #[gpui_kit::test]
    fn the_tooltip_of_done_names_the_lowest_change_with_a_conflict(cx: &mut TestAppContext) {
        let (fixture, [below, _]) = stack();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(0));
        assert_eq!(
            tip(cx, &started),
            format!("{}: Fix the conflict: click the red file", &below.change_id[..SHORT])
        );
        click(cx, window, change_id(1));
        assert_eq!(tip(cx, &started), "Fix the conflict: click the red file");
        assert!(!shown(cx, window, NOTE_ID));
    }

    /// The tooltip of Done.
    fn tip(cx: &mut TestAppContext, started: &Started) -> String {
        cx.read(|cx| started.view.read(cx).write_tip()).unwrap_or_default().to_string()
    }

    /// Triad cannot open a conflict of binary files, so it must not stop the converge.
    #[gpui_kit::test]
    fn a_conflict_that_cannot_open_lets_converge_ask_and_write(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", b"\0\xff1")]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", b"\0\xff1")]);
        let copies: [Copied<'_>; 2] =
            [(&[&base], "one\n", &[("g", b"\0\xff2")]), (&[&base], "one\n", &[("g", b"\0\xff3")])];
        let _ = fixture.diverge(&one, &copies);
        let started = start(cx, &fixture);
        let window = started.window;
        assert!(!is_enabled(cx, window, WRITE_ID));
        click(cx, window, file_id(0));
        assert_eq!(windows::<MergeWindow>(cx).len(), 0);
        assert_eq!(crate::common::role(cx, window, FAILURE_ID), Some(Role::Alert));
        assert!(is_enabled(cx, window, WRITE_ID));
        click(cx, window, WRITE_ID);
        let (question, detail) = cx.pending_prompt().expect("a question");
        assert_eq!(question, "Converge with 1 conflict?");
        assert_eq!(
            detail,
            "The merged commits keep the conflicts. Resolve them later with triad-merge stack."
        );
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(visible(&fixture, &one).len(), 2);
        click(cx, window, WRITE_ID);
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        assert_eq!(visible(&fixture, &one).len(), 1);
        assert!(started.reports()[0].ends_with("\n  conflict in g"), "{:?}", started.reports());
        assert_eq!(started.finished.codes(), [ExitCode::Conflicts]);
    }

    /// The path is that of the binary conflict, but triad can open the new one.
    #[gpui_kit::test]
    fn a_conflict_that_replaces_one_that_cannot_open_keeps_done_off(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", b"1\n")]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", b"1\n")]);
        let copies: [Copied<'_>; 2] =
            [(&[&base], "one\n", &[("g", b"\0\xff2")]), (&[&base], "one\n", &[("g", b"\0\xff3")])];
        let made = fixture.diverge(&one, &copies);
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, file_id(0));
        assert!(is_enabled(cx, window, WRITE_ID));
        let _ = fixture.amend(&made[0], &[("g", b"x\n")]);
        let _ = fixture.amend(&made[1], &[("g", b"y\n")]);
        click(cx, window, REFRESH_ID);
        assert_eq!(tip(cx, &started), "Fix the conflict: click the red file");
        assert!(!is_enabled(cx, window, WRITE_ID));
    }

    /// Two divergent changes, the later one first.
    fn both() -> (Fixture, [Committed; 2]) {
        let Copies { fixture, base, top, .. } = undescribed();
        let next = fixture.commit_on(&[&base], "next\n", &[("g", G)]);
        let made = [("next\n", G_FIRST), ("next\n", G_LAST)];
        let (next, _) = add_copies(&fixture, &base, &next, made);
        (fixture, [next, top])
    }

    #[gpui_kit::test]
    fn another_change_shows_on_one_row_until_it_is_selected(cx: &mut TestAppContext) {
        let (fixture, [next, first]) = both();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(0));
        assert_eq!(label(cx, window, SUMMARY_ID), "2 divergent changes");
        assert_eq!(
            label(cx, window, change_id(0)),
            format!("{} next 2 copies", &next.change_id[..SHORT])
        );
        let row = label(cx, window, change_id(1));
        assert_eq!(
            row,
            format!("{} top descriptions differ · 2 copies", &first.change_id[..SHORT])
        );
        press(cx, window, "down");
        press(cx, window, "down");
        assert!(is_selected(cx, window, change_id(1)));
        // The files stay on the last copy until Enter selects the change.
        press(cx, window, "enter");
        assert!(!is_selected(cx, window, change_id(1)));
        assert_eq!(
            label(cx, window, change_id(0)),
            format!("{} next 2 copies", &next.change_id[..SHORT])
        );
        assert!(is_selected(cx, window, copy_id(0)));
        // Enter on a copy converges all the changes.
        press(cx, window, "enter");
        assert_eq!([&first, &next].map(|one| visible(&fixture, one).len()), [1, 1]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_file_does_not_open_while_the_solution_is_written(cx: &mut TestAppContext) {
        let (fixture, [next, _]) = both();
        let started = start(cx, &fixture);
        act(cx, started.window, |window, cx| {
            window.click(WRITE_ID, cx);
            window.click(file_id(0), cx);
        });
        cx.run_until_parked();
        assert_eq!(visible(&fixture, &next).len(), 1);
        assert_eq!(windows::<DiffWindow>(cx).len(), 0);
    }

    #[gpui_kit::test]
    fn the_author_of_the_working_copy_stays_chosen_after_an_edit_on_disk(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        let _ = fixture.reauthor(&low, "Other", "other@example.com");
        fixture.edit(&top);
        fixture.check_out_to_disk();
        let started = start(cx, &fixture);
        let window = started.window;
        assert!(label(cx, window, value_id(Author)).ends_with("Author: Other"));
        let mine = usize::from(is_toggled(cx, window, take_id(0, Author)));
        click(cx, window, take_id(mine, Author));
        assert!(label(cx, window, value_id(Author)).ends_with("Author: triad"));
        // The next snapshot gives `@` another commit ID.
        fixture.write("new", b"new\n");
        click(cx, window, WRITE_ID);
        assert_eq!(visible(&fixture, &top).len(), 2);
        click(cx, window, REFRESH_ID);
        assert!(label(cx, window, value_id(Author)).ends_with("Author: triad"));
        assert!(!shown(cx, window, NOTE_ID));
        assert!(is_enabled(cx, window, WRITE_ID));
    }

    #[gpui_kit::test]
    fn the_parents_of_the_working_copy_stay_chosen_after_an_edit_on_disk(cx: &mut TestAppContext) {
        let (Copies { fixture, top, .. }, left, _) = moved();
        fixture.edit(&top);
        fixture.check_out_to_disk();
        let started = start(cx, &fixture);
        let window = started.window;
        let mine = usize::from(!label(cx, window, copy_id(0)).contains(short(&top)));
        click(cx, window, take_id(mine, Parents));
        fixture.write("new", b"new\n");
        click(cx, window, WRITE_ID);
        assert_eq!(visible(&fixture, &top).len(), 2);
        click(cx, window, REFRESH_ID);
        assert!(!shown(cx, window, NOTE_ID));
        click(cx, window, WRITE_ID);
        let (solution, _) = solution(&fixture, &top);
        assert_eq!(fixture.parents_of(&solution), [left.commit]);
    }

    #[gpui_kit::test]
    fn a_refresh_says_that_a_chosen_copy_is_gone(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        let _ = fixture.reauthor(&low, "Other", "other@example.com");
        let started = start(cx, &fixture);
        let window = started.window;
        let mine = usize::from(is_toggled(cx, window, take_id(0, Author)));
        click(cx, window, take_id(mine, Author));
        let _ = fixture.reauthor(&top, "Other", "other@example.com");
        click(cx, window, REFRESH_ID);
        assert_eq!(
            label(cx, window, NOTE_ID),
            "A copy that you chose is gone: check the parents and the author"
        );
    }

    fn description(cx: &TestAppContext, started: &Started) -> gpui_kit::SharedString {
        cx.read(|cx| started.view.read(cx).description(cx))
    }

    /// The first text of the field is not a choice of the user, so a new description of the
    /// newest copy replaces it.
    #[gpui_kit::test]
    fn a_refresh_takes_the_new_description_of_the_newest_copy(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(description(cx, &started), "top\n\nmore");
        let _ = fixture.describe_without_git_export(&top, "described later\n");
        click(cx, window, REFRESH_ID);
        assert_eq!(description(cx, &started), "described later");
        press(cx, window, "escape");
        assert!(!cx.has_pending_prompt(), "the user chose nothing");
        let started = start(cx, &fixture);
        click(cx, started.window, WRITE_ID);
        assert_eq!(solution(&fixture, &top).1, "described later\n");
    }

    #[gpui_kit::test]
    fn a_refresh_keeps_a_typed_description(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-a"));
        press(cx, window, "x");
        let _ = fixture.describe_without_git_export(&top, "described later\n");
        click(cx, window, REFRESH_ID);
        assert_eq!(description(cx, &started), "x");
        click(cx, window, WRITE_ID);
        assert_eq!(solution(&fixture, &top).1, "x\n");
    }

    /// The text stays the user's own when the newest copy has the same one for a time, also
    /// after an edit that brings it back.
    #[gpui_kit::test]
    fn a_refresh_keeps_a_typed_description_that_a_copy_had_for_a_time(cx: &mut TestAppContext) {
        for edit in [false, true] {
            let Copies { fixture, top, .. } = undescribed();
            let started = start(cx, &fixture);
            let window = started.window;
            click(cx, window, FIELD_ID);
            press(cx, window, &format!("{SECONDARY}-a"));
            press(cx, window, "x");
            let top = fixture.describe_without_git_export(&top, "x\n");
            click(cx, window, REFRESH_ID);
            if edit {
                click(cx, window, FIELD_ID);
                press(cx, window, &format!("{SECONDARY}-a"));
                press(cx, window, "y");
                press(cx, window, "backspace");
                press(cx, window, "x");
            }
            let _ = fixture.describe_without_git_export(&top, "another default\n");
            click(cx, window, REFRESH_ID);
            assert_eq!(description(cx, &started), "x", "after an edit: {edit}");
            click(cx, window, WRITE_ID);
            assert_eq!(solution(&fixture, &top).1, "x\n");
        }
    }

    /// An edit that the user takes back leaves the first text, which follows the newest copy.
    #[gpui_kit::test]
    fn a_refresh_replaces_a_description_whose_edit_the_user_took_back(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-a"));
        press(cx, window, "x");
        press(cx, window, &format!("{SECONDARY}-z"));
        assert_eq!(description(cx, &started), "top\n\nmore");
        let _ = fixture.describe_without_git_export(&top, "described later\n");
        click(cx, window, REFRESH_ID);
        assert_eq!(description(cx, &started), "described later");
    }

    #[gpui_kit::test]
    fn a_refresh_leaves_a_description_that_the_user_removed_open(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-a"));
        press(cx, window, "backspace");
        let _ = fixture.describe_without_git_export(&top, "described later\n");
        click(cx, window, REFRESH_ID);
        assert_eq!(description(cx, &started), "");
        assert_eq!(label(cx, window, NOTE_ID), "Choose the description");
    }

    /// jj finds the description of the first list, and none after both copies change it.
    #[gpui_kit::test]
    fn a_refresh_gives_a_description_that_jj_finds_no_more(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        let started = start(cx, &fixture);
        let window = started.window;
        assert_eq!(description(cx, &started), "one");
        let low = fixture.describe_without_git_export(&low, "low\n");
        let _ = fixture.describe_without_git_export(&top, "top\n");
        let _ = fixture.committed_earlier(&low, 60);
        click(cx, window, REFRESH_ID);
        assert_eq!(description(cx, &started), "top");
        assert!(is_enabled(cx, window, WRITE_ID));
    }

    #[gpui_kit::test]
    fn a_refresh_keeps_the_description_of_a_proposal(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let choices =
            ConvergeChoices { message: Some("Agent".to_owned()), ..ConvergeChoices::default() };
        let started = start_review(cx, &fixture, choices, &[], false);
        let _ = fixture.describe_without_git_export(&top, "described later\n");
        click(cx, started.window, REFRESH_ID);
        assert_eq!(description(cx, &started), "Agent");
    }

    #[gpui_kit::test]
    fn copies_named_by_commit_id_converge_and_end_the_run(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        let started = start_on(cx, &fixture, &[&top.commit, &low.commit]);
        click(cx, started.window, WRITE_ID);
        assert_eq!(visible(&fixture, &top).len(), 1);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// Where the user names the commits.
    #[derive(Clone, Copy)]
    enum Named {
        Argument,
        Setting,
    }

    /// Converge the two changes that have the copies `ids`.
    fn converge_both(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        ids: &[&str],
        named: Named,
    ) -> Started {
        let started = match named {
            Named::Argument => start_on(cx, fixture, ids),
            Named::Setting => start_with_setting(cx, fixture, &ids.join(" | ")),
        };
        let window = started.window;
        assert_eq!(label(cx, window, SUMMARY_ID), "2 divergent changes");
        click(cx, window, WRITE_ID);
        started
    }

    fn converge_two_changes(cx: &mut TestAppContext, named: Named) {
        let Copies { fixture, base, top, low, .. } = solvable();
        let next = fixture.commit_on(&[&base], "next\n", &[("g", G)]);
        let made = [("next\n", G_FIRST), ("next\n", G_LAST)];
        let (next, other) = add_copies(&fixture, &base, &next, made);
        let ids = [&top, &low, &next, &other].map(|copy| copy.commit.as_str());
        let started = converge_both(cx, &fixture, &ids, named);
        assert_eq!([&top, &next].map(|one| visible(&fixture, one).len()), [1, 1]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn two_changes_named_by_commit_id_converge(cx: &mut TestAppContext) {
        converge_two_changes(cx, Named::Argument);
    }

    #[gpui_kit::test]
    fn two_changes_that_the_setting_names_converge(cx: &mut TestAppContext) {
        converge_two_changes(cx, Named::Setting);
    }

    fn converge_a_change_over_another(cx: &mut TestAppContext, named: Named) {
        let Copies { fixture, top, low, .. } = solvable();
        let above = fixture.commit_on(&[&top], "above\n", &[("g", G_FIRST)]);
        let copies: [Copied<'_>; 2] = [
            (&[&top], "above\n", &[("g", G_FIRST), ("h", b"h\n")]),
            (&[&top], "above\n", &[("g", G_FIRST), ("i", b"i\n")]),
        ];
        let made = fixture.diverge(&above, &copies);
        let ids = [&top, &low, &made[0], &made[1]].map(|copy| copy.commit.as_str());
        let started = converge_both(cx, &fixture, &ids, named);
        let (below, _) = solution(&fixture, &top);
        let (above, _) = solution(&fixture, &above);
        assert_eq!(fixture.parents_of(&above), [below.commit]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_change_over_another_converges_by_its_commit_ids(cx: &mut TestAppContext) {
        converge_a_change_over_another(cx, Named::Argument);
    }

    #[gpui_kit::test]
    fn a_change_over_another_converges_by_the_setting(cx: &mut TestAppContext) {
        converge_a_change_over_another(cx, Named::Setting);
    }

    #[gpui_kit::test]
    fn escape_closes_the_window_after_the_field_with_the_focus_goes(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, FIELD_ID);
        // Another program converges the change.
        let elsewhere = ConvergeRequest {
            revsets: &[],
            change: None,
            parents_of: None,
            description: Some(DescriptionChoice::Text("elsewhere\n")),
            author_of: None,
            files: &[],
            mode: ConvergeMode::Write,
        };
        let discovery = merge_session::repository::Discovery::new(ConfigEnv::default());
        converge(fixture.root().as_std_path(), &elsewhere, &discovery).expect("converged");
        assert_eq!(visible(&fixture, &top).len(), 1);
        click(cx, window, REFRESH_ID);
        assert!(shown(cx, window, EMPTY_ID));
        press(cx, window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// Click Done, then press Escape before the write ends.
    fn converge_and_close(cx: &mut TestAppContext, window: AnyWindowHandle) {
        act(cx, window, |window, cx| {
            window.click(WRITE_ID, cx);
            window.press("escape", cx);
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_close_during_a_write_that_loses_nothing_ends_the_run(cx: &mut TestAppContext) {
        let (fixture, [next, first]) = both();
        let started = start(cx, &fixture);
        converge_and_close(cx, started.window);
        assert_eq!([&next, &first].map(|one| visible(&fixture, one).len()), [1, 1]);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_close_during_a_write_that_is_refused_keeps_the_window(cx: &mut TestAppContext) {
        let Copies { fixture, base, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, take_id(1, Description));
        fixture.commit_on(&[&base], "elsewhere\n", &[("g", G)]);
        converge_and_close(cx, window);
        assert_eq!(visible(&fixture, &top).len(), 2);
        assert_eq!(started.finished.codes(), []);
        let note = label(cx, window, FAILURE_ID);
        assert!(note.contains("nothing is written"), "{note}");
        // The choice stays, so the next close asks.
        press(cx, window, "escape");
        assert!(cx.has_pending_prompt());
    }

    /// Unix only: a read-only directory makes the checkout fail.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_stale_working_copy_after_a_write_shows_the_warning(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;
        const READ_ONLY_DIR: u32 = 0o555;
        const WRITABLE_DIR: u32 = 0o755;
        let Copies { fixture, top, .. } = solvable();
        fixture.edit(&top);
        fixture.check_out_to_disk();
        let started = start(cx, &fixture);
        let mode = |mode| {
            std::fs::set_permissions(fixture.root(), std::fs::Permissions::from_mode(mode))
                .expect("chmod");
        };
        mode(READ_ONLY_DIR);
        click(cx, started.window, WRITE_ID);
        mode(WRITABLE_DIR);
        assert_eq!(visible(&fixture, &top).len(), 1);
        assert_eq!(started.finished.codes(), []);
        assert_eq!(
            label(cx, started.window, NOTE_ID),
            "The working copy is stale: run jj workspace update-stale"
        );
    }

    #[gpui_kit::test]
    fn a_new_conflict_in_a_descendant_ends_the_run_with_1(cx: &mut TestAppContext) {
        let Copies { fixture, low, .. } = solvable();
        let clash = fixture.commit_on(&[&low], "clash\n", &[("g", b"z\nb\nc\nd\nE\n")]);
        let started = start(cx, &fixture);
        click(cx, started.window, WRITE_ID);
        let line = format!("\n  {}: none -> g", &clash.change_id[..SHORT]);
        assert!(started.reports()[0].ends_with(&line), "{:?}", started.reports());
        assert_eq!(started.finished.codes(), [ExitCode::Conflicts]);
    }

    #[gpui_kit::test]
    fn the_preview_of_a_change_that_is_not_selected_now_is_dropped(cx: &mut TestAppContext) {
        let (fixture, [next, _]) = both();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(0));
        act(cx, window, |window, cx| {
            window.click(change_id(1), cx);
            window.click(change_id(0), cx);
        });
        cx.run_until_parked();
        assert!(label(cx, window, change_id(0)).starts_with(&next.change_id[..SHORT]));
        assert!(!shown(cx, window, NOTE_ID));
        assert!(is_enabled(cx, window, WRITE_ID));
    }

    #[gpui_kit::test]
    fn a_preview_of_other_copies_than_the_list_waits_for_refresh(cx: &mut TestAppContext) {
        let (Copies { fixture, top, .. }, ..) = moved();
        let started = start(cx, &fixture);
        let window = started.window;
        // A copy gets another commit ID. Other parents start a new preview.
        let _ = fixture.reauthor(&top, "Other", "other@example.com");
        let other = usize::from(label(cx, window, copy_id(0)).contains(short(&top)));
        click(cx, window, take_id(other, Parents));
        assert_eq!(
            label(cx, window, NOTE_ID),
            "The repository changed since the list: refresh it to converge"
        );
        assert!(!is_enabled(cx, window, WRITE_ID));
        click(cx, window, REFRESH_ID);
        assert!(is_enabled(cx, window, WRITE_ID));
    }

    #[gpui_kit::test]
    fn the_choices_of_a_change_stay_while_another_is_selected(cx: &mut TestAppContext) {
        let (fixture, _) = both();
        let started = start(cx, &fixture);
        let window = started.window;
        click(cx, window, change_id(1));
        click(cx, window, take_id(1, Description));
        click(cx, window, change_id(0));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "next");
        click(cx, window, change_id(1));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "low");
        assert_eq!(dots(cx, &started, Description), [false, true]);
    }

    #[gpui_kit::test]
    fn a_close_without_a_choice_ends_the_run_with_1(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        press(cx, started.window, "escape");
        assert!(!cx.has_pending_prompt());
        assert_eq!(started.finished.codes(), [ExitCode::Conflicts]);
        assert_eq!(visible(&fixture, &top).len(), 2);
    }

    #[gpui_kit::test]
    fn a_close_with_a_choice_asks_and_keep_editing_stays(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        click(cx, started.window, take_id(1, Description));
        press(cx, started.window, "escape");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Keep Editing");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), []);
        press(cx, started.window, "escape");
        cx.simulate_prompt_answer("Discard");
        cx.run_until_parked();
        assert_eq!(started.finished.codes(), [ExitCode::Conflicts]);
        assert_eq!(visible(&fixture, &top).len(), 2);
    }

    #[gpui_kit::test]
    fn done_as_the_answer_writes_and_closes(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        click(cx, started.window, take_id(1, Description));
        press(cx, started.window, "escape");
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        assert_eq!(solution(&fixture, &top).1, "low\n");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_close_offers_to_write_the_choices_of_each_change(cx: &mut TestAppContext) {
        let (fixture, [next, first]) = both();
        let started = start(cx, &fixture);
        click(cx, started.window, change_id(1));
        click(cx, started.window, take_id(1, Description));
        click(cx, started.window, change_id(0));
        press(cx, started.window, "escape");
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        assert_eq!(solution(&fixture, &first).1, "low\n");
        assert_eq!(visible(&fixture, &next).len(), 1);
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_copy_outside_the_revset_shows_the_reason(cx: &mut TestAppContext) {
        let Copies { fixture, base, one, top, low } = undescribed();
        let third = fixture.divergent_copy(&top, &[&base], "third\n");
        let revset = format!("{} | {}", top.commit, low.commit);
        let started = start_on(cx, &fixture, &[&revset]);
        // `CHANGE/N` names the same commit in the window and in jj.
        let numbered = |commit: &Committed| {
            let repo = fixture.open();
            let names = |n: &usize| {
                let named = vcs::Repository::commits(&repo, &format!("{}/{n}", commit.change_id));
                named.expect("jj resolves it")[0].as_str() == commit.commit
            };
            let number = (0..3).find(names).expect("one of three");
            format!("/{number} {}", short(commit))
        };
        assert_eq!(
            label(cx, started.window, outside_id(0)),
            format!("{} third not in the revset", numbered(&third))
        );
        let rows = [0, 1].map(|copy| label(cx, started.window, copy_id(copy)));
        assert!(rows.is_sorted(), "{rows:?}");
        // The buttons have the numbers of the rows.
        for (copy, row) in rows.iter().enumerate() {
            let button = label(cx, started.window, take_id(copy, Description));
            assert_eq!(button.split(':').next(), row.split(' ').next());
        }
        for copy in [&top, &low] {
            let start = numbered(copy);
            assert!(rows.iter().any(|row| row.starts_with(&start)), "{start}: {rows:?}");
        }
        assert_eq!(one.change_id, third.change_id);
    }

    #[gpui_kit::test]
    fn the_menu_of_a_copy_takes_its_values(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        right_click(cx, window, copy_id(1));
        assert_eq!(label(cx, window, gpui_kit::ElementId::Integer(0)), "Use description");
        click(cx, window, gpui_kit::ElementId::Integer(0));
        assert_eq!(dots(cx, &started, Description), [false, true]);
    }

    #[gpui_kit::test]
    fn tab_goes_round_the_copies_the_description_and_the_files(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = solvable();
        let started = start(cx, &fixture);
        let window = started.window;
        press(cx, window, "tab");
        type_text(cx, window, "x");
        cx.run_until_parked();
        let text = cx.read(|cx| started.view.read(cx).description(cx));
        assert!(text.contains('x') && text.len() == 4, "{text}");
        press(cx, window, "tab");
        assert!(is_selected(cx, window, file_id(0)));
        press(cx, window, "tab");
        press(cx, window, "down");
        assert!(is_selected(cx, window, copy_id(1)));
        press(cx, window, "shift-tab");
        press(cx, window, "enter");
        assert_eq!(windows::<DiffWindow>(cx).len(), 1);
    }

    /// Enter on a button that takes a value is a click on it, and does not converge.
    #[gpui_kit::test]
    fn the_enter_key_on_a_take_button_takes_its_value(cx: &mut TestAppContext) {
        const MOST_STOPS: usize = 20;
        let Copies { fixture, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        let operations = fixture.operation_ids().len();
        let reached = (0..MOST_STOPS).any(|_| {
            act(cx, window, |window, cx| {
                window.focus_next(cx);
                window.render_frame(cx);
                window.find(take_id(1, Description)).focused() == Some(true)
            })
        });
        assert!(reached, "the button takes the focus");
        assert_eq!(dots(cx, &started, Description), [true, false]);
        type_key(cx, window, "enter");
        assert_eq!(dots(cx, &started, Description), [false, true]);
        assert_eq!(fixture.operation_ids().len(), operations, "nothing is written");
        assert_eq!(started.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn a_refresh_that_finds_no_divergent_change_says_so_and_closes_with_0(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = solvable();
        let started = start(cx, &fixture);
        let request = merge_session::jj_native::ConvergeRequest {
            mode: merge_session::jj_native::ConvergeMode::Write,
            ..Default::default()
        };
        fixture.open().converge(&request).expect("the converge writes");
        click(cx, started.window, REFRESH_ID);
        assert_eq!(label(cx, started.window, EMPTY_ID), "No divergent changes");
        assert!(!is_enabled(cx, started.window, WRITE_ID));
        press(cx, started.window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    /// `--review` (spec §7.5.7): the window opens with the values of the proposal, and only
    /// Done writes them.
    #[gpui_kit::test]
    fn a_proposal_opens_with_its_choices_and_converge_writes_them(cx: &mut TestAppContext) {
        let (Copies { fixture, top, low, .. }, left, right) = moved();
        let choices = ConvergeChoices {
            parents_of: Some(low.commit.clone()),
            message: Some("Say it\n\nin full".to_owned()),
            ..ConvergeChoices::default()
        };
        let started = start_review(cx, &fixture, choices, &[], false);
        let window = started.window;
        assert_eq!(dots(cx, &started, Parents), [false, true]);
        assert_eq!(label(cx, window, value_id(Parents)), format!("Parents: {}", short(&right)));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "Say it\n\nin full");
        assert_eq!(visible(&fixture, &top).len(), 2);
        // The user can take another value.
        click(cx, window, take_id(0, Parents));
        click(cx, window, WRITE_ID);
        let (commit, description) = solution(&fixture, &top);
        assert_eq!(fixture.parents_of(&commit), [left.commit]);
        assert_eq!(description, "Say it\n\nin full\n");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn a_proposal_takes_the_description_of_a_copy_also_an_empty_one(cx: &mut TestAppContext) {
        for (low, field) in [("low\n\nmore\n", "low\n\nmore"), ("", "")] {
            let Copies { fixture, low, .. } = copies([("top\n", G_FIRST), (low, G_LAST)]);
            let expected = fixture.description(&low);
            let choices = ConvergeChoices {
                description_of: Some(low.commit.clone()),
                ..ConvergeChoices::default()
            };
            let started = start_review(cx, &fixture, choices, &[], false);
            assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), field);
            assert_eq!(dots(cx, &started, Description), [false, true]);
            click(cx, started.window, WRITE_ID);
            assert_eq!(solution(&fixture, &low).1, expected);
        }
    }

    #[gpui_kit::test]
    fn a_proposal_takes_the_author_of_a_copy(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        let renamed = fixture.reauthor(&low, "Other", "other@example.com");
        // jj finds the author that one copy changed, so the proposal takes the other.
        let choices =
            ConvergeChoices { author_of: Some(top.commit.clone()), ..ConvergeChoices::default() };
        let started = start_review(cx, &fixture, choices, &[], false);
        assert!(!label(cx, started.window, value_id(Author)).ends_with("Author: Other"));
        click(cx, started.window, WRITE_ID);
        assert_eq!(visible(&fixture, &renamed).len(), 1);
    }

    /// The field shows a description of the repository, which can hold any character (spec §5).
    #[gpui_kit::test]
    fn the_description_field_marks_unusual_characters(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = undescribed();
        let started = start_review(cx, &fixture, ConvergeChoices::default(), &[], false);
        let marker = cx.read(|cx| started.view.read(cx).description_marker(cx));
        assert_eq!(crate::unusual::marks(marker), Some(crate::unusual::EDITOR_MARKS));
    }

    /// `--note VALUE=TEXT`: the reasons are of the first list, so a refresh removes them. The
    /// choices stay.
    #[gpui_kit::test]
    fn the_reasons_of_a_proposal_show_over_the_description_until_a_refresh(
        cx: &mut TestAppContext,
    ) {
        let Copies { fixture, low, .. } = undescribed();
        let choices = ConvergeChoices {
            description_of: Some(low.commit.clone()),
            ..ConvergeChoices::default()
        };
        let notes = [(Description, "Names the \u{202e}fix"), (Parents, "Both agree")];
        let started = start_review(cx, &fixture, choices, &notes, false);
        let window = started.window;
        assert_eq!(label(cx, window, reason_id(Parents)), "Agent’s reason: Both agree");
        assert_eq!(
            label(cx, window, reason_id(Description)),
            "Agent’s reason: Names the \\u202efix"
        );
        assert!(!shown(cx, window, reason_id(Author)));
        let [parents, description] =
            [Parents, Description].map(|value| bounds(cx, window, reason_id(value)));
        // Each reason is under its value.
        assert!(parents.top() >= bounds(cx, window, value_id(Parents)).bottom());
        assert!(parents.bottom() <= bounds(cx, window, value_id(Description)).top());
        assert!(description.top() >= bounds(cx, window, value_id(Description)).bottom());
        // The text starts under the text of the rows.
        assert_eq!((parents.left(), description.left()), (LIST_INSET, LIST_INSET));
        assert!(bounds(cx, window, FIELD_ID).top() >= description.bottom());
        click(cx, window, REFRESH_ID);
        assert!(!shown(cx, window, reason_id(Parents)));
        assert!(!shown(cx, window, reason_id(Description)));
        assert_eq!(dots(cx, &started, Description), [false, true]);
    }

    /// Parents and an author that all the copies have show only with a reason for them.
    #[gpui_kit::test]
    fn a_reason_for_a_shared_value_shows_with_the_value(cx: &mut TestAppContext) {
        let Copies { fixture, base, .. } = solvable();
        let notes = [(Author, "One person"), (Parents, "No rebase")];
        let started = start_review(cx, &fixture, ConvergeChoices::default(), &notes, false);
        let window = started.window;
        assert_eq!(label(cx, window, value_id(Author)), "Author: triad same in both copies");
        assert_eq!(label(cx, window, reason_id(Author)), "Agent’s reason: One person");
        let parents = format!("Parents: {} same in both copies", short(&base));
        assert_eq!(label(cx, window, value_id(Parents)), parents);
        assert_eq!(label(cx, window, reason_id(Parents)), "Agent’s reason: No rebase");
        click(cx, window, REFRESH_ID);
        for value in [Author, Parents] {
            assert!(!shown(cx, window, value_id(value)));
            assert!(!shown(cx, window, reason_id(value)));
        }
    }

    /// To refuse a proposal, the user closes the window. A change of the user asks first.
    #[gpui_kit::test]
    fn a_close_asks_only_when_the_user_changed_the_proposal(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = undescribed();
        let choices = || ConvergeChoices {
            description_of: Some(low.commit.clone()),
            ..ConvergeChoices::default()
        };
        let started = start_review(cx, &fixture, choices(), &[], true);
        press(cx, started.window, "escape");
        assert!(!cx.has_pending_prompt());
        assert_eq!(started.finished.codes(), [ExitCode::Conflicts]);
        assert_eq!(started.reports(), [""; 0]);

        let started = start_review(cx, &fixture, choices(), &[], true);
        click(cx, started.window, take_id(0, Description));
        press(cx, started.window, "escape");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        assert_eq!(solution(&fixture, &top).1, "top\n\nmore\n");
    }

    /// The value that jj finds is also a change of a proposal that has another.
    #[gpui_kit::test]
    fn a_close_asks_when_the_user_takes_the_value_of_jj_over_the_proposal(cx: &mut TestAppContext) {
        // One copy alone changed the description `one`, so jj finds `two`.
        let Copies { fixture, top, low, .. } = copies([("one\n", b"x\n"), ("two\n", b"x\n")]);
        let choices = ConvergeChoices {
            description_of: Some(top.commit.clone()),
            ..ConvergeChoices::default()
        };
        let started = start_review(cx, &fixture, choices, &[], false);
        let window = started.window;
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "one");
        let two = usize::from(!label(cx, window, copy_id(0)).contains(short(&low)));
        click(cx, window, take_id(two, Description));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "two");
        press(cx, window, "escape");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        assert_eq!(solution(&fixture, &top).1, "two\n");
    }

    /// A snapshot gives `@` another commit ID, which is no change of the user.
    #[gpui_kit::test]
    fn a_refresh_after_an_edit_on_disk_leaves_the_proposal_unchanged(cx: &mut TestAppContext) {
        let (Copies { fixture, top, .. }, ..) = moved();
        fixture.edit(&top);
        fixture.check_out_to_disk();
        let mut at = top.clone();
        for changes in [false, true] {
            let choices = ConvergeChoices {
                parents_of: Some(at.commit.clone()),
                ..ConvergeChoices::default()
            };
            let before = visible(&fixture, &top);
            let started = start_review(cx, &fixture, choices, &[], false);
            let window = started.window;
            fixture.write("new", if changes { b"2\n" } else { b"1\n" });
            click(cx, window, REFRESH_ID);
            let mut now = visible(&fixture, &top);
            now.retain(|copy| !before.contains(copy));
            at = now.pop().expect("another commit ID");
            // The new commit can have another number.
            let mine = usize::from(!label(cx, window, copy_id(0)).contains(short(&at)));
            assert!(is_toggled(cx, window, take_id(mine, Parents)));
            if changes {
                click(cx, window, take_id(1 - mine, Parents));
            }
            press(cx, window, "escape");
            assert_eq!(cx.has_pending_prompt(), changes);
        }
    }

    #[gpui_kit::test]
    fn a_refresh_is_silent_about_a_proposed_copy_that_the_user_replaced(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        let _ = fixture.reauthor(&low, "Other", "other@example.com");
        let choices =
            ConvergeChoices { author_of: Some(top.commit.clone()), ..ConvergeChoices::default() };
        let started = start_review(cx, &fixture, choices, &[], false);
        let window = started.window;
        let other = usize::from(is_toggled(cx, window, take_id(0, Author)));
        click(cx, window, take_id(other, Author));
        assert!(label(cx, window, value_id(Author)).ends_with("Author: Other"));
        let _ = fixture.reauthor(&top, "Other", "other@example.com");
        click(cx, window, REFRESH_ID);
        assert!(!shown(cx, window, NOTE_ID));
        assert!(is_enabled(cx, window, WRITE_ID));
    }

    /// The write gives the text of the field one line end, and leaves an empty text empty.
    #[gpui_kit::test]
    fn a_proposed_message_is_written_with_one_line_end(cx: &mut TestAppContext) {
        for (message, written) in [("Agent", "Agent\n"), ("Agent\n\n", "Agent\n"), ("\n", "")] {
            let Copies { fixture, top, .. } = undescribed();
            let choices =
                ConvergeChoices { message: Some(message.to_owned()), ..ConvergeChoices::default() };
            let started = start_review(cx, &fixture, choices, &[], false);
            click(cx, started.window, WRITE_ID);
            assert_eq!(solution(&fixture, &top).1, written);
        }
    }

    #[gpui_kit::test]
    fn the_description_that_jj_finds_is_written_unchanged(cx: &mut TestAppContext) {
        for description in ["one\n\n", "one"] {
            let Copies { fixture, top, .. } =
                copies([(description, G_FIRST), (description, G_LAST)]);
            let started = start(cx, &fixture);
            click(cx, started.window, WRITE_ID);
            assert_eq!(solution(&fixture, &top).1, description);
        }
    }

    #[gpui_kit::test]
    fn an_undo_brings_back_a_proposed_empty_description(cx: &mut TestAppContext) {
        let Copies { fixture, low, .. } = copies([("", b"x\n"), ("two\n", b"x\n")]);
        let choices =
            ConvergeChoices { message: Some(String::new()), ..ConvergeChoices::default() };
        let started = start_review(cx, &fixture, choices, &[], false);
        let window = started.window;
        let two = usize::from(!label(cx, window, copy_id(0)).contains(short(&low)));
        click(cx, window, take_id(two, Description));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "two");
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-z"));
        assert_eq!(cx.read(|cx| started.view.read(cx).description(cx)), "");
        assert!(is_enabled(cx, window, WRITE_ID));
        press(cx, window, "escape");
        assert!(!cx.has_pending_prompt());
    }

    /// `--review --json`: the write prints one line, the object of `--headless --json`.
    #[gpui_kit::test]
    fn a_write_of_a_proposal_prints_one_line_of_json(cx: &mut TestAppContext) {
        let Copies { fixture, base, top, .. } =
            copies([("one\n", b"\0\xff2"), ("one\n", b"\0\xff3")]);
        let started = start_review(cx, &fixture, ConvergeChoices::default(), &[], true);
        // A conflict of binary files cannot open, so the solution keeps it.
        click(cx, started.window, file_id(0));
        click(cx, started.window, WRITE_ID);
        cx.simulate_prompt_answer("Done");
        cx.run_until_parked();
        let (commit, _) = solution(&fixture, &top);
        let reports = started.reports();
        assert_eq!((reports.len(), reports[0].lines().count()), (1, 1));
        let line: serde_json::Value = serde_json::from_str(&reports[0]).expect("JSON");
        assert_eq!(line["event"], "write");
        assert_eq!(line["command"], "converge");
        assert_eq!(line["written"], true);
        assert_eq!(line["change"]["change_id"], top.change_id.as_str());
        let solution = &line["solution"];
        assert_eq!(solution["commit"], commit.commit.as_str());
        assert_eq!(solution["description"], "one\n");
        assert_eq!(solution["parents"], serde_json::json!([base.commit]));
        assert_eq!(solution["conflicts"], serde_json::json!(["g"]));
    }

    /// A second divergent change, on `base`.
    fn another_change(fixture: &Fixture, base: &Committed) -> Committed {
        let other = fixture.commit_on(&[base], "other\n", &[("h", b"h\n")]);
        let _ = fixture.divergent_copy(&other, &[base], "other copy\n");
        other
    }

    /// `--review` is of one change, and so is its line of JSON.
    #[gpui_kit::test]
    fn a_refresh_of_a_proposal_lists_its_change_alone(cx: &mut TestAppContext) {
        let Copies { fixture, base, top, .. } = solvable();
        let started = start_review(cx, &fixture, ConvergeChoices::default(), &[], true);
        let window = started.window;
        let other = another_change(&fixture, &base);
        click(cx, window, REFRESH_ID);
        let listed: Vec<String> = cx.read(|cx| {
            started.view.read(cx).changes().iter().map(|c| c.change_id.clone()).collect()
        });
        assert_eq!(listed, [top.change_id.as_str()]);
        click(cx, window, WRITE_ID);
        let reports = started.reports();
        assert_eq!((reports.len(), reports[0].lines().count()), (1, 1));
        let line: serde_json::Value = serde_json::from_str(&reports[0]).expect("JSON");
        assert_eq!(line["change"]["change_id"], top.change_id.as_str());
        assert_eq!(visible(&fixture, &top).len(), 1);
        assert_eq!(visible(&fixture, &other).len(), 2);
    }

    #[gpui_kit::test]
    fn a_refresh_after_the_change_of_a_proposal_converged_lists_no_other(cx: &mut TestAppContext) {
        let Copies { fixture, base, .. } = solvable();
        let started = start_review(cx, &fixture, ConvergeChoices::default(), &[], true);
        let window = started.window;
        let write = ConvergeRequest { mode: ConvergeMode::Write, ..Default::default() };
        fixture.open().converge(&write).expect("the converge writes");
        let _ = another_change(&fixture, &base);
        // The second Refresh has no listed change to go by.
        for _ in 0..2 {
            click(cx, window, REFRESH_ID);
            assert!(shown(cx, window, EMPTY_ID));
            assert!(!is_enabled(cx, window, WRITE_ID));
        }
        press(cx, window, "escape");
        assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(started.reports(), [""; 0]);
    }

    /// STYLE.md § Tool windows.
    #[gpui_kit::test]
    fn the_layout_follows_the_style(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = solvable();
        // A reason shows the row of each value.
        let notes = ConvergeValue::ALL.map(|value| (value, "reason"));
        let started = start_review(cx, &fixture, ConvergeChoices::default(), &notes, false);
        let window = started.window;
        assert_frame(cx, window, SUMMARY_ID, (WRITE_ID, Kind::Text), change_id(0));
        assert_refresh(cx, window, REFRESH_ID);
        let width = viewport_width(cx, window);
        assert_eq!(width, gpui_kit::px(520.));
        for row in [copy_id(0), copy_id(1)] {
            let at = bounds(cx, window, row);
            assert_eq!((at.left(), at.right()), (LIST_INSET, width - LIST_INSET));
            assert_eq!(at.size.height, ROW_HEIGHT);
        }
        let field = bounds(cx, window, FIELD_ID);
        assert_eq!((field.left(), field.right()), (SIDE, width - SIDE));
        assert!(field.top() >= bounds(cx, window, value_id(Description)).bottom());
        assert!(field.bottom() <= bounds(cx, window, copy_id(0)).top());
        // The names of the values start under the IDs of the changes.
        for value in ConvergeValue::ALL {
            assert_eq!(bounds(cx, window, value_id(value)).left(), SIDE);
        }
    }

    /// STYLE.md § Controls, Segmented control.
    #[gpui_kit::test]
    fn the_choices_of_a_value_are_one_control(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        let at = |cx: &mut TestAppContext| {
            [0, 1].map(|copy| bounds(cx, window, take_id(copy, Description)))
        };
        let open = at(cx);
        let [first, second] = open;
        assert_eq!(first.left(), SIDE + VALUE_COLUMN);
        assert_eq!((first.size.height, second.size.height), (SEGMENT, SEGMENT));
        // The two share one edge.
        assert_eq!((second.left(), second.top()), (first.right() - gpui_kit::px(1.), first.top()));
        // A choice moves no button to the side: the tick has its room before it shows.
        click(cx, window, take_id(1, Description));
        let across = |at: [gpui_kit::Bounds<Pixels>; 2]| at.map(|one| (one.left(), one.right()));
        assert_eq!(across(at(cx)), across(open));
    }

    /// The window's text is 12 px on 16 px lines, and so is the text of the field.
    #[gpui_kit::test]
    fn a_line_of_the_description_is_as_tall_as_the_text_of_the_window(cx: &mut TestAppContext) {
        let Copies { fixture, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        let height = |cx: &mut TestAppContext| bounds(cx, window, FIELD_ID).size.height;
        click(cx, window, take_id(1, Description));
        let one_line = height(cx);
        assert_eq!(one_line, INPUT);
        click(cx, window, take_id(0, Description));
        // "top", an empty line and "more".
        assert_eq!(height(cx) - one_line, TEXT_LINE_HEIGHT * 2.);
    }

    /// jj takes an author time itself, so the user has no choice to make.
    #[gpui_kit::test]
    fn an_author_with_other_times_is_the_same_author(cx: &mut TestAppContext) {
        let Copies { fixture, top, low, .. } = solvable();
        let _ = fixture.author_later(&top, 60);
        let _ = fixture.author_later(&low, 120);
        let started = start(cx, &fixture);
        let window = started.window;
        assert!(!shown(cx, window, value_id(Author)));
        assert!(is_enabled(cx, window, WRITE_ID));
    }

    #[gpui_kit::test]
    fn the_heading_follows_the_description_of_the_solution(cx: &mut TestAppContext) {
        let Copies { fixture, top, .. } = undescribed();
        let started = start(cx, &fixture);
        let window = started.window;
        let heading = |title: &str| format!("{} {title} 2 copies", &top.change_id[..SHORT]);
        // Without a choice, it is that of the first copy.
        assert_eq!(label(cx, window, change_id(0)), heading("top"));
        click(cx, window, take_id(1, Description));
        assert_eq!(label(cx, window, change_id(0)), heading("low"));
        click(cx, window, FIELD_ID);
        press(cx, window, &format!("{SECONDARY}-a"));
        press(cx, window, "backspace");
        // The user removed the text, which is no choice again.
        assert_eq!(label(cx, window, change_id(0)), heading("top"));
    }

    #[gpui_kit::test]
    fn a_proposal_leaves_each_value_that_it_does_not_give_open(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let left = fixture.commit_on(&[&base], "left\n", &[("g", G)]);
        let right = fixture.commit_on(&[&base], "right\n", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G)]);
        let copies: [Copied<'_>; 2] =
            [(&[&right], "low\n", &[("g", G_LAST)]), (&[&left], "top\n", &[("g", G_FIRST)])];
        let _ = fixture.diverge(&one, &copies);
        let started = start_review(cx, &fixture, ConvergeChoices::default(), &[], false);
        let window = started.window;
        assert_eq!(label(cx, window, NOTE_ID), "Choose the parents and the description");
        click(cx, window, take_id(0, Parents));
        assert_eq!(label(cx, window, NOTE_ID), "Choose the description");
    }

    /// ↓ to a copy brings it into view under a change with a long form.
    #[gpui_kit::test]
    fn a_selected_copy_scrolls_into_view(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", G)]);
        let parents = [&base];
        let texts: Vec<String> = (0..MANY).map(|copy| format!("{copy}\n")).collect();
        let files: Vec<_> = texts.iter().map(|text| [("g", text.as_bytes())]).collect();
        let copies: Vec<Copied<'_>> =
            files.iter().map(|files| (&parents[..], "one\n", &files[..])).collect();
        let _ = fixture.diverge(&one, &copies);
        let started = start(cx, &fixture);
        let window = started.window;
        for _ in 1..MANY {
            press(cx, window, "down");
        }
        assert!(is_selected(cx, window, copy_id(MANY - 1)));
        let row = bounds(cx, window, copy_id(MANY - 1));
        let files = bounds(cx, window, FILES_SUMMARY_ID);
        assert!(row.bottom() <= files.top(), "{row:?} over {files:?}");
        // The files keep a third of the window.
        let height = gpui_kit::px(720.);
        assert!(files.top() <= height * 2. / 3., "{files:?}");
    }

    /// The rows of the other changes keep their height when the list is longer than its space.
    #[gpui_kit::test]
    fn the_rows_of_many_changes_keep_their_height(cx: &mut TestAppContext) {
        let started = start(cx, &diverged(MANY));
        let heights: Vec<_> =
            (0..MANY).map(|n| bounds(cx, started.window, change_id(n)).size.height).collect();
        assert_eq!(heights, [ROW_HEIGHT; MANY]);
    }

    /// The bar of the list shows without a scroll: a click at its foot goes to the end.
    #[gpui_kit::test]
    fn a_list_longer_than_its_space_has_a_scrollbar(cx: &mut TestAppContext) {
        let started = start(cx, &diverged(MANY));
        // The window opens at the end of the list.
        for _ in 1..MANY {
            press(cx, started.window, "up");
        }
        press(cx, started.window, "enter");
        assert!(is_open(cx, started.window, 0));
        click_bar_foot(cx, started.window, LIST_ID);
        let list = bounds(cx, started.window, LIST_ID);
        let row = bounds(cx, started.window, change_id(MANY - 1));
        assert_eq!(row.bottom(), list.bottom() - LIST_INSET);
    }

    /// Without a bar, a click where its foot would be opens the row there.
    #[gpui_kit::test]
    fn a_list_that_fits_has_no_scrollbar(cx: &mut TestAppContext) {
        let started = start(cx, &diverged(2));
        click(cx, started.window, change_id(0));
        assert!(is_selected(cx, started.window, copy_id(0)));
        let closed = bounds(cx, started.window, change_id(1)).top();
        click_bar_foot(cx, started.window, LIST_ID);
        assert!(bounds(cx, started.window, change_id(1)).top() < closed, "the change opened");
    }

    /// A repository with `count` divergent changes of two copies each.
    fn diverged(count: usize) -> Fixture {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base\n", &[("g", G)]);
        let parents = [&base];
        for n in 0..count {
            let one = fixture.commit_on(&parents, &format!("change {n}\n"), &[("g", G)]);
            let copies: [Copied<'_>; 2] =
                [(&parents, "low\n", &[("g", G_LAST)]), (&parents, "top\n", &[("g", G_FIRST)])];
            let _ = fixture.diverge(&one, &copies);
        }
        fixture
    }
}
