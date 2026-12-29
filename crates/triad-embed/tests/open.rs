//! Requests in a host application.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, TestAppContext};
use merge_core::diff2::Side;
use tempfile::TempDir;
use triad_embed::{End, LocalOffset, OpenError, Options, Outcome, Request, gpui_kit};

/// The options of a test: the default settings, and no watch of files.
fn options() -> Options {
    Options {
        settings_file: None,
        language: None,
        time_offset: LocalOffset::UTC,
        watch_files: false,
    }
}

fn host(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        triad_embed::init(options(), cx);
    });
}

/// The ends that one request gives.
#[derive(Clone, Default)]
struct Ends(Rc<RefCell<Vec<End>>>);

impl Ends {
    fn outcomes(&self) -> Vec<Outcome> {
        self.0.borrow().iter().map(|end| end.outcome).collect()
    }
}

type Opened = Result<Option<AnyWindowHandle>, OpenError>;

fn open(cx: &mut TestAppContext, request: Request) -> (Opened, Ends) {
    let ends = Ends::default();
    let record = ends.clone();
    let opening = cx
        .update(|cx| triad_embed::open(request, move |end, _| record.0.borrow_mut().push(end), cx));
    let opened = cx.foreground_executor().block_test(opening);
    cx.run_until_parked();
    (opened, ends)
}

fn window(opened: Opened) -> AnyWindowHandle {
    opened.expect("the request opens").expect("a window opens")
}

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        })
        .expect("the window is open");
    cx.run_until_parked();
}

/// Files of a merge whose result is `A b C`, a line each.
fn files() -> TempDir {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for (name, text) in [("base", "a\nb\nc\n"), ("left", "A\nb\nc\n"), ("right", "a\nb\nC\n")] {
        std::fs::write(dir.path().join(name), text).expect("the input is written");
    }
    dir
}

fn merge(dir: &Path) -> Request {
    let [base, left, right, output] =
        ["base", "left", "right", "output"].map(|name| dir.join(name));
    Request::merge(base, left, right, output)
}

#[gpui_kit::test]
fn an_open_before_init_is_an_error(cx: &mut TestAppContext) {
    let dir = files();
    let (opened, ends) = open(cx, merge(dir.path()));
    assert!(matches!(opened, Err(OpenError::NotInitialised)), "{opened:?}");
    assert_eq!(ends.outcomes(), []);
}

#[gpui_kit::test]
fn windows_open_together_end_apart(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (merged, merge_ends) = open(cx, merge(dir.path()));
    let [left, right] = ["left", "right"].map(|name| dir.path().join(name));
    let (diffed, diff_ends) = open(cx, Request::diff(left, right));
    let (merged, diffed) = (window(merged), window(diffed));
    assert_eq!(cx.windows().len(), 2);

    press(cx, merged, "secondary-q");
    assert_eq!((merge_ends.outcomes(), diff_ends.outcomes()), (vec![Outcome::Done], vec![]));
    assert_eq!(std::fs::read(dir.path().join("output")).expect("written"), b"A\nb\nC\n");
    assert_eq!(cx.windows(), [diffed]);

    press(cx, diffed, "secondary-w");
    assert_eq!(merge_ends.outcomes(), [Outcome::Done]);
    // Spec §6.1: a diff window exits with 0.
    assert_eq!(diff_ends.outcomes(), [Outcome::Done]);
    assert_eq!(cx.windows(), []);
}

#[gpui_kit::test]
fn a_cancelled_merge_writes_nothing(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (opened, ends) = open(cx, merge(dir.path()));
    press(cx, window(opened), "secondary-w");
    assert_eq!(ends.outcomes(), [Outcome::Cancelled]);
    assert!(!dir.path().join("output").exists());
}

/// Two directories whose file `a` differs.
fn directories() -> TempDir {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for side in ["left", "right"] {
        std::fs::create_dir(dir.path().join(side)).expect("the directory is made");
        std::fs::write(dir.path().join(side).join("a"), side).expect("the file is written");
    }
    dir
}

fn diff(dir: &Path) -> Request {
    Request::diff(dir.join("left"), dir.join("right"))
}

/// Click each side of the diff `window`, type `x` there, and save.
fn type_and_save(cx: &mut TestAppContext, window: AnyWindowHandle) {
    for side in [Side::Left, Side::Right] {
        window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click(merge_app::diff_window::pane_id(side), cx);
                window.input("x", cx);
            })
            .expect("the window is open");
        cx.run_until_parked();
    }
    press(cx, window, "secondary-s");
}

/// Open the first file of the list that `request` opens, and give the window of the file.
fn open_first(cx: &mut TestAppContext, request: Request) -> AnyWindowHandle {
    let (opened, _) = open(cx, request);
    let list = window(opened);
    let before = cx.windows();
    press(cx, list, "down");
    press(cx, list, "enter");
    cx.windows().into_iter().find(|open| !before.contains(open)).expect("the window of the file")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("the file reads")
}

#[gpui_kit::test]
fn a_read_only_diff_of_two_files_writes_neither(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let [left, right] = ["left", "right"].map(|name| dir.path().join(name));
    let request = Request::diff(&left, &right);
    let (opened, ends) = open(cx, request.clone().read_only());
    let shown = window(opened);
    type_and_save(cx, shown);
    assert_eq!([read(&left), read(&right)], ["A\nb\nc\n", "a\nb\nC\n"]);
    press(cx, shown, "secondary-w");
    assert!(!cx.has_pending_prompt(), "nothing is unsaved");
    assert_eq!(ends.outcomes(), [Outcome::Done]);

    let (opened, _) = open(cx, request);
    type_and_save(cx, window(opened));
    assert_ne!(read(&left), "A\nb\nc\n", "without the option, the same keys write");
}

#[gpui_kit::test]
fn a_read_only_diff_of_two_directories_writes_no_file(cx: &mut TestAppContext) {
    host(cx);
    let dir = directories();
    let file = open_first(cx, diff(dir.path()).read_only());
    type_and_save(cx, file);
    let sides = ["left", "right"].map(|side| read(&dir.path().join(side).join("a")));
    assert_eq!(sides, ["left", "right"]);
}

#[gpui_kit::test]
fn a_read_only_merge_does_not_open(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (opened, ends) = open(cx, merge(dir.path()).read_only());
    assert!(matches!(opened, Err(OpenError::NotReadOnly)), "{opened:?}");
    assert_eq!(ends.outcomes(), []);
    assert_eq!(cx.windows(), []);
}

#[gpui_kit::test]
fn a_request_outside_a_repository_is_an_error(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (opened, ends) = open(cx, Request::split(dir.path(), None));
    assert!(matches!(opened, Err(OpenError::Request(_))), "{opened:?}");
    assert_eq!(ends.outcomes(), []);
    assert_eq!(cx.windows(), []);
}

/// Tests that build jj repositories, which the `quick` profile leaves out.
mod jj_repo {
    use vcs_jj::testing::Fixture;

    use super::*;

    /// A repository whose `@` is empty, over a commit that adds `a.txt`.
    fn one_commit() -> Fixture {
        let fixture = Fixture::new();
        fixture.commit("first", &[("a.txt", b"a\n")]);
        fixture.check_out_to_disk();
        fixture
    }

    #[gpui_kit::test]
    fn a_split_opens_on_the_commit_of_the_request(cx: &mut TestAppContext) {
        host(cx);
        let fixture = one_commit();
        let (opened, ends) =
            open(cx, Request::split(fixture.root().as_std_path(), Some("@-".to_owned())));
        press(cx, window(opened), "secondary-w");
        assert_eq!(ends.outcomes(), [Outcome::Done]);
        assert_eq!(cx.windows(), []);
    }

    #[gpui_kit::test]
    fn a_split_without_changes_ends_without_a_window(cx: &mut TestAppContext) {
        host(cx);
        let fixture = one_commit();
        let (opened, ends) = open(cx, Request::split(fixture.root().as_std_path(), None));
        assert!(matches!(opened, Ok(None)), "{opened:?}");
        assert_eq!(ends.outcomes(), [Outcome::Done]);
    }

    /// [`one_commit`] with `a.txt` edited on disk.
    fn edited() -> Fixture {
        let fixture = one_commit();
        fixture.write("a.txt", b"b\n");
        fixture
    }

    #[gpui_kit::test]
    fn a_read_only_diff_of_a_working_copy_file_does_not_write_it(cx: &mut TestAppContext) {
        host(cx);
        let fixture = edited();
        let (root, file) = (fixture.root().as_std_path(), fixture.root().join("a.txt"));
        let request = Request::diff_file(root, "a.txt", None);
        let (opened, _) = open(cx, request.clone().read_only());
        type_and_save(cx, window(opened));
        assert_eq!(read(file.as_std_path()), "b\n");

        let (opened, _) = open(cx, request);
        type_and_save(cx, window(opened));
        assert_ne!(read(file.as_std_path()), "b\n", "without the option, the same keys write");
    }

    #[gpui_kit::test]
    fn a_read_only_list_of_changes_opens_files_that_it_does_not_write(cx: &mut TestAppContext) {
        host(cx);
        let fixture = edited();
        let file = fixture.root().join("a.txt");
        let request = Request::changes(fixture.root().as_std_path(), None);
        let shown = open_first(cx, request.clone().read_only());
        type_and_save(cx, shown);
        assert_eq!(read(file.as_std_path()), "b\n");

        let shown = open_first(cx, request);
        type_and_save(cx, shown);
        assert_ne!(read(file.as_std_path()), "b\n", "without the option, the same keys write");
    }

    /// A conflict in `a.txt` of the working copy, with its markers on disk.
    /// The second value is the commit that both sides change.
    fn conflicted() -> (Fixture, String) {
        let fixture = Fixture::new();
        let [base, _, _] = fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        (fixture, base.commit)
    }

    /// Without the option, a conflict opens in the merge window, which resolves it.
    #[gpui_kit::test]
    fn a_read_only_diff_of_a_conflict_offers_no_merge(cx: &mut TestAppContext) {
        host(cx);
        let (fixture, base) = conflicted();
        let root = fixture.root().as_std_path();
        let file = root.join("a.txt");
        let markers = read(&file);
        let (opened, _) = open(cx, Request::diff_file(root, "a.txt", None).read_only());
        for shown in
            [window(opened), open_first(cx, Request::changes(root, Some(base)).read_only())]
        {
            let resolve = shown
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    window.try_find(merge_app::diff_window::RESOLVE_ID).is_some()
                })
                .expect("the window is open");
            assert!(!resolve);
            type_and_save(cx, shown);
            assert_eq!(read(&file), markers);
            shown.update(cx, |_, window, _| window.remove_window()).expect("the window is open");
            cx.run_until_parked();
        }
    }
}
