//! Headless tests of a save into a jj commit from the merge window: the save asks first when
//! it changes the conflicts of a descendant (spec §7.5.1).

mod jj {
    use std::path::Path;

    use crate::common::{self, act};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AnyWindowHandle, TestAppContext};
    use merge_app::{ExitCode, WindowSettings};
    use merge_core::document::MergeOptions;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture, Held};

    const SAVE: &str = "Save";
    const KEEP_EDITING: &str = "Keep Editing";
    const SAVE_WITH_CONFLICTS: &str = "Save with Conflicts";
    const TWO_CHANGED: &str = "Saving changes the conflicts of 2 descendants.";

    /// `merge` of `left` and `right` conflicts in `a.txt`; `child` adds `b.txt`; the working
    /// copy sits on `child`, on disk, and inherits the conflict with it.
    fn stacked() -> (Fixture, Committed, Committed) {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n")]);
        let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n")]);
        let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
        let child = fixture.commit_merged(&[&merge], "child", &[("b.txt", b"b\n")]);
        fixture.check_out(&[&child]);
        fixture.check_out_to_disk();
        (fixture, merge, child)
    }

    /// The merge window on `a.txt` in `commit`, as `resolve -r` opens it.
    fn open_in(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        commit: &Committed,
    ) -> (AnyWindowHandle, gpui_kit::Entity<merge_app::MergeWindow>, common::Finished) {
        let opened = merge_session::resolve::load_at_commit(
            fixture.root().as_std_path(),
            &commit.commit,
            Path::new("a.txt"),
            &merge_session::repository::Discovery::new(ConfigEnv::default()),
        )
        .expect("it loads")
        .open(MergeOptions::default())
        .expect("labels fit");
        let settings = WindowSettings {
            destination: Some(opened.destination),
            repo: opened.repo,
            ..WindowSettings::default()
        };
        common::open_with(cx, opened.doc, &settings)
    }

    /// The merge window on `a.txt` in `commit`, with its settings as `resolve -r` and the
    /// stack window build them, journalled in `journal`.
    fn open_journalled(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        commit: &Committed,
        journal: &Path,
    ) -> (AnyWindowHandle, gpui_kit::Entity<merge_app::MergeWindow>) {
        let root = fixture.root().as_std_path();
        let opened = merge_session::resolve::load_at_commit(
            root,
            &commit.commit,
            Path::new("a.txt"),
            &merge_session::repository::Discovery::new(ConfigEnv::default()),
        )
        .expect("it loads")
        .open(MergeOptions::default())
        .expect("labels fit");
        let base =
            WindowSettings { journal_dir: Some(journal.to_owned()), ..WindowSettings::default() };
        let repo = merge_session::repository::RunRepository::find([root]);
        let (doc, settings) = merge_app::resolve_queue::window_settings(opened, root, repo, base);
        let (window, view, _) = common::open_with(cx, doc, &settings);
        cx.run_until_parked();
        (window, view)
    }

    fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
        act(cx, window, |window, cx| window.press(key, cx));
        cx.run_until_parked();
    }

    /// Take the left side of the one conflict.
    fn pick_left(cx: &mut TestAppContext, window: AnyWindowHandle) {
        press(cx, window, "secondary-alt-down");
        press(cx, window, "secondary-1");
    }

    fn short(id: &str) -> &str {
        const SHORT: usize = 8;
        &id[..SHORT]
    }

    #[gpui_kit::test]
    fn a_save_that_changes_descendants_asks_and_names_them(cx: &mut TestAppContext) {
        let (fixture, merge, child) = stacked();
        let wc = fixture.working_copy_commit();
        let (window, _view, finished) = open_in(cx, &fixture, &merge);
        pick_left(cx, window);
        press(cx, window, "secondary-q");
        let (message, detail) = cx.pending_prompt().expect("the descendants' question");
        assert_eq!(message, TWO_CHANGED);
        assert_eq!(
            detail,
            format!(
                "{}: a.txt -> none\n{}: a.txt -> none",
                short(&child.change_id),
                short(&wc.change_id)
            )
        );
        assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::Conflict);
        cx.simulate_prompt_answer(SAVE);
        cx.run_until_parked();
        assert_eq!(finished.codes(), [ExitCode::Resolved]);
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            Held::File(b"left\n".to_vec())
        );
    }

    #[gpui_kit::test]
    fn commands_during_a_save_preview_cannot_change_the_saved_result(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let (window, view, finished) = open_in(cx, &fixture, &merge);
        pick_left(cx, window);
        act(cx, window, |window, cx| {
            window.press("secondary-q", cx);
            window.press("secondary-2", cx);
        });
        assert_eq!(common::texts(cx, &view), ("left\n".to_owned(), "left\n".to_owned()));
        cx.run_until_parked();
        assert_eq!(cx.pending_prompt().expect("descendant confirmation").0, TWO_CHANGED);
        cx.simulate_prompt_answer(SAVE);
        cx.run_until_parked();
        assert_eq!(finished.codes(), [ExitCode::Resolved]);
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            Held::File(b"left\n".to_vec())
        );
    }

    #[gpui_kit::test]
    fn undo_and_typing_after_a_render_during_preview_leave_the_result_locked(
        cx: &mut TestAppContext,
    ) {
        let (fixture, merge, _) = stacked();
        let (window, view, finished) = open_in(cx, &fixture, &merge);
        pick_left(cx, window);
        act(cx, window, |window, cx| {
            window.click(merge_app::window::RESULT_ID, cx);
            window.press("secondary-q", cx);
            window.press("secondary-z", cx);
            window.render_frame(cx);
            window.input("x", cx);
        });
        assert_eq!(common::texts(cx, &view), ("left\n".to_owned(), "left\n".to_owned()));
        cx.run_until_parked();
        assert_eq!(cx.pending_prompt().expect("descendant confirmation").0, TWO_CHANGED);
        cx.simulate_prompt_answer(SAVE);
        cx.run_until_parked();
        assert_eq!(finished.codes(), [ExitCode::Resolved]);
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            Held::File(b"left\n".to_vec())
        );
    }

    #[gpui_kit::test]
    fn closing_during_a_save_preview_waits_for_the_save(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let (window, _view, finished) = open_in(cx, &fixture, &merge);
        pick_left(cx, window);
        act(cx, window, |window, cx| {
            window.press("secondary-q", cx);
            window.press("secondary-w", cx);
        });
        assert!(!cx.has_pending_prompt(), "close waits for the preview");
        cx.run_until_parked();
        assert_eq!(cx.pending_prompt().expect("descendant confirmation").0, TWO_CHANGED);
        cx.simulate_prompt_answer(KEEP_EDITING);
        cx.run_until_parked();
        assert_eq!(finished.codes(), []);
        press(cx, window, "secondary-z");
        pick_left(cx, window);
        press(cx, window, "secondary-q");
        cx.simulate_prompt_answer(SAVE);
        cx.run_until_parked();
        assert_eq!(finished.codes(), [ExitCode::Resolved]);
    }

    #[gpui_kit::test]
    fn keep_editing_writes_nothing_and_keeps_the_window(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let operations = fixture.operation_count();
        let (window, _view, finished) = open_in(cx, &fixture, &merge);
        pick_left(cx, window);
        press(cx, window, "secondary-q");
        cx.simulate_prompt_answer(KEEP_EDITING);
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(finished.codes(), []);
        assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::Conflict);
        assert_eq!(fixture.operation_count(), operations);
        // The result is unlocked: a second save asks again.
        press(cx, window, "secondary-q");
        let (message, _) = cx.pending_prompt().expect("the question again");
        assert_eq!(message, TWO_CHANGED);
    }

    #[gpui_kit::test]
    fn a_save_that_rebases_descendants_with_the_same_conflicts_does_not_ask(
        cx: &mut TestAppContext,
    ) {
        // `child` merges `merge` with a third branch, so a.txt stays conflicted there with
        // either resolution of `merge`.
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n")]);
        let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n")]);
        let other = fixture.commit_on(&[&base], "other", &[("a.txt", b"other\n")]);
        let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
        let child = fixture.commit_merged(&[&merge, &other], "child", &[]);
        fixture.check_out(&[&child]);
        fixture.check_out_to_disk();
        let (window, _view, finished) = open_in(cx, &fixture, &merge);
        pick_left(cx, window);
        press(cx, window, "secondary-q");
        assert!(!cx.has_pending_prompt());
        assert_eq!(finished.codes(), [ExitCode::Resolved]);
        assert_eq!(fixture.held_in(&fixture.latest(&child), "a.txt"), Held::Conflict);
    }

    #[gpui_kit::test]
    fn a_save_that_changes_no_descendant_writes_without_asking(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let (window, _view, finished) = open_in(cx, &fixture, &merge);
        press(cx, window, "secondary-q");
        // The markers read back as the conflict the commit holds: nothing rebases.
        let (message, _) = cx.pending_prompt().expect("the unresolved question");
        assert_eq!(message, "Save with unresolved conflicts?");
        cx.simulate_prompt_answer(SAVE_WITH_CONFLICTS);
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(finished.codes(), [ExitCode::Conflicts]);
    }

    #[gpui_kit::test]
    fn a_merge_in_a_commit_restores_after_a_crash(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let journal = tempfile::tempdir().expect("tempdir");
        let (window, view) = open_journalled(cx, &fixture, &merge, journal.path());
        pick_left(cx, window);
        cx.executor().advance_clock(merge_app::window::JOURNAL_DEBOUNCE);
        cx.run_until_parked();
        let picked = cx.read(|cx| view.read(cx).document().text());
        assert_eq!(picked, "left\n");
        // The first window never finishes: a crash. The run after it loads the same conflict.
        crate::common::crash(cx, window, view);
        let (_, after) = open_journalled(cx, &fixture, &merge, journal.path());
        assert!(cx.has_pending_prompt(), "a restore is offered");
        cx.simulate_prompt_answer("Restore");
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| after.read(cx).document().text()), picked);
    }

    #[gpui_kit::test]
    fn a_merge_in_a_commit_is_named_by_its_path_and_saves_into_the_commit(cx: &mut TestAppContext) {
        let (fixture, merge, _) = stacked();
        let journal = tempfile::tempdir().expect("tempdir");
        let (window, view) = open_journalled(cx, &fixture, &merge, journal.path());
        let (title, output) = cx.read(|cx| {
            let view = view.read(cx);
            (view.result_title().to_string(), view.output().map(Path::to_path_buf))
        });
        assert_eq!(title, "a.txt");
        assert_eq!(output, None, "a commit's conflict has no file");
        pick_left(cx, window);
        press(cx, window, "secondary-s");
        let (message, _) = cx.pending_prompt().expect("the descendants' question");
        assert_eq!(message, TWO_CHANGED);
        cx.simulate_prompt_answer(SAVE);
        cx.run_until_parked();
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            Held::File(b"left\n".to_vec())
        );
    }

    /// A save whose checkout fails leaves the working copy stale. The tests make a folder
    /// read-only, which needs unix permissions.
    #[cfg(unix)]
    mod stale_working_copy {
        use gpui_kit::test::TestWindowExt;
        use gpui_kit::{AnyWindowHandle, TestAppContext};
        use merge_app::ExitCode;
        use vcs_jj::config::ConfigEnv;
        use vcs_jj::testing::{Fixture, Held};

        use super::{SAVE, open_in, pick_left, press, stacked};
        use crate::common::{self, act};

        const STALE: &str = "Saved, but the working copy is stale";
        const CANNOT_UPDATE: &str = "Cannot update the working copy";
        const UPDATE: &str = "Update Working Copy";
        const NOT_NOW: &str = "Not Now";

        /// Make `fixture`'s root read-only, so a checkout fails, or writable again.
        fn read_only(fixture: &Fixture, read_only: bool) {
            use std::os::unix::fs::PermissionsExt as _;
            const READ_ONLY_DIR: u32 = 0o555;
            const WRITABLE_DIR: u32 = 0o755;
            let mode = if read_only { READ_ONLY_DIR } else { WRITABLE_DIR };
            std::fs::set_permissions(fixture.root(), std::fs::Permissions::from_mode(mode))
                .expect("chmod");
        }

        /// Pick left and Save & Exit with the root read-only: the save goes into the commit, and
        /// the checkout after it fails.
        fn save_and_exit_stale(
            cx: &mut TestAppContext,
            fixture: &Fixture,
            window: AnyWindowHandle,
        ) {
            pick_left(cx, window);
            read_only(fixture, true);
            press(cx, window, "secondary-q");
            cx.simulate_prompt_answer(SAVE);
            cx.run_until_parked();
            read_only(fixture, false);
        }

        #[gpui_kit::test]
        fn a_stale_working_copy_after_save_and_exit_updates_then_exits(cx: &mut TestAppContext) {
            let (fixture, merge, _) = stacked();
            let (window, _view, finished) = open_in(cx, &fixture, &merge);
            save_and_exit_stale(cx, &fixture, window);
            let (message, detail) = cx.pending_prompt().expect("the stale working copy's alert");
            assert_eq!(message, STALE);
            assert_eq!(
                detail,
                "jj could not update the files on disk after the save. Fix the cause, such as a \
                 read-only folder, then update the working copy."
            );
            assert_eq!(finished.codes(), [], "the window waits for the answer");
            assert_eq!(
                fixture.held_in(&fixture.latest(&merge), "a.txt"),
                Held::File(b"left\n".to_vec())
            );
            cx.simulate_prompt_answer(UPDATE);
            cx.run_until_parked();
            assert!(!cx.has_pending_prompt());
            assert_eq!(finished.codes(), [ExitCode::Resolved]);
            // The working copy sits on a descendant, which inherits the resolution.
            assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("a.txt"), b"left\n");
        }

        #[gpui_kit::test]
        fn the_result_stays_locked_until_the_update_ends(cx: &mut TestAppContext) {
            let (fixture, merge, _) = stacked();
            let (window, view, finished) = open_in(cx, &fixture, &merge);
            save_and_exit_stale(cx, &fixture, window);
            let try_to_edit = |cx: &mut TestAppContext| {
                act(cx, window, |window, cx| {
                    window.click(merge_app::window::RESULT_ID, cx);
                    window.press("secondary-2", cx);
                    window.render_frame(cx);
                    window.input("x", cx);
                });
            };
            try_to_edit(cx);
            assert_eq!(common::texts(cx, &view), ("left\n".to_owned(), "left\n".to_owned()));
            cx.simulate_prompt_answer(UPDATE);
            try_to_edit(cx);
            assert_eq!(common::texts(cx, &view), ("left\n".to_owned(), "left\n".to_owned()));
            cx.run_until_parked();
            assert_eq!(finished.codes(), [ExitCode::Resolved]);
        }

        #[gpui_kit::test]
        fn an_update_that_fails_again_says_why_and_offers_another(cx: &mut TestAppContext) {
            let (fixture, merge, _) = stacked();
            let (window, _view, finished) = open_in(cx, &fixture, &merge);
            save_and_exit_stale(cx, &fixture, window);
            read_only(&fixture, true);
            cx.simulate_prompt_answer(UPDATE);
            cx.run_until_parked();
            read_only(&fixture, false);
            let (message, _) = cx.pending_prompt().expect("the failed update's alert");
            assert_eq!(message, CANNOT_UPDATE);
            assert_eq!(finished.codes(), []);
            cx.simulate_prompt_answer(UPDATE);
            cx.run_until_parked();
            assert_eq!(finished.codes(), [ExitCode::Resolved]);
            assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("a.txt"), b"left\n");
        }

        #[gpui_kit::test]
        fn not_now_keeps_the_window_open_and_the_working_copy_stale(cx: &mut TestAppContext) {
            let (fixture, merge, _) = stacked();
            let (window, view, finished) = open_in(cx, &fixture, &merge);
            save_and_exit_stale(cx, &fixture, window);
            cx.simulate_prompt_answer(NOT_NOW);
            cx.run_until_parked();
            assert!(!cx.has_pending_prompt());
            assert_eq!(finished.codes(), []);
            let error =
                vcs::Repository::snapshot(&mut fixture.open().with_config(ConfigEnv::default()))
                    .expect_err("still stale");
            assert!(matches!(error, vcs::VcsError::StaleWorkspace(_)), "{error:?}");
            // The merge takes commands again.
            press(cx, window, "secondary-2");
            assert_eq!(common::texts(cx, &view).1, "left\na\n");
            // Discard ends with the save's code: the commit holds the resolution.
            press(cx, window, "secondary-w");
            cx.simulate_prompt_answer("Discard");
            cx.run_until_parked();
            assert_eq!(finished.codes(), [ExitCode::Resolved]);
        }
    }
}
