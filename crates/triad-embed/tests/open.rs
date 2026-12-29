//! Requests in a host application.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, App, TestAppContext, Window};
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

/// The ends that one request gives, each with the number of windows open at that time.
#[derive(Clone, Default)]
struct Ends(Rc<RefCell<Vec<(End, usize)>>>);

impl Ends {
    fn outcomes(&self) -> Vec<Outcome> {
        self.0.borrow().iter().map(|(end, _)| end.outcome).collect()
    }

    fn windows(&self) -> Vec<usize> {
        self.0.borrow().iter().map(|&(_, windows)| windows).collect()
    }

    fn problems(&self) -> Vec<String> {
        self.0.borrow().iter().flat_map(|(end, _)| end.problems.clone()).collect()
    }
}

type Opened = Result<Option<AnyWindowHandle>, OpenError>;

fn open(cx: &mut TestAppContext, request: Request) -> (Opened, Ends) {
    let ends = Ends::default();
    let record = ends.clone();
    let on_end = move |end, cx: &mut App| record.0.borrow_mut().push((end, cx.windows().len()));
    let opening = cx.update(|cx| triad_embed::open(request, on_end, cx));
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

fn remove(cx: &mut TestAppContext, window: AnyWindowHandle) {
    window.update(cx, |_, window, _| window.remove_window()).expect("the window is open");
}

#[gpui_kit::test]
fn a_window_that_the_host_removes_ends_its_request(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (opened, ends) = open(cx, merge(dir.path()));
    remove(cx, window(opened));
    cx.run_until_parked();
    assert_eq!(ends.outcomes(), [Outcome::Cancelled]);
    assert_eq!(cx.windows(), []);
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

#[gpui_kit::test]
fn the_window_of_a_file_closes_with_the_list_that_the_host_removes(cx: &mut TestAppContext) {
    host(cx);
    let dir = directories();
    let (opened, _) = open(cx, diff(dir.path()));
    let list = window(opened);
    press(cx, list, "down");
    press(cx, list, "enter");
    assert_eq!(cx.windows().len(), 2, "the list and the file");
    remove(cx, list);
    cx.run_until_parked();
    assert_eq!(cx.windows(), []);
}

#[gpui_kit::test]
fn the_end_comes_after_the_windows_that_a_removed_list_opened_close(cx: &mut TestAppContext) {
    host(cx);
    let dir = directories();
    let left_open = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&left_open);
    let opening = cx.update(|cx| {
        let on_end = move |_, cx: &mut gpui_kit::App| record.borrow_mut().push(cx.windows().len());
        triad_embed::open(diff(dir.path()), on_end, cx)
    });
    let list = window(cx.foreground_executor().block_test(opening));
    cx.run_until_parked();
    press(cx, list, "down");
    press(cx, list, "enter");
    remove(cx, list);
    cx.run_until_parked();
    assert_eq!(left_open.borrow().as_slice(), [0]);
}

/// Open a list, open its file, and remove the list after `steps` steps of the executor. Gives
/// the ends of the request, and whether the file was still on its way. The view of the list
/// lives on, as when the host or a task holds it.
fn remove_during_open(cx: &mut TestAppContext, dir: &Path, steps: usize) -> (Ends, bool) {
    let (opened, ends) = open(cx, diff(dir));
    let list = window(opened);
    press(cx, list, "down");
    let (late, ended) = (Rc::new(Cell::new(0)), ends.clone());
    let count = Rc::clone(&late);
    // A window that opens after the end closes in the same step, so only its close shows it.
    let _watch = cx.update(|cx| {
        cx.on_window_closed(move |_, _| {
            count.set(count.get() + ended.outcomes().len());
        })
    });
    let _held = list
        .update(cx, |view, window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
            view
        })
        .expect("the list is open");
    let opening = (0..steps).all(|_| cx.executor().tick());
    remove(cx, list);
    cx.run_until_parked();
    assert_eq!(late.get(), 0, "windows that close after the end, after {steps} steps");
    (ends, opening)
}

#[gpui_kit::test]
fn a_list_removed_at_any_step_of_the_open_of_a_file_ends_after_all_windows(
    cx: &mut TestAppContext,
) {
    host(cx);
    let dir = directories();
    for steps in 0.. {
        let (ends, opening) = remove_during_open(cx, dir.path(), steps);
        assert_eq!(ends.outcomes(), [Outcome::Cancelled], "after {steps} steps");
        assert_eq!(ends.windows(), [0], "after {steps} steps");
        assert_eq!(cx.windows(), [], "after {steps} steps");
        if !opening {
            break;
        }
    }
}

/// The window of the file that `list` opens for its selected row.
fn enter(cx: &mut TestAppContext, list: AnyWindowHandle) -> AnyWindowHandle {
    press(cx, list, "enter");
    cx.windows().into_iter().find(|&open| open != list).expect("the window of the file")
}

#[gpui_kit::test]
fn a_list_stays_usable_after_the_host_removes_its_file(cx: &mut TestAppContext) {
    host(cx);
    let dir = directories();
    let (opened, ends) = open(cx, diff(dir.path()));
    let list = window(opened);
    press(cx, list, "down");
    let file = enter(cx, list);
    remove(cx, file);
    cx.run_until_parked();
    assert_eq!(cx.windows(), [list]);
    assert_eq!(ends.outcomes(), []);

    let file = enter(cx, list);
    remove(cx, file);
    cx.run_until_parked();
    assert!(close(cx, list));
    assert_eq!(ends.outcomes(), [Outcome::Done]);
    assert_eq!(cx.windows(), []);
}

#[gpui_kit::test]
fn a_list_stays_usable_after_a_removal_at_any_step_of_the_open_of_a_file(cx: &mut TestAppContext) {
    host(cx);
    let dir = directories();
    let (opened, ends) = open(cx, diff(dir.path()));
    let list = window(opened);
    press(cx, list, "down");
    list.update(cx, |_, window, cx| {
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .expect("the list is open");
    // The window of the file is new, and the list does not know it yet.
    let file = loop {
        if let Some(file) = cx.windows().into_iter().find(|&open| open != list) {
            break file;
        }
        assert!(cx.executor().tick(), "the file opens");
    };
    remove(cx, file);
    cx.run_until_parked();
    assert_eq!(cx.windows(), [list]);
    enter(cx, list);
    assert_eq!(cx.windows().len(), 2);
    assert_eq!(ends.outcomes(), []);
}

/// The text of the alert that waits for an answer.
fn alert(cx: &TestAppContext) -> String {
    cx.pending_prompt().expect("an alert waits").1
}

#[gpui_kit::test]
fn a_merge_removed_during_the_alert_of_a_failed_save_tells_why_it_failed(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (opened, ends) = open(cx, merge(dir.path()));
    let merge = window(opened);
    std::fs::create_dir(dir.path().join("output")).expect("a directory in place of the output");
    press(cx, merge, "secondary-s");
    let reason = alert(cx);
    remove(cx, merge);
    cx.run_until_parked();
    assert_eq!(ends.outcomes(), [Outcome::Cancelled]);
    assert_eq!(ends.problems(), [reason]);
}

#[gpui_kit::test]
fn a_file_of_a_list_removed_during_the_alert_of_a_failed_save_tells_why_it_failed(
    cx: &mut TestAppContext,
) {
    host(cx);
    let dir = directories();
    let (opened, ends) = open(cx, diff(dir.path()));
    let list = window(opened);
    press(cx, list, "down");
    let file = enter(cx, list);
    std::fs::remove_dir_all(dir.path().join("right")).expect("the directory goes");
    file.update(cx, |_, window, cx| {
        window.render_frame(cx);
        window.click(merge_app::diff_window::pane_id(Side::Right), cx);
        window.input("x", cx);
    })
    .expect("the window is open");
    press(cx, file, "secondary-s");
    let reason = alert(cx);
    remove(cx, list);
    cx.run_until_parked();
    assert_eq!(ends.outcomes(), [Outcome::Cancelled]);
    assert_eq!(ends.problems(), [reason]);
}

/// Open `request`, edit it with `edit`, start a write with `save`, and remove the window after `steps` steps
/// of the executor, while the view lives on. Gives the end, what `read` gives in the callback
/// and after all work, and whether the save still ran at the removal.
fn remove_during_save<T: 'static>(
    cx: &mut TestAppContext,
    request: Request,
    edit: impl FnOnce(&mut TestAppContext, AnyWindowHandle),
    save: impl FnOnce(&mut Window, &mut App),
    steps: usize,
    read: impl Fn() -> T + Clone + 'static,
) -> (End, [T; 2], bool) {
    let at_end = Rc::new(RefCell::new(Vec::new()));
    let (record, reads) = (Rc::clone(&at_end), read.clone());
    let on_end = move |end, _: &mut App| record.borrow_mut().push((end, reads()));
    let opening = cx.update(|cx| triad_embed::open(request, on_end, cx));
    let window = window(cx.foreground_executor().block_test(opening));
    cx.run_until_parked();
    edit(cx, window);
    let _held = window
        .update(cx, |view, window, cx| {
            window.render_frame(cx);
            save(window, cx);
            view
        })
        .expect("the window is open");
    let working = (0..steps).all(|_| cx.executor().tick());
    // A window can close itself after its write.
    let removed = window.update(cx, |_, window, _| window.remove_window()).is_ok();
    cx.run_until_parked();
    let mut ends = at_end.take();
    let (end, in_callback) = ends.pop().expect("the request ends");
    assert!(ends.is_empty(), "one end");
    (end, [in_callback, read()], working && removed)
}

fn press_save(window: &mut Window, cx: &mut App) {
    window.press("secondary-s", cx);
}

fn type_right(cx: &mut TestAppContext, window: AnyWindowHandle) {
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.click(merge_app::diff_window::pane_id(Side::Right), cx);
            window.input("x", cx);
        })
        .expect("the window is open");
    cx.run_until_parked();
}

#[gpui_kit::test(iterations = 10)]
fn a_diff_removed_during_a_save_ends_after_the_write(cx: &mut TestAppContext) {
    host(cx);
    for steps in 0.. {
        let dir = files();
        let [left, right] = ["left", "right"].map(|name| dir.path().join(name));
        let request = Request::diff(left, &right);
        let (end, [in_callback, last], saving) =
            remove_during_save(cx, request, type_right, press_save, steps, move || read(&right));
        assert_eq!(end.outcome, Outcome::Cancelled);
        assert_eq!(last, "a\nb\nC\nx", "the save that the user asked for lands");
        assert_eq!(in_callback, last, "after {steps} steps");
        if !saving {
            break;
        }
    }
}

#[gpui_kit::test(iterations = 10)]
fn a_merge_removed_during_a_save_ends_after_the_write(cx: &mut TestAppContext) {
    host(cx);
    for steps in 0.. {
        let dir = files();
        let output = dir.path().join("output");
        let written = move || std::fs::read_to_string(&output).ok();
        let (end, [in_callback, last], saving) =
            remove_during_save(cx, merge(dir.path()), |_, _| {}, press_save, steps, written);
        assert_eq!(end.outcome, Outcome::Cancelled);
        assert_eq!(in_callback, last, "after {steps} steps");
        if !saving {
            assert_eq!(last.as_deref(), Some("A\nb\nC\n"));
            break;
        }
    }
}

#[gpui_kit::test(iterations = 10)]
fn a_save_that_fails_after_the_removal_of_its_window_tells_why(cx: &mut TestAppContext) {
    host(cx);
    for steps in 0.. {
        let dir = files();
        let folder = dir.path().join("sub");
        std::fs::create_dir(&folder).expect("the directory is made");
        let right = folder.join("right");
        std::fs::write(&right, "a\n").expect("the input is written");
        let request = Request::diff(dir.path().join("left"), &right);
        let edit = |cx: &mut TestAppContext, window| {
            type_right(cx, window);
            std::fs::remove_dir_all(&folder).expect("the directory goes");
        };
        let (end, _, saving) = remove_during_save(cx, request, edit, press_save, steps, || ());
        assert_eq!(end.outcome, Outcome::Cancelled);
        let [problem] = &end.problems[..] else {
            panic!("one problem after {steps} steps: {:?}", end.problems);
        };
        assert!(problem.starts_with(&format!("cannot write {}", right.display())), "{problem}");
        if !saving {
            break;
        }
    }
}

#[gpui_kit::test(iterations = 10)]
fn an_open_that_the_host_drops_leaves_no_window_and_no_end(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    for steps in 0.. {
        let ends = Ends::default();
        let record = ends.clone();
        let opening = cx.update(|cx| {
            let on_end =
                move |end, cx: &mut App| record.0.borrow_mut().push((end, cx.windows().len()));
            triad_embed::open(merge(dir.path()), on_end, cx)
        });
        for _ in 0..steps {
            cx.executor().tick();
        }
        if opening.is_ready() {
            assert_eq!(cx.windows().len(), 1, "a task that is done gave its window");
            break;
        }
        drop(opening);
        cx.run_until_parked();
        assert_eq!(cx.windows(), [], "after {steps} steps");
        assert_eq!(ends.outcomes(), [], "after {steps} steps");
    }
}

fn close(cx: &mut TestAppContext, window: AnyWindowHandle) -> bool {
    let closing = cx.update(|cx| triad_embed::close(window, cx));
    cx.run_until_parked();
    closing
}

#[gpui_kit::test]
fn a_close_of_a_merge_without_changes_cancels_it(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (opened, ends) = open(cx, merge(dir.path()));
    assert!(close(cx, window(opened)));
    assert!(!cx.has_pending_prompt());
    assert_eq!(ends.outcomes(), [Outcome::Cancelled]);
    assert_eq!(cx.windows(), []);
}

#[gpui_kit::test]
fn a_close_of_a_changed_merge_asks_first(cx: &mut TestAppContext) {
    host(cx);
    let dir = files();
    let (opened, ends) = open(cx, merge(dir.path()));
    let window = window(opened);
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.input("x", cx);
        })
        .expect("the window is open");
    cx.run_until_parked();
    assert!(close(cx, window));
    assert!(cx.has_pending_prompt());
    assert_eq!((ends.outcomes(), cx.windows()), (vec![], vec![window]));
    cx.simulate_prompt_answer("Discard");
    cx.run_until_parked();
    assert_eq!(ends.outcomes(), [Outcome::Cancelled]);
    assert_eq!(cx.windows(), []);
}

#[gpui_kit::test]
fn a_close_of_a_list_ends_its_request(cx: &mut TestAppContext) {
    host(cx);
    let dir = directories();
    let (opened, ends) = open(cx, diff(dir.path()));
    assert!(close(cx, window(opened)));
    assert_eq!(ends.outcomes(), [Outcome::Done]);
    assert_eq!(cx.windows(), []);
}

struct HostView;

impl gpui_kit::Render for HostView {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
    }
}

#[gpui_kit::test]
fn a_close_leaves_a_window_of_the_host_open(cx: &mut TestAppContext) {
    host(cx);
    let window: AnyWindowHandle = cx.add_window(|_, _| HostView).into();
    assert!(!close(cx, window));
    assert_eq!(cx.windows(), [window]);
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

    #[gpui_kit::test(iterations = 5)]
    fn a_list_removed_while_it_records_the_working_copy_ends_after_the_operation(
        cx: &mut TestAppContext,
    ) {
        host(cx);
        for steps in 0.. {
            let fixture = Rc::new(edited());
            let request = Request::changes(fixture.root().as_std_path(), None).read_only();
            let (disk, read) = (Rc::clone(&fixture), Rc::clone(&fixture));
            let edit = move |_: &mut TestAppContext, _| {
                disk.write("a.txt", b"c\n");
            };
            let refresh = |window: &mut Window, cx: &mut App| {
                window.click(merge_app::dir_window::REFRESH_ID, cx);
            };
            let before = fixture.operation_count();
            let (end, [in_callback, last], working) =
                remove_during_save(cx, request, edit, refresh, steps, move || {
                    read.operation_count()
                });
            assert_eq!(end.outcome, Outcome::Cancelled);
            assert_eq!(in_callback, last, "after {steps} steps");
            if !working {
                assert_eq!(last, before + 2, "one operation for the open, one for the refresh");
                break;
            }
        }
    }

    #[gpui_kit::test(iterations = 3)]
    fn a_refresh_that_waits_in_a_removed_list_does_not_run_after_the_end(cx: &mut TestAppContext) {
        host(cx);
        for steps in 0.. {
            let fixture = Rc::new(edited());
            let request = Request::changes(fixture.root().as_std_path(), None);
            let read = Rc::clone(&fixture);
            let file = Rc::new(Cell::new(None));
            let opened = Rc::clone(&file);
            let open_file = move |cx: &mut TestAppContext, list: AnyWindowHandle| {
                press(cx, list, "down");
                opened.set(Some(enter(cx, list)));
            };
            // The close of the file asks for a second list, which waits for the first.
            let refresh_twice = move |window: &mut Window, cx: &mut App| {
                window.click(merge_app::dir_window::REFRESH_ID, cx);
                let file = file.get().expect("the file is open");
                assert!(triad_embed::close(file, cx));
            };
            // The callback changes a file, which a later list would record in an operation.
            let change_and_count = move || {
                let count = read.operation_count();
                read.write("a.txt", b"from the host\n");
                count
            };
            let (end, [in_callback, last], working) =
                remove_during_save(cx, request, open_file, refresh_twice, steps, change_and_count);
            assert_eq!(end.outcome, Outcome::Cancelled);
            assert_eq!(in_callback, last, "after {steps} steps");
            if !working {
                break;
            }
        }
    }

    #[gpui_kit::test(iterations = 5)]
    fn a_split_removed_during_its_write_ends_after_the_operation(cx: &mut TestAppContext) {
        host(cx);
        for steps in 0.. {
            let fixture = Rc::new(edited());
            let request = Request::split(fixture.root().as_std_path(), None);
            let read = Rc::clone(&fixture);
            let edit = |cx: &mut TestAppContext, window: AnyWindowHandle| {
                press(cx, window, "1");
                window
                    .update(cx, |_, window, cx| {
                        window.render_frame(cx);
                        window.click(merge_app::split_window::description_id(1), cx);
                        window.input("Change a", cx);
                    })
                    .expect("the window is open");
                cx.run_until_parked();
            };
            let split = |window: &mut Window, cx: &mut App| {
                window.click(merge_app::split_window::SPLIT_ID, cx);
            };
            let commits = move || read.visible_commits().len();
            let before = commits();
            let (end, [in_callback, last], working) =
                remove_during_save(cx, request, edit, split, steps, commits);
            assert_eq!(in_callback, last, "after {steps} steps");
            assert_eq!(last, before + 1, "the split that the user asked for lands");
            if !working {
                break;
            }
            assert_eq!(end.outcome, Outcome::Cancelled);
        }
    }
}
