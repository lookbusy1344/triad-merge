//! The window on the changes of a jj commit (spec §7.5.8): what it shows, and what its save writes.
//! `edit_tree` covers the window itself.

mod jj_repo {
    use std::path::PathBuf;

    use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
    use merge_app::tree_window::{self, COUNT_ID, INSTRUCTIONS_ID, TreeWindow, keep_id};
    use merge_app::window::pick_id;
    use merge_app::{ExitCode, WindowSettings};
    use merge_session::commit_select;
    use merge_session::invocation::SelectParts;
    use merge_session::repository::Discovery;
    use merge_view::rows::RowIx;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture};

    use crate::common::{self, click_and_wait as click, label, press_and_wait as press};

    const OLD: &[u8] = b"a\nb\nc\nd\ne\n";
    const NEW: &[u8] = b"a\nB\nc\nD\ne\n";
    /// The file without its first change, and without its second one.
    const SECOND: &str = "a\nb\nc\nD\ne\n";
    const FIRST: &str = "a\nB\nc\nd\ne\n";
    const NEW_FILE: usize = 1;
    const PARENT: usize = 0;
    /// The row of the first change of `a.txt`.
    const FIRST_ROW: RowIx = RowIx::new(1);
    const SHORT: usize = 8;

    struct Opened {
        window: AnyWindowHandle,
        view: Entity<TreeWindow>,
        finished: common::Finished,
        copies: PathBuf,
    }

    /// `low`, then `high` with two changes in `a.txt` and a new file `n.txt`, then `@`.
    fn line() -> (Fixture, Committed, Committed) {
        let fixture = Fixture::colocated();
        let low = fixture.commit("low\n", &[("a.txt", OLD)]);
        let high = fixture.commit_on(&[&low], "high\n", &[("a.txt", NEW), ("n.txt", b"n\n")]);
        fixture.check_out(&[&high]);
        fixture.check_out_to_disk();
        (fixture, low, high)
    }

    fn open(
        cx: &mut TestAppContext,
        fixture: &Fixture,
        from: &Committed,
        into: Option<&Committed>,
    ) -> Opened {
        let root = fixture.root().as_std_path();
        let discovery = Discovery::new(ConfigEnv::default());
        let into = into.map(|into| into.commit.clone());
        let select = SelectParts { from: from.commit.clone(), into, paths: Vec::new() };
        let listed = commit_select::open(root, &select, &discovery).expect("opens");
        let copies = listed.selection.tree.copies().expect("the copies").to_owned();
        let repo = discovery.find([root]);
        let settings = WindowSettings::default();
        let start = tree_window::parts_start(listed, &repo, settings, Vec::new());
        let finished = common::Finished::default();
        let (window, view) =
            common::open_rendered(cx, |cx| tree_window::start(start, finished.finish(), cx));
        cx.run_until_parked();
        Opened { window, view, finished, copies }
    }

    fn files(fixture: &Fixture, commit: &Committed) -> Vec<(String, String)> {
        fixture.tree_text(&fixture.latest(commit)).into_iter().collect()
    }

    fn named(files: &[(&str, &str)]) -> Vec<(String, String)> {
        files.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())).collect()
    }

    #[gpui_kit::test]
    fn the_window_names_the_commits(cx: &mut TestAppContext) {
        let (fixture, low, high) = line();
        let [from, to] = [&high, &low].map(|commit| commit.change_id[..SHORT].to_owned());
        let opened = open(cx, &fixture, &high, Some(&low));
        assert_eq!(label(cx, opened.window, COUNT_ID), "Move changes · 2 files");
        assert_eq!(
            label(cx, opened.window, INSTRUCTIONS_ID),
            format!("Kept changes move from {from} to {to}, and the others stay in {from}")
        );
        let titles = cx.read(|cx| {
            let page = opened.view.read(cx).page().read(cx);
            page.pane_titles().map(ToString::to_string).collect::<Vec<_>>()
        });
        assert_eq!(titles, ["Parent", &from]);
        let opened = open(cx, &fixture, &high, None);
        assert_eq!(label(cx, opened.window, COUNT_ID), "Restore changes · 2 files");
        assert_eq!(
            label(cx, opened.window, INSTRUCTIONS_ID),
            format!("Dropped changes are removed from {from}")
        );
    }

    /// Save also ends the window, because the commits have new content after it.
    #[gpui_kit::test]
    fn a_save_moves_what_is_kept_and_ends_the_window(cx: &mut TestAppContext) {
        let (fixture, low, high) = line();
        let opened = open(cx, &fixture, &high, Some(&low));
        let before = fixture.operation_count();
        click(cx, opened.window, pick_id(PARENT, FIRST_ROW));
        click(cx, opened.window, keep_id(NEW_FILE));
        press(cx, opened.window, "secondary-s");
        assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(files(&fixture, &low), named(&[("a.txt", SECOND)]));
        let all = named(&[("a.txt", "a\nB\nc\nD\ne\n"), ("n.txt", "n\n")]);
        assert_eq!(files(&fixture, &high), all);
        assert_eq!(fixture.operation_count(), before + 1);
        assert!(!opened.copies.exists());
    }

    #[gpui_kit::test]
    fn a_restore_removes_what_is_dropped(cx: &mut TestAppContext) {
        let (fixture, low, high) = line();
        let opened = open(cx, &fixture, &high, None);
        click(cx, opened.window, pick_id(PARENT, FIRST_ROW));
        press(cx, opened.window, "secondary-q");
        assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(files(&fixture, &high), named(&[("a.txt", SECOND), ("n.txt", "n\n")]));
        assert_eq!(files(&fixture, &low), named(&[("a.txt", "a\nb\nc\nd\ne\n")]));
    }

    #[gpui_kit::test]
    fn a_restore_removes_a_new_file_that_is_dropped(cx: &mut TestAppContext) {
        let (fixture, _, high) = line();
        let opened = open(cx, &fixture, &high, None);
        click(cx, opened.window, keep_id(NEW_FILE));
        press(cx, opened.window, "secondary-q");
        assert_eq!(opened.finished.codes(), [ExitCode::Resolved]);
        assert_eq!(files(&fixture, &high), named(&[("a.txt", "a\nB\nc\nD\ne\n")]));
    }

    #[gpui_kit::test]
    fn a_commit_that_changed_since_the_open_gets_no_write(cx: &mut TestAppContext) {
        let (fixture, low, high) = line();
        let opened = open(cx, &fixture, &high, Some(&low));
        fixture.amend(&high, &[("a.txt", FIRST.as_bytes())]);
        fixture.check_out_to_disk();
        let before = fixture.operation_ids();
        press(cx, opened.window, "secondary-s");
        let (_, reason) = cx.pending_prompt().expect("an alert");
        assert_eq!(
            reason,
            "writing the changes: the changes of the commit are different now; nothing is written"
        );
        assert_eq!(fixture.operation_ids(), before);
        assert_eq!(opened.finished.codes(), []);
    }

    #[gpui_kit::test]
    fn a_close_without_a_choice_writes_nothing(cx: &mut TestAppContext) {
        let (fixture, low, high) = line();
        let opened = open(cx, &fixture, &high, Some(&low));
        let before = fixture.operation_ids();
        press(cx, opened.window, "secondary-w");
        assert!(!cx.has_pending_prompt());
        assert_eq!(opened.finished.codes(), [ExitCode::Cancelled]);
        assert_eq!(fixture.operation_ids(), before);
    }
}
