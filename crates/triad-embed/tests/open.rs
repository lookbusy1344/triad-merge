//! Requests in a host application.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, App, TestAppContext, VisualTestContext, Window};
use merge_app::diff_window::DiffWindow;
use merge_app::image_window::heading_id;
use merge_app::settings_banner::BANNER_ID;
use merge_app::window::JOURNAL_DEBOUNCE;
use merge_app::{FormError, MergeWindow};
use merge_core::diff2::Side;
use merge_core::testing::patch_headers;
use merge_core::text::DecodeError;
use tempfile::TempDir;
use triad_embed::{
    End, FileDiff, LocalOffset, OpenError, Options, Outcome, Request, Revisions, gpui_kit,
};

/// The options of a test: the default settings, no recovery journal, and no watch of files.
fn options() -> Options {
    Options {
        settings_file: None,
        host_keys: &[],
        language: None,
        time_offset: LocalOffset::UTC,
        diff_font_size: None,
        journal_dir: None,
        watch_files: false,
        write_queue: None,
        identity: None,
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

/// The host and triad share one file: the font size is of triad, `color-trunk` is of the host, and
/// nobody knows `color-trnk`.
#[gpui_kit::test]
fn a_window_reports_no_key_of_the_host(cx: &mut TestAppContext) {
    let dir = files();
    let file = dir.path().join("config");
    std::fs::write(&file, "font-size = 12\ncolor-trunk = #ffffff\ncolor-trnk = #ffffff\n")
        .expect("the settings are written");
    let options =
        Options { settings_file: Some(file.clone()), host_keys: &["color-trunk"], ..options() };
    cx.update(|cx| {
        gpui_kit::init(cx);
        triad_embed::init(options, cx);
    });
    let (merged, _) = open(cx, merge(dir.path()));
    let banner = window(merged)
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.find(BANNER_ID).label().map(str::to_owned)
        })
        .expect("the window is open")
        .expect("the banner has a name");
    let reported = format!("{}:3: unknown setting `color-trnk`", file.display());
    assert!(banner.ends_with(&reported), "{banner}");
    assert!(!banner.contains("color-trunk"), "{banner}");
}

/// The names of the recovery journals in `dir`.
fn journals(dir: &Path) -> Vec<std::ffi::OsString> {
    std::fs::read_dir(dir)
        .expect("the directory lists")
        .map(|entry| entry.expect("an entry"))
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "jsonl"))
        .map(|entry| entry.file_name())
        .collect()
}

#[gpui_kit::test]
fn a_merge_keeps_its_recovery_journal_in_the_directory_of_the_options(cx: &mut TestAppContext) {
    let (dir, kept) = (files(), tempfile::tempdir().expect("a temporary directory"));
    let options = Options { journal_dir: Some(kept.path().to_owned()), ..options() };
    cx.update(|cx| {
        gpui_kit::init(cx);
        triad_embed::init(options, cx);
    });
    let (opened, _) = open(cx, merge(dir.path()));
    let window = window(opened);
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.input("x", cx);
        })
        .expect("the window is open");
    cx.executor().advance_clock(JOURNAL_DEBOUNCE);
    cx.run_until_parked();
    remove(cx, window);
    cx.run_until_parked();
    assert_eq!(journals(kept.path()).len(), 1, "the unsaved work stays in the journal");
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

/// Directories whose file differs in the first character of the right side, with that file open.
/// `x` typed at its start makes the sides the same.
fn one_character_apart(
    cx: &mut TestAppContext,
) -> (TempDir, AnyWindowHandle, AnyWindowHandle, Ends) {
    let dir = directories();
    std::fs::write(dir.path().join("left").join("a"), "xa").expect("the left side is written");
    std::fs::write(dir.path().join("right").join("a"), "a").expect("the right side is written");
    let (opened, ends) = open(cx, diff(dir.path()));
    let list = window(opened);
    press(cx, list, "down");
    let file = enter(cx, list);
    file.update(cx, |_, window, cx| {
        window.render_frame(cx);
        window.click(merge_app::diff_window::pane_id(Side::Right), cx);
        window.press("home", cx);
        window.input("x", cx);
    })
    .expect("the window is open");
    cx.run_until_parked();
    (dir, list, file, ends)
}

/// Press Save in `file`, and remove its window after `steps` steps. Tells if the save still ran.
fn save_and_remove(cx: &mut TestAppContext, file: AnyWindowHandle, steps: usize) -> bool {
    file.update(cx, |_, window, cx| {
        window.render_frame(cx);
        press_save(window, cx);
    })
    .expect("the window is open");
    let saving = (0..steps).all(|_| cx.executor().tick());
    remove(cx, file);
    saving
}

#[gpui_kit::test(iterations = 10)]
fn a_list_shows_the_save_of_a_file_that_the_host_removes(cx: &mut TestAppContext) {
    host(cx);
    for steps in 0.. {
        let (dir, list, file, ends) = one_character_apart(cx);
        let saving = save_and_remove(cx, file, steps);
        cx.run_until_parked();
        assert_eq!(read(&dir.path().join("right").join("a")), "xa", "after {steps} steps");
        let view = list.downcast::<gpui_kit::base::Root>().expect("a window of triad");
        let listed = view
            .update(cx, |root, _, cx| {
                let list = root.view().clone().downcast::<merge_app::dir_window::DirWindow>();
                list.expect("the list").read(cx).files().len()
            })
            .expect("the list is open");
        assert_eq!(listed, 0, "after {steps} steps");
        assert!(close(cx, list));
        assert_eq!(ends.outcomes(), [Outcome::Done]);
        if !saving {
            break;
        }
    }
}

#[gpui_kit::test(iterations = 10)]
fn a_list_closes_while_a_removed_file_saves(cx: &mut TestAppContext) {
    host(cx);
    let (dir, list, file, ends) = one_character_apart(cx);
    save_and_remove(cx, file, 0);
    assert!(close(cx, list));
    assert_eq!(cx.windows(), []);
    assert_eq!(ends.outcomes(), [Outcome::Done]);
    assert_eq!(read(&dir.path().join("right").join("a")), "xa");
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

/// What becomes of the view of a window that the host removes.
#[derive(Clone, Copy, Debug)]
enum View {
    /// A task or the host holds it.
    Held,
    /// It goes with its window.
    Released,
}

/// The tests with the longest rounds have one test for each view: on Windows CI, both views
/// together come near the time limit of a test.
const VIEWS: [View; 2] = [View::Held, View::Released];

/// Open `request`, edit it with `edit`, start a write with `save`, and remove the window after
/// `steps` steps of the executor. `held` tells if the view lives on. Gives the end, what `read`
/// gives in the callback and after all work, and whether the save still ran at the removal.
fn remove_during_save<T: 'static>(
    cx: &mut TestAppContext,
    held: View,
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
    let view = window
        .update(cx, |view, window, cx| {
            window.render_frame(cx);
            save(window, cx);
            view
        })
        .expect("the window is open");
    let _held = match held {
        View::Held => Some(view),
        View::Released => {
            drop(view);
            None
        }
    };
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
    for view in VIEWS {
        for steps in 0.. {
            let dir = files();
            let [left, right] = ["left", "right"].map(|name| dir.path().join(name));
            let request = Request::diff(left, &right);
            let (end, [in_callback, last], saving) =
                remove_during_save(cx, view, request, type_right, press_save, steps, move || {
                    read(&right)
                });
            assert_eq!(end.outcome, Outcome::Cancelled);
            assert_eq!(last, "a\nb\nC\nx", "the save that the user asked for lands");
            assert_eq!(in_callback, last, "{view:?}, after {steps} steps");
            if !saving {
                break;
            }
        }
    }
}

/// The directory of the copy does not exist, so its write fails.
#[gpui_kit::test(iterations = 10)]
fn a_copy_that_fails_after_the_removal_of_its_window_gives_its_problem(cx: &mut TestAppContext) {
    host(cx);
    for view in VIEWS {
        for steps in 0.. {
            let dir = files();
            let copy = dir.path().join("missing").join("copy");
            let save = |window: &mut Window, cx: &mut App| {
                let root = window.root::<Root>().flatten().expect("a window of triad");
                let view = root.read(cx).view().clone().downcast::<MergeWindow>().expect("a merge");
                view.update(cx, |view, cx| view.save_copy(&copy, window, cx));
            };
            let (end, _, saving) =
                remove_during_save(cx, view, merge(dir.path()), |_, _| {}, save, steps, || ());
            let [problem] = end.problems.as_slice() else {
                panic!("one problem, {view:?}, after {steps} steps: {:?}", end.problems);
            };
            assert!(problem.contains("missing"), "{problem}");
            if !saving {
                break;
            }
        }
    }
}

/// Remove a merge window after each step of its save.
fn remove_merge_during_save(cx: &mut TestAppContext, view: View) {
    host(cx);
    for steps in 0.. {
        let dir = files();
        let output = dir.path().join("output");
        let written = move || std::fs::read_to_string(&output).ok();
        let (end, [in_callback, last], saving) =
            remove_during_save(cx, view, merge(dir.path()), |_, _| {}, press_save, steps, written);
        assert_eq!(end.outcome, Outcome::Cancelled);
        assert_eq!(in_callback, last, "{view:?}, after {steps} steps");
        assert_eq!(last.as_deref(), Some("A\nb\nC\n"), "{view:?}, after {steps} steps");
        if !saving {
            break;
        }
    }
}

#[gpui_kit::test(iterations = 10)]
fn a_merge_removed_during_a_save_ends_after_the_write_while_its_view_is_held(
    cx: &mut TestAppContext,
) {
    remove_merge_during_save(cx, View::Held);
}

#[gpui_kit::test(iterations = 10)]
fn a_merge_removed_during_a_save_ends_after_the_write(cx: &mut TestAppContext) {
    remove_merge_during_save(cx, View::Released);
}

#[gpui_kit::test(iterations = 10)]
fn a_save_that_fails_after_the_removal_of_its_window_tells_why(cx: &mut TestAppContext) {
    host(cx);
    for view in VIEWS {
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
            let (end, _, saving) =
                remove_during_save(cx, view, request, edit, press_save, steps, || ());
            assert_eq!(end.outcome, Outcome::Cancelled);
            let [problem] = &end.problems[..] else {
                panic!("one problem, {view:?}, after {steps} steps: {:?}", end.problems);
            };
            assert!(problem.starts_with(&format!("cannot write {}", right.display())), "{problem}");
            if !saving {
                break;
            }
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

/// The versions are in no repository.
fn open_versions(cx: &mut TestAppContext, bytes: [Option<&[u8]>; 2]) -> (Opened, Ends) {
    let dir = files();
    open_revisions(cx, Revisions { root: dir.path().to_owned(), commits: [None, None] }, bytes)
}

fn open_revisions(
    cx: &mut TestAppContext,
    revisions: Revisions,
    bytes: [Option<&[u8]>; 2],
) -> (Opened, Ends) {
    let diff = FileDiff {
        path: "a.txt".to_owned(),
        titles: ["Parent".to_owned(), "Commit".to_owned()],
        bytes: bytes.map(|side| side.map(<[u8]>::to_vec)),
    };
    let ends = Ends::default();
    let record = ends.clone();
    let on_end = move |end, cx: &mut App| record.0.borrow_mut().push((end, cx.windows().len()));
    let opening = cx.update(|cx| triad_embed::open_diff(diff, revisions, on_end, cx));
    let opened = cx.foreground_executor().block_test(opening);
    cx.run_until_parked();
    (opened, ends)
}

/// The heading and the text of each side of a diff window.
fn sides(cx: &mut TestAppContext, window: AnyWindowHandle) -> [(String, String); 2] {
    window
        .update(cx, |root, _, cx| {
            let root = root.downcast::<Root>().expect("a window of triad");
            let view = root.read(cx).view().clone().downcast::<DiffWindow>().expect("a diff");
            let view = view.read(cx);
            [Side::Left, Side::Right].map(|side| {
                (view.title(side).to_string(), view.editor(side).read(cx).text().to_string())
            })
        })
        .expect("the window is open")
}

#[gpui_kit::test]
fn a_diff_of_two_versions_has_the_headings_of_the_host_and_takes_no_edit(cx: &mut TestAppContext) {
    host(cx);
    let (opened, ends) = open_versions(cx, [Some(b"a\n"), Some(b"b\n")]);
    let shown = window(opened);
    let expected =
        [("Parent", "a\n"), ("Commit", "b\n")].map(|(a, b)| (a.to_owned(), b.to_owned()));
    assert_eq!(sides(cx, shown), expected);
    let title = VisualTestContext::from_window(shown, cx).window_title();
    assert_eq!(title.as_deref(), Some("a.txt"));
    type_and_save(cx, shown);
    assert_eq!(sides(cx, shown), expected);
    press(cx, shown, "secondary-w");
    assert!(!cx.has_pending_prompt(), "nothing is unsaved");
    assert_eq!(ends.outcomes(), [Outcome::Done]);
    assert_eq!(ends.windows(), [0]);
}

/// Copy the whole diff that `window` shows, and give the text of the clipboard.
fn copied_patch(cx: &mut TestAppContext, window: AnyWindowHandle) -> String {
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_action(Box::new(merge_app::CopyAsPatch), cx);
        })
        .expect("the window is open");
    cx.run_until_parked();
    cx.read_from_clipboard().and_then(|item| item.text()).expect("the clipboard holds text")
}

/// The headings are `Parent` and `Commit`, which name no file.
#[gpui_kit::test]
fn a_patch_of_two_versions_names_the_file(cx: &mut TestAppContext) {
    host(cx);
    for (bytes, patch) in [
        ([Some(&b"a\n"[..]), Some(&b"b\n"[..])], "--- a.txt\n+++ a.txt\n@@ -1 +1 @@\n-a\n+b\n"),
        ([None, Some(b"b\n")], "--- /dev/null\n+++ a.txt\n@@ -0,0 +1 @@\n+b\n"),
        ([Some(b"a\n"), None], "--- a.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
    ] {
        let (opened, _) = open_versions(cx, bytes);
        assert_eq!(copied_patch(cx, window(opened)), patch);
    }
}

#[gpui_kit::test]
fn a_version_without_the_file_tells_it_in_its_heading(cx: &mut TestAppContext) {
    host(cx);
    let (opened, _) = open_versions(cx, [None, Some(b"b\n")]);
    let [left, right] = sides(cx, window(opened));
    assert_eq!(left, ("Parent (no file)".to_owned(), String::new()));
    assert_eq!(right, ("Commit".to_owned(), "b\n".to_owned()));
}

/// The signature of a PNG file and a NUL byte, as in each PNG file.
const IMAGE: &[u8] = b"\x89PNG\r\n\x1a\n\0";

/// The image does not decode, so the heading has no size of it.
#[gpui_kit::test]
fn versions_that_are_images_open_the_image_window(cx: &mut TestAppContext) {
    host(cx);
    for (bytes, heading) in
        [([Some(IMAGE), Some(IMAGE)], "Parent"), ([None, Some(IMAGE)], "Parent (no file)")]
    {
        let (opened, _) = open_versions(cx, bytes);
        let label = window(opened).update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.find(heading_id(0)).label().map(str::to_owned)
        });
        let label = label.expect("the window is open").expect("a heading");
        assert!(label.starts_with(heading), "{label}");
    }
}

#[gpui_kit::test]
fn a_binary_version_opens_no_window(cx: &mut TestAppContext) {
    host(cx);
    for bytes in [[Some(IMAGE), Some(&b"text\n"[..])], [Some(b"a\0"), None]] {
        let (opened, ends) = open_versions(cx, bytes);
        let error = opened.expect_err("a binary file");
        assert!(
            matches!(&error, OpenError::Window(source)
                if matches!(**source, FormError::Decode(DecodeError::Binary))),
            "{error:?}"
        );
        assert_eq!(ends.outcomes(), []);
    }
    assert_eq!(cx.windows(), []);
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
    use std::sync::Arc;

    use vcs::testing::Turns;
    use vcs_jj::testing::{Committed, Fixture, Held, op_heads_at};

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

    /// Two changes are divergent, and the request names one.
    #[gpui_kit::test]
    fn a_converge_writes_the_change_of_the_request(cx: &mut TestAppContext) {
        host(cx);
        let fixture = Fixture::colocated();
        let base = fixture.commit("base\n", &[("a.txt", b"a\nb\nc\nd\ne\n")]);
        let [first, other] = ["first\n", "other\n"].map(|message| {
            let one = fixture.commit_on(&[&base], message, &[("a.txt", b"a\nb\nc\nd\ne\n")]);
            let top: &[(&str, &[u8])] = &[("a.txt", b"A\nb\nc\nd\ne\n")];
            let low: &[(&str, &[u8])] = &[("a.txt", b"a\nb\nc\nd\nE\n")];
            let parents = [&base];
            let copies = [top, low].map(|files| (parents.as_slice(), message, files));
            assert_eq!(fixture.diverge(&one, &copies).len(), 2);
            one
        });
        fixture.check_out(&[&base]);
        fixture.check_out_to_disk();
        let revset = format!("change_id({})", first.change_id);
        let (opened, ends) =
            open(cx, Request::converge(fixture.root().as_std_path(), Some(revset)));
        let converge = window(opened);
        converge
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click(merge_app::converge_window::WRITE_ID, cx);
            })
            .expect("the window is open");
        cx.run_until_parked();
        let copies = |change: &Committed| {
            let commits = fixture.visible_commits();
            commits.iter().filter(|commit| commit.commit.change_id == change.change_id).count()
        };
        assert_eq!([copies(&first), copies(&other)], [1, 2]);
        assert_eq!(fixture.tree_text(&fixture.latest(&first))["a.txt"], "A\nb\nc\nd\nE\n");
        if cx.windows().contains(&converge) {
            assert!(close(cx, converge));
        }
        assert_eq!(ends.outcomes(), [Outcome::Done]);
    }

    #[gpui_kit::test]
    fn a_converge_without_divergent_changes_ends_without_a_window(cx: &mut TestAppContext) {
        host(cx);
        let fixture = one_commit();
        let (opened, ends) = open(cx, Request::converge(fixture.root().as_std_path(), None));
        assert!(matches!(opened, Ok(None)), "{opened:?}");
        assert_eq!(ends.outcomes(), [Outcome::Done]);
    }

    /// The title of each side, and the ID on its chip.
    fn headings(cx: &mut TestAppContext, window: AnyWindowHandle) -> [(String, Option<String>); 2] {
        window
            .update(cx, |root, _, cx| {
                let root = root.downcast::<Root>().expect("a window of triad");
                let view = root.read(cx).view().clone().downcast::<DiffWindow>().expect("a diff");
                [Side::Left, Side::Right].map(|side| {
                    let text = view.read(cx).heading_text(side);
                    (text.title.to_string(), text.chip.map(|chip| chip.id.text.to_string()))
                })
            })
            .expect("the window is open")
    }

    /// The first letters of the change ID, as the chip shows them.
    fn short(commit: &Committed) -> String {
        const LETTERS: usize = 8;
        commit.change_id[..LETTERS].to_owned()
    }

    #[gpui_kit::test]
    fn the_headings_of_two_versions_have_the_ids_of_their_commits(cx: &mut TestAppContext) {
        host(cx);
        let fixture = Fixture::new();
        let first = fixture.commit("first", &[("a.txt", b"a\n")]);
        let second = fixture.commit("second", &[("a.txt", b"b\n")]);
        let ids = [&first, &second].map(|commit| Some(commit.commit.clone()));
        let open = |cx: &mut TestAppContext, commits, bytes| {
            let revisions = Revisions { root: root(&fixture).to_owned(), commits };
            let shown = window(open_revisions(cx, revisions, bytes).0);
            headings(cx, shown)
        };
        let [parent, commit] = ["Parent", "Commit"].map(str::to_owned);
        assert_eq!(
            open(cx, ids.clone(), [Some(b"a\n"), Some(b"b\n")]),
            [(parent.clone(), Some(short(&first))), (commit.clone(), Some(short(&second)))]
        );
        let [_, id] = ids;
        assert_eq!(
            open(cx, [None, id], [Some(b"merged\n"), Some(b"b\n")]),
            [(parent, None), (commit, Some(short(&second)))]
        );
    }

    #[gpui_kit::test]
    fn a_file_on_disk_has_the_headings_of_the_host(cx: &mut TestAppContext) {
        host(cx);
        let fixture = Fixture::new();
        let first = fixture.commit("first", &[("a.txt", b"a\n")]);
        fixture.check_out_to_disk();
        let named = |path: &str| {
            Request::diff_file(root(&fixture), path, None).headings([path.into(), path.into()])
        };
        let shown = window(open(cx, named("a.txt")).0);
        let [left, right] = headings(cx, shown);
        assert_eq!(left, ("a.txt".to_owned(), Some(short(&first))));
        assert_eq!(right.0, "a.txt");
        assert!(right.1.is_some(), "the ID of `@`");
        shown
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click(merge_app::diff_window::pane_id(Side::Right), cx);
                window.input("x", cx);
            })
            .expect("the window is open");
        cx.run_until_parked();
        assert_eq!(headings(cx, shown)[1].0, "a.txt ●");

        std::fs::write(root(&fixture).join("new.txt"), "n\n").expect("the file writes");
        let shown = window(open(cx, named("new.txt")).0);
        assert_eq!(headings(cx, shown)[0].0, "new.txt (no file)");
    }

    #[gpui_kit::test]
    fn a_patch_of_a_file_on_disk_names_the_file_on_both_sides(cx: &mut TestAppContext) {
        host(cx);
        let fixture = one_commit();
        fixture.write("a.txt", b"b\n");
        fixture.write("new.txt", b"n\n");
        let patch = |cx: &mut TestAppContext, path: &str| {
            let request = Request::diff_file(root(&fixture), path, None)
                .headings(["Parent".to_owned(), "Commit".to_owned()]);
            let shown = window(open(cx, request).0);
            copied_patch(cx, shown)
        };
        let [edited, new] = ["a.txt", "new.txt"].map(|name| root(&fixture).join(name));
        let headers = patch_headers(&edited, &edited);
        assert_eq!(patch(cx, "a.txt"), format!("{headers}@@ -1 +1 @@\n-a\n+b\n"));
        let headers = patch_headers(Path::new("/dev/null"), &new);
        assert_eq!(patch(cx, "new.txt"), format!("{headers}@@ -0,0 +1 @@\n+n\n"));
    }

    fn root(fixture: &Fixture) -> &Path {
        fixture.root().as_std_path()
    }

    #[gpui_kit::test]
    fn a_selection_moves_only_the_changes_at_its_paths(cx: &mut TestAppContext) {
        host(cx);
        let fixture = Fixture::colocated();
        let low = fixture.commit("low\n", &[("a.txt", b"a\n")]);
        let files: &[(&str, &[u8])] = &[("a.txt", b"A\n"), ("dir/b.txt", b"b\n")];
        let high = fixture.commit_on(&[&low], "high\n", files);
        fixture.check_out(&[&high]);
        fixture.check_out_to_disk();
        let paths = vec!["dir".into()];
        let request = Request::move_changes(root(&fixture), &high.commit, &low.commit, paths);
        let (opened, ends) = open(cx, request);
        press(cx, window(opened), "secondary-s");
        assert_eq!(ends.outcomes(), [Outcome::Done]);
        assert_eq!(cx.windows(), []);
        let low = fixture.tree_text(&fixture.latest(&low));
        assert_eq!(
            low.into_iter().collect::<Vec<_>>(),
            [("a.txt".to_owned(), "a\n".to_owned()), ("dir/b.txt".to_owned(), "b\n".to_owned()),]
        );
    }

    #[gpui_kit::test]
    fn an_immutable_commit_changes_only_with_the_option(cx: &mut TestAppContext) {
        host(cx);
        let fixture = Fixture::colocated();
        let low = fixture.commit("low\n", &[("a.txt", b"a\n")]);
        let high = fixture.commit_on(&[&low], "high\n", &[("a.txt", b"A\n")]);
        fixture.set_tag("v1", &high);
        fixture.check_out(&[&high]);
        fixture.check_out_to_disk();
        let request =
            || Request::move_changes(root(&fixture), &high.commit, &low.commit, Vec::new());
        let (refused, _) = open(cx, request());
        assert!(
            matches!(refused, Err(OpenError::Request(_) | OpenError::Window(_))),
            "{refused:?}"
        );
        assert_eq!(fixture.tree_text(&fixture.latest(&low))["a.txt"], "a\n");
        let (opened, ends) = open(cx, request().ignore_immutable());
        press(cx, window(opened), "secondary-s");
        assert_eq!(ends.outcomes(), [Outcome::Done]);
        assert_eq!(fixture.tree_text(&fixture.latest(&low))["a.txt"], "A\n");
    }

    #[gpui_kit::test]
    fn a_selection_without_changes_ends_without_a_window(cx: &mut TestAppContext) {
        host(cx);
        let fixture = one_commit();
        let (opened, ends) = open(cx, Request::restore_changes(root(&fixture), "@", Vec::new()));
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
        for view in VIEWS {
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
                    remove_during_save(cx, view, request, edit, refresh, steps, move || {
                        read.operation_count()
                    });
                assert_eq!(end.outcome, Outcome::Cancelled);
                assert_eq!(in_callback, last, "{view:?}, after {steps} steps");
                if !working {
                    assert_eq!(last, before + 2, "one operation for the open, one for the refresh");
                    break;
                }
            }
        }
    }

    /// Remove a list after each step of a refresh, while a second refresh waits.
    fn remove_list_during_refresh(cx: &mut TestAppContext, view: View) {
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
            let (end, [in_callback, last], working) = remove_during_save(
                cx,
                view,
                request,
                open_file,
                refresh_twice,
                steps,
                change_and_count,
            );
            assert_eq!(end.outcome, Outcome::Cancelled);
            assert_eq!(in_callback, last, "{view:?}, after {steps} steps");
            if !working {
                break;
            }
        }
    }

    #[gpui_kit::test(iterations = 3)]
    fn a_refresh_that_waits_in_a_removed_list_does_not_run_while_its_view_is_held(
        cx: &mut TestAppContext,
    ) {
        remove_list_during_refresh(cx, View::Held);
    }

    #[gpui_kit::test(iterations = 3)]
    fn a_refresh_that_waits_in_a_removed_list_does_not_run_after_the_end(cx: &mut TestAppContext) {
        remove_list_during_refresh(cx, View::Released);
    }

    #[gpui_kit::test(iterations = 5)]
    fn a_split_removed_during_its_write_ends_after_the_operation(cx: &mut TestAppContext) {
        host(cx);
        for view in VIEWS {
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
                    remove_during_save(cx, view, request, edit, split, steps, commits);
                assert_eq!(in_callback, last, "{view:?}, after {steps} steps");
                assert_eq!(last, before + 1, "the split that the user asked for lands");
                if !working {
                    break;
                }
                assert_eq!(end.outcome, Outcome::Cancelled);
            }
        }
    }

    /// The windows get the queue of the host: each operation from the open of a split to its
    /// end is in a turn.
    #[gpui_kit::test]
    fn each_write_of_a_window_waits_for_its_turn(cx: &mut TestAppContext) {
        let fixture = edited();
        let root = fixture.root().to_owned();
        let state = move || op_heads_at(&root);
        let queue = Turns::new(state.clone());
        let options = Options { write_queue: Some(Arc::clone(&queue) as _), ..options() };
        cx.update(|cx| {
            gpui_kit::init(cx);
            triad_embed::init(options, cx);
        });
        let mut now = state();
        let (opened, ends) = open(cx, Request::split(fixture.root().as_std_path(), None));
        let window = window(opened);
        let opening = queue.taken().len();
        press(cx, window, "1");
        window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click(merge_app::split_window::description_id(1), cx);
                window.input("Change a", cx);
                window.click(merge_app::split_window::SPLIT_ID, cx);
            })
            .expect("the window is open");
        cx.run_until_parked();
        assert_eq!(ends.problems(), Vec::<String>::new());
        let commits = fixture.visible_commits();
        assert!(commits.iter().any(|commit| commit.description == "Change a"), "{commits:?}");

        let taken = queue.taken();
        assert!(taken.len() > opening, "the split takes a turn: {taken:?}");
        for turn in taken {
            let [asked, root] = [turn.root.as_path(), fixture.root().as_std_path()]
                .map(|root| std::fs::canonicalize(root).expect("the root"));
            assert_eq!(asked, root);
            assert_eq!(turn.states[0], now, "a write outside a turn");
            now.clone_from(&turn.states[1]);
        }
        assert_eq!(now, state(), "a write after the last turn");
    }

    /// The lookup of the line origins merges the concurrent operations.
    #[gpui_kit::test]
    fn a_diff_of_two_versions_merges_operations_in_a_turn(cx: &mut TestAppContext) {
        let fixture = Fixture::new();
        let first = fixture.commit("first", &[("a.txt", b"a\n")]);
        let second = fixture.commit("second", &[("a.txt", b"b\n")]);
        fixture.diverge_over(&first);
        let path = fixture.root().to_owned();
        let state = move || op_heads_at(&path);
        let queue = Turns::new(state.clone());
        let options = Options { write_queue: Some(Arc::clone(&queue) as _), ..options() };
        cx.update(|cx| {
            gpui_kit::init(cx);
            triad_embed::init(options, cx);
        });
        let before = state();
        let commits = [&first, &second].map(|commit| Some(commit.commit.clone()));
        let revisions = Revisions { root: root(&fixture).to_owned(), commits };
        window(open_revisions(cx, revisions, [Some(b"a\n"), Some(b"b\n")]).0);
        let after = state();
        assert_ne!(before, after, "the lookup merges the operations");
        let states: Vec<_> = queue.taken().into_iter().map(|turn| turn.states).collect();
        assert_eq!(states, [[before, after]]);
    }

    /// More steps of the executor than the lookup of the line origins takes.
    const STEPS_OF_A_LOOKUP: usize = 5;

    type OnEnd = Box<dyn FnOnce(End, &mut App)>;

    /// Remove the window of `open` after each step of the lookup of its line origins, which
    /// merges the concurrent operations of the repository.
    fn remove_during_the_lookup(
        cx: &mut TestAppContext,
        open: impl Fn(&Fixture, [&Committed; 2], OnEnd, &mut App) -> gpui_kit::Task<Opened>,
    ) {
        host(cx);
        for steps in 0..STEPS_OF_A_LOOKUP {
            let fixture = Fixture::new();
            let first = fixture.commit("first", &[("a.txt", b"a\n")]);
            let second = fixture.commit("second", &[("a.txt", b"b\n")]);
            fixture.diverge_over(&first);
            let heads = {
                let path = fixture.root().to_owned();
                move || op_heads_at(&path)
            };
            let before = heads();
            let at_end = Rc::new(RefCell::new(None));
            let (record, read) = (Rc::clone(&at_end), heads.clone());
            let on_end = Box::new(move |_, _: &mut App| *record.borrow_mut() = Some(read()));
            let opening = cx.update(|cx| open(&fixture, [&first, &second], on_end, cx));
            while cx.windows().is_empty() {
                assert!(cx.executor().tick(), "the window opens");
            }
            let shown = *cx.windows().first().expect("the window is open");
            for _ in 0..steps {
                cx.executor().tick();
            }
            shown.update(cx, |_, window, _| window.remove_window()).expect("the window is open");
            cx.run_until_parked();
            drop(opening);
            let last = heads();
            assert_ne!(before, last, "the lookup merges the operations");
            assert_eq!(at_end.take(), Some(last), "after {steps} steps");
        }
    }

    #[gpui_kit::test(iterations = 8)]
    fn a_diff_removed_during_its_lookup_ends_after_the_operation(cx: &mut TestAppContext) {
        remove_during_the_lookup(cx, |fixture, commits, on_end, cx| {
            let commits = commits.map(|commit| Some(commit.commit.clone()));
            let revisions = Revisions { root: root(fixture).to_owned(), commits };
            let diff = FileDiff {
                path: "a.txt".to_owned(),
                titles: ["Parent".to_owned(), "Commit".to_owned()],
                bytes: [Some(b"a\n".to_vec()), Some(b"b\n".to_vec())],
            };
            triad_embed::open_diff(diff, revisions, on_end, cx)
        });
    }

    #[gpui_kit::test(iterations = 8)]
    fn a_merge_removed_during_its_lookup_ends_after_the_operation(cx: &mut TestAppContext) {
        remove_during_the_lookup(cx, |fixture, _, on_end, cx| {
            for (name, bytes) in [("base", "a\n"), ("left", "b\n"), ("right", "c\n")] {
                fixture.write(name, bytes.as_bytes());
            }
            triad_embed::open(merge(root(fixture)), on_end, cx)
        });
    }

    /// The load of a file from a list opens the repository, which merges the operations.
    #[gpui_kit::test]
    fn a_list_removed_during_the_load_of_a_file_ends_after_the_operation(cx: &mut TestAppContext) {
        host(cx);
        for view in VIEWS {
            for steps in 0.. {
                let fixture = Rc::new(Fixture::new());
                let first = fixture.commit("first", &[("a.txt", b"a\n")]);
                fixture.check_out_to_disk();
                fixture.write("a.txt", b"b\n");
                let request = Request::changes(root(&fixture), None);
                let (other, path) = (Rc::clone(&fixture), fixture.root().to_owned());
                let edit = move |_: &mut TestAppContext, _| other.diverge_over(&first);
                let open_file = |window: &mut Window, cx: &mut App| {
                    window.click(merge_app::dir_window::file_id(0), cx);
                };
                let (_, [in_callback, last], loading) =
                    remove_during_save(cx, view, request, edit, open_file, steps, move || {
                        op_heads_at(&path)
                    });
                assert_eq!(in_callback, last, "{view:?}, after {steps} steps");
                if !loading {
                    break;
                }
            }
        }
    }

    const CONFLICTED: &str = "a.txt";

    /// A commit of `fixture` that merges `left` and `right`, which conflict in `a.txt`.
    fn conflicted_commit(fixture: &Fixture) -> Committed {
        let base = fixture.commit_on(&[], "base", &[(CONFLICTED, b"a\n")]);
        let left = fixture.commit_on(&[&base], "left", &[(CONFLICTED, b"left\n")]);
        let right = fixture.commit_on(&[&base], "right", &[(CONFLICTED, b"right\n")]);
        fixture.commit_merged(&[&left, &right], "merge", &[])
    }

    /// The request to resolve the conflict in `merge`, a commit of `fixture`.
    fn resolve_in(fixture: &Fixture, merge: &Committed) -> Request {
        Request::resolve_file(fixture.root().as_std_path(), CONFLICTED, Some(merge.commit.clone()))
    }

    /// Take the left side of the one conflict.
    fn pick_left(cx: &mut TestAppContext, window: AnyWindowHandle) {
        press(cx, window, "secondary-alt-down");
        press(cx, window, "secondary-1");
    }

    /// Remove a merge window after each step of its save into a commit.
    fn remove_during_save_into_commit(cx: &mut TestAppContext, view: View) {
        host(cx);
        for steps in 0.. {
            let fixture = Rc::new(Fixture::new());
            let merge = conflicted_commit(&fixture);
            // The child keeps its conflict, so the save does not ask (spec §7.5.1).
            let other = fixture.commit_on(&[], "other", &[(CONFLICTED, b"other\n")]);
            let child = fixture.commit_merged(&[&merge, &other], "child", &[]);
            fixture.check_out(&[&child]);
            fixture.check_out_to_disk();
            let request = resolve_in(&fixture, &merge);
            let read = Rc::clone(&fixture);
            let held = move || read.held_in(&read.latest(&merge), CONFLICTED);
            let (end, [in_callback, last], saving) =
                remove_during_save(cx, view, request, pick_left, press_save, steps, held);
            assert_eq!(end.outcome, Outcome::Cancelled);
            assert_eq!(in_callback, last, "{view:?}, after {steps} steps");
            assert_eq!(last, Held::File(b"left\n".to_vec()), "{view:?}, after {steps} steps");
            if !saving {
                break;
            }
        }
    }

    #[gpui_kit::test(iterations = 3)]
    fn a_save_into_a_commit_continues_after_the_removal_while_its_view_is_held(
        cx: &mut TestAppContext,
    ) {
        remove_during_save_into_commit(cx, View::Held);
    }

    #[gpui_kit::test(iterations = 3)]
    fn a_save_into_a_commit_continues_after_the_removal_of_its_window(cx: &mut TestAppContext) {
        remove_during_save_into_commit(cx, View::Released);
    }

    /// The question before the write (spec §7.5.1) has no window to show in.
    #[gpui_kit::test]
    fn a_save_that_must_ask_after_the_removal_of_its_window_tells_why_it_wrote_nothing(
        cx: &mut TestAppContext,
    ) {
        host(cx);
        for view in VIEWS {
            let fixture = Rc::new(Fixture::new());
            let merge = conflicted_commit(&fixture);
            let child = fixture.commit_merged(&[&merge], "child", &[("b.txt", b"b\n")]);
            fixture.check_out(&[&child]);
            fixture.check_out_to_disk();
            let request = resolve_in(&fixture, &merge);
            let read = Rc::clone(&fixture);
            let held = move || read.held_in(&read.latest(&merge), CONFLICTED);
            let (end, [_, last], _) =
                remove_during_save(cx, view, request, pick_left, press_save, 0, held);
            assert_eq!(end.outcome, Outcome::Cancelled);
            assert_eq!(last, Held::Conflict);
            assert_eq!(end.problems, ["Saving changes the conflicts of 2 descendants."]);
        }
    }

    const CHANGED: &str = "Saving changes the conflicts of 2 descendants.";

    /// The save into `merge` asks about its descendants. `answer` is the button that the user
    /// presses in the same step in which the host removes the window.
    fn remove_at_the_question(
        cx: &mut TestAppContext,
        held: View,
        answer: Option<&str>,
    ) -> (End, Held) {
        let fixture = Fixture::new();
        let merge = conflicted_commit(&fixture);
        let child = fixture.commit_merged(&[&merge], "child", &[("b.txt", b"b\n")]);
        fixture.check_out(&[&child]);
        fixture.check_out_to_disk();
        let (opened, ends) = open(cx, resolve_in(&fixture, &merge));
        let window = window(opened);
        pick_left(cx, window);
        press(cx, window, "secondary-s");
        assert_eq!(cx.pending_prompt().expect("the question").0, CHANGED);
        let view = window.update(cx, |view, _, _| view).expect("the window is open");
        let _held = match held {
            View::Held => Some(view),
            View::Released => {
                drop(view);
                None
            }
        };
        if let Some(answer) = answer {
            cx.simulate_prompt_answer(answer);
        }
        remove(cx, window);
        cx.run_until_parked();
        assert_eq!(ends.outcomes(), [Outcome::Cancelled]);
        let end = ends.0.borrow_mut().pop().expect("the request ends").0;
        (end, fixture.held_in(&fixture.latest(&merge), CONFLICTED))
    }

    #[gpui_kit::test(iterations = 5)]
    fn a_save_that_the_user_agreed_to_continues_after_the_removal_of_its_window(
        cx: &mut TestAppContext,
    ) {
        host(cx);
        for view in VIEWS {
            let (end, held) = remove_at_the_question(cx, view, Some("Save"));
            assert_eq!(held, Held::File(b"left\n".to_vec()), "{view:?}");
            assert_eq!(end.problems, [""; 0], "{view:?}");
        }
    }

    #[gpui_kit::test(iterations = 5)]
    fn a_question_that_goes_with_its_window_tells_why_nothing_is_written(cx: &mut TestAppContext) {
        host(cx);
        for view in VIEWS {
            let (end, held) = remove_at_the_question(cx, view, Some("Keep Editing"));
            assert_eq!((held, &end.problems[..]), (Held::Conflict, &[][..]), "{view:?}");
        }
        for view in VIEWS {
            // The test platform keeps this prompt, so no answer can follow it.
            let (end, held) = remove_at_the_question(cx, view, None);
            assert_eq!((held, &end.problems[..]), (Held::Conflict, &[CHANGED.to_owned()][..]));
        }
    }
}
