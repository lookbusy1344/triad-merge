//! Headless tests of the two-way diff window (spec §6.1; DESIGN.md §A6.5).
#![expect(
    clippy::single_range_in_vec_init,
    reason = "expected values are lists of hidden line ranges, some with one range"
)]

use crate::common;
use merge_core::index::RegionIx;

use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use common::{Finished, act, named, settle_scroll, wait};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, Entity, Focusable, Pixels, Role, ScrollDelta, Size, TestAppContext, point, px,
    size,
};
use merge_app::ExitCode;
use merge_app::diff_window::{
    DIFF_DEBOUNCE, DIFF_GUTTER_ID, DIFF_RULER_ID, DiffFile, DiffSettings, DiffWindow, Origin,
    copy_id, move_pill_id, pane_id, read_failed_banner_id,
};
use merge_app::toolbar::Tool;
use merge_app::window::TOOLBAR_ID;
use merge_config::keybind::{KeyBindings, Keybind, Platform};
use merge_config::settings::{Collapsing, DiffLayout};
use merge_content::ByteLimit;
use merge_core::diff2::{Kind2, Region2, Side};
use merge_core::testing::patch_headers;
use merge_core::text::Text;
use merge_session::diff_tool::Tool as DiffTool;
use tempfile::TempDir;
use vcs::RepoKind;

const JUST_BEFORE: Duration = Duration::from_millis(99);
const ONE_MS: Duration = Duration::from_millis(1);
const SAVE: &str = "Save";
const DISCARD: &str = "Discard";
const KEEP_EDITING: &str = "Keep Editing";
const MODIFIED: &str = " ●";
const CANNOT_SAVE: &str = "Cannot save the file";
const SIDES_OF_TEST: [Side; 2] = [Side::Left, Side::Right];
const RELOAD: &str = "Reload";
const KEEP_MINE: &str = "Keep Mine";
const UTF16_LE_BOM: [u8; 2] = [0xFF, 0xFE];

fn utf16(s: &str) -> Vec<u8> {
    UTF16_LE_BOM.into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()
}

struct Files {
    dir: TempDir,
}

impl Files {
    fn new(left: &str, right: &str) -> Self {
        Self::bytes(left.as_bytes(), right.as_bytes())
    }

    fn bytes(left: &[u8], right: &[u8]) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("left.txt"), left).expect("left");
        std::fs::write(dir.path().join("right.txt"), right).expect("right");
        Self { dir }
    }

    fn path(&self, side: Side) -> PathBuf {
        self.dir.path().join(match side {
            Side::Left => "left.txt",
            Side::Right => "right.txt",
        })
    }

    fn read(&self, side: Side) -> String {
        std::fs::read_to_string(self.path(side)).expect("readable")
    }

    fn file(&self, side: Side, read_only: bool) -> DiffFile {
        let bytes = std::fs::read(self.path(side)).expect("readable");
        DiffFile {
            origin: Origin::File(self.path(side)),
            text: Text::decode(bytes).expect("decodes"),
            read_only,
        }
    }
}

struct Opened {
    window: AnyWindowHandle,
    view: Entity<DiffWindow>,
    finished: Finished,
}

fn open_with(cx: &mut TestAppContext, files: &Files, read_only: [bool; 2]) -> Opened {
    open_files(cx, files.file(Side::Left, read_only[0]), files.file(Side::Right, read_only[1]))
}

fn open_files(cx: &mut TestAppContext, left: DiffFile, right: DiffFile) -> Opened {
    open_files_with(cx, left, right, &DiffSettings::default())
}

fn open_files_with(
    cx: &mut TestAppContext,
    left: DiffFile,
    right: DiffFile,
    settings: &DiffSettings,
) -> Opened {
    let finished = cx.update(|cx| {
        common::init(cx);
        Finished::install(cx)
    });
    let settings = settings.clone();
    let (window, view) =
        common::open_rendered(cx, |cx| merge_app::diff_window::open(left, right, settings, cx));
    Opened { window, view, finished }
}

fn open(cx: &mut TestAppContext, files: &Files) -> Opened {
    open_with(cx, files, [false, false])
}

/// The size the window opened at.
fn window_size(cx: &mut TestAppContext, o: &Opened) -> Size<Pixels> {
    act(cx, o.window, |window, _| window.bounds().size)
}

#[gpui_kit::test]
fn the_window_opens_at_1400_by_900_by_default(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\n", "b\n"));
    assert_eq!(window_size(cx, &o), size(px(1400.), px(900.)));
}

#[gpui_kit::test]
fn the_window_opens_at_the_settings_size_and_no_taller_than_its_display(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let open_at = |cx: &mut TestAppContext, window_size| {
        let settings = DiffSettings { window_size, ..DiffSettings::default() };
        open_files_with(
            cx,
            files.file(Side::Left, false),
            files.file(Side::Right, false),
            &settings,
        )
    };
    let o = open_at(cx, size(px(1024.), px(768.)));
    assert_eq!(window_size(cx, &o), size(px(1024.), px(768.)));
    // GPUI's test display is 1920 × 1080.
    let o = open_at(cx, size(px(1000.), px(2000.)));
    assert_eq!(window_size(cx, &o), size(px(1000.), px(1080.)));
}

/// Click into `side`'s pane, put the caret at `at` and type `text`.
fn type_at(cx: &mut TestAppContext, o: &Opened, side: Side, at: usize, text: &str) {
    act(cx, o.window, |window, cx| window.click(pane_id(side), cx));
    o.view.update(cx, |view, cx| {
        view.editor(side).update(cx, |state, cx| state.set_selected_range(at..at, cx));
    });
    act(cx, o.window, |window, cx| window.input(text, cx));
}

fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
    act(cx, o.window, |window, cx| window.press(key, cx));
}

/// Save, and let the writes land.
fn save(cx: &mut TestAppContext, o: &Opened) {
    press(cx, o, "secondary-s");
    cx.run_until_parked();
}

/// The core's text and the editor's text of `side`.
fn texts(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> (String, String) {
    cx.read(|cx| {
        let view = view.read(cx);
        (view.document().text(side).to_string(), view.editor(side).read(cx).text().to_string())
    })
}

fn regions(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> Vec<Region2> {
    cx.read(|cx| view.read(cx).document().regions().to_vec())
}

fn computing(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> bool {
    cx.read(|cx| view.read(cx).computing())
}

fn status(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> String {
    cx.read(|cx| view.read(cx).status_text().to_string())
}

fn title(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> String {
    cx.read(|cx| view.read(cx).title(side).to_string())
}

fn region(kind: Kind2, left: std::ops::Range<usize>, right: std::ops::Range<usize>) -> Region2 {
    Region2 { kind, left, right }
}

#[gpui_kit::test]
fn the_panes_show_both_files_and_their_names(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\n", "a\nc\n");
    let o = open(cx, &files);
    assert_eq!(texts(cx, &o.view, Side::Left).1, "a\nb\n");
    assert_eq!(texts(cx, &o.view, Side::Right).1, "a\nc\n");
    assert_eq!(title(cx, &o.view, Side::Left), files.path(Side::Left).display().to_string());
    assert_eq!(status(cx, &o.view), "no repo · 1 difference · whitespace significant");
}

#[gpui_kit::test]
fn the_status_names_the_repository_before_and_after_a_recompute(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "a\nc\n");
    let settings = DiffSettings { repo: Some(RepoKind::Git), ..DiffSettings::default() };
    let o = open_files_with(
        cx,
        files.file(Side::Left, false),
        files.file(Side::Right, false),
        &settings,
    );
    assert_eq!(status(cx, &o.view), "git repo · 1 difference · whitespace significant");
    type_at(cx, &o, Side::Left, "a\n".len(), "c\n");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(
        status(cx, &o.view),
        "git repo · 0 differences · whitespace significant",
        "the recompute keeps the repository"
    );
}

/// `diff PATH`: the left side is a revision, the right the working-copy file (spec §6.1).
fn open_revision(cx: &mut TestAppContext, files: &Files, left: &str, title: &str) -> Opened {
    let revision = DiffFile::revision(Text::decode(left.as_bytes()).expect("decodes"), title);
    open_files(cx, revision, files.file(Side::Right, false))
}

#[gpui_kit::test]
fn a_revision_side_shows_its_title_and_refuses_typing(cx: &mut TestAppContext) {
    let files = Files::new("unused\n", "a\nc\n");
    let o = open_revision(cx, &files, "a\nb\n", "main");
    assert_eq!(texts(cx, &o.view, Side::Left).1, "a\nb\n");
    assert_eq!(title(cx, &o.view, Side::Left), "main");
    type_at(cx, &o, Side::Left, 0, "x");
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\nb\n");
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "nothing copies into a revision");
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Right));
    let editor = cx.read(|cx| o.view.read(cx).editor(Side::Left).entity_id());
    assert_eq!(named(cx, o.window, ("input", editor)).1.as_deref(), Some("Left: main"));
}

#[gpui_kit::test]
fn a_revision_side_ignores_disk_changes_and_saves_only_the_file(cx: &mut TestAppContext) {
    let files = Files::new("on disk\n", "a\n");
    // Titled with a real file's path, which the side must never read or write.
    let named_like_a_file = files.path(Side::Left).display().to_string();
    let o = open_revision(cx, &files, "a\n", &named_like_a_file);
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt());
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\n");
    type_at(cx, &o, Side::Right, 0, "z");
    save(cx, &o);
    assert_eq!(files.read(Side::Right), "za\n");
    assert_eq!(files.read(Side::Left), "on disk\n");
}

#[gpui_kit::test]
fn typing_edits_that_side_in_the_core(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\n", "a\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 0, "x");
    assert_eq!(texts(cx, &o.view, Side::Right), ("xa\nc\n".to_owned(), "xa\nc\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\nb\n");
    let expected = files.path(Side::Right).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Right), expected);
}

#[gpui_kit::test]
fn a_newline_typed_in_a_crlf_file_takes_its_ending(cx: &mut TestAppContext) {
    let files = Files::new("a\r\nb\r\n", "a\r\nb\r\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x\n");
    assert_eq!(
        texts(cx, &o.view, Side::Left),
        ("x\r\na\r\nb\r\n".to_owned(), "x\r\na\r\nb\r\n".to_owned())
    );
}

#[gpui_kit::test]
fn regions_recompute_once_typing_pauses(cx: &mut TestAppContext) {
    // a / a b: one insertion. Typing "b\n" at the end of left makes the files equal.
    let files = Files::new("a\n", "a\nb\n");
    assert_eq!(JUST_BEFORE + ONE_MS, DIFF_DEBOUNCE, "100 ms, from the spec");
    let o = open(cx, &files);
    let before = vec![region(Kind2::Unchanged, 0..1, 0..1), region(Kind2::Changed, 1..1, 1..2)];
    assert_eq!(regions(cx, &o.view), before);
    type_at(cx, &o, Side::Left, 2, "b");
    wait(cx, JUST_BEFORE);
    // A second edit restarts the wait.
    act(cx, o.window, |window, cx| window.input("\n", cx));
    wait(cx, JUST_BEFORE);
    assert_eq!(regions(cx, &o.view), before, "not 100 ms after the last edit");
    wait(cx, ONE_MS);
    assert_eq!(regions(cx, &o.view), [region(Kind2::Unchanged, 0..2, 0..2)]);
    assert_eq!(status(cx, &o.view), "no repo · 0 differences · whitespace significant");
}

#[gpui_kit::test]
fn an_edit_while_a_diff_runs_keeps_it_and_diffs_again_once_typing_pauses(cx: &mut TestAppContext) {
    // a / a b. Typing "b" makes left a b without a newline; "\n" then makes the files equal.
    let files = Files::new("a\n", "a\nb\n");
    let o = open(cx, &files);
    let before = vec![region(Kind2::Unchanged, 0..1, 0..1), region(Kind2::Changed, 1..1, 1..2)];
    type_at(cx, &o, Side::Left, 2, "b");
    run_to_a_diff(cx, &o);
    type_at(cx, &o, Side::Left, 3, "\n");
    assert!(computing(cx, &o.view), "the edit leaves the running diff alone");
    cx.run_until_parked();
    assert!(!computing(cx, &o.view));
    assert_eq!(regions(cx, &o.view), before, "the diff of the older text is dropped");
    wait(cx, JUST_BEFORE);
    assert_eq!(regions(cx, &o.view), before, "the next diff waits for a pause");
    wait(cx, ONE_MS);
    assert_eq!(regions(cx, &o.view), [region(Kind2::Unchanged, 0..2, 0..2)]);
}

#[gpui_kit::test]
fn a_navigation_waiting_on_a_stale_diff_runs_after_the_next_one(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "y");
    run_to_a_diff(cx, &o);
    // Left becomes ya b xc: the diff running knows only the y.
    type_at(cx, &o, Side::Left, 5, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    // No clock advance: a waiting navigation does not wait out the debounce.
    cx.run_until_parked();
    // Line 2 starts at left byte 5 (ya b) and right byte 4 (a b).
    assert_eq!(carets(cx, &o.view), (5, 4));
}

/// Start a recompute without the debounce, through a navigation, and run tasks one at a
/// time until its diff runs and has not landed.
fn run_to_a_diff(cx: &mut TestAppContext, o: &Opened) {
    cx.run_until_parked();
    focus_at(cx, o, Side::Left, 0);
    press(cx, o, "secondary-down");
    while !computing(cx, &o.view) {
        assert!(cx.executor().tick(), "the recompute reaches its diff");
    }
}

#[gpui_kit::test]
fn undo_and_redo_act_on_the_focused_side(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    type_at(cx, &o, Side::Right, 0, "y");
    act(cx, o.window, |window, cx| {
        window.click(pane_id(Side::Left), cx);
    });
    press(cx, &o, "secondary-z");
    assert_eq!(texts(cx, &o.view, Side::Left), ("a\n".to_owned(), "a\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Right).0, "yb\n");
    press(cx, &o, "secondary-shift-z");
    assert_eq!(texts(cx, &o.view, Side::Left), ("xa\n".to_owned(), "xa\n".to_owned()));
    act(cx, o.window, |window, cx| {
        window.click(pane_id(Side::Right), cx);
    });
    press(cx, &o, "secondary-z");
    assert_eq!(texts(cx, &o.view, Side::Right), ("b\n".to_owned(), "b\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Left).0, "xa\n");
}

#[gpui_kit::test]
fn a_read_only_side_refuses_typing(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open_with(cx, &files, [true, false]);
    type_at(cx, &o, Side::Left, 0, "x");
    assert_eq!(texts(cx, &o.view, Side::Left), ("a\n".to_owned(), "a\n".to_owned()));
    type_at(cx, &o, Side::Right, 0, "y");
    assert_eq!(texts(cx, &o.view, Side::Right).0, "yb\n");
    // The editor itself refuses, so no edit reaches the core to be turned back.
    let read_only = cx.read(|cx| {
        let view = o.view.read(cx);
        SIDES_OF_TEST.map(|side| view.editor(side).read(cx).presentation().is_readonly())
    });
    assert_eq!(read_only, [true, false]);
}

#[gpui_kit::test]
fn save_writes_only_the_edited_side_and_stays_open(cx: &mut TestAppContext) {
    let files = Files::new("a\r\nb\r\n", "a\nc\n");
    let o = open(cx, &files);
    // Left changes on disk; left has no edits, so saving must not overwrite it.
    std::fs::write(files.path(Side::Left), "on disk\n").expect("left");
    type_at(cx, &o, Side::Right, 0, "x");
    save(cx, &o);
    assert_eq!(files.read(Side::Right), "xa\nc\n");
    assert_eq!(files.read(Side::Left), "on disk\n");
    assert_eq!(o.finished.codes(), []);
    assert_eq!(title(cx, &o.view, Side::Right), files.path(Side::Right).display().to_string());
}

#[gpui_kit::test]
fn save_keeps_a_utf16_file_utf16(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "a\n");
    std::fs::write(files.path(Side::Right), utf16("b\n")).expect("right");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 0, "x");
    save(cx, &o);
    assert_eq!(std::fs::read(files.path(Side::Right)).expect("readable"), utf16("xb\n"));
}

/// Make sure that the alert shown tells that the write of `path` failed.
fn assert_cannot_save(cx: &TestAppContext, path: &Path) {
    let (message, detail) = cx.pending_prompt().expect("an alert");
    assert_eq!(message, CANNOT_SAVE);
    // The rest of the detail is the operating system's own text.
    let start = format!("cannot write {}: ", path.display());
    assert!(detail.starts_with(&start), "{detail}");
}

#[gpui_kit::test]
fn a_failed_save_says_why_and_keeps_the_edits(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 0, "x");
    // A directory where the file was: the write's rename cannot replace it.
    std::fs::remove_file(files.path(Side::Right)).expect("removed");
    std::fs::create_dir(files.path(Side::Right)).expect("a directory");
    save(cx, &o);
    assert_cannot_save(cx, &files.path(Side::Right));
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(o.finished.codes(), []);
    assert_eq!(texts(cx, &o.view, Side::Right).0, "xb\n");
    let expected = files.path(Side::Right).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Right), expected);
}

#[gpui_kit::test]
fn a_failed_save_on_closing_keeps_the_window_open(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 0, "x");
    std::fs::remove_file(files.path(Side::Right)).expect("removed");
    std::fs::create_dir(files.path(Side::Right)).expect("a directory");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(SAVE);
    cx.run_until_parked();
    assert_cannot_save(cx, &files.path(Side::Right));
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(o.finished.codes(), []);
    assert_eq!(texts(cx, &o.view, Side::Right).0, "xb\n");
}

#[gpui_kit::test]
fn closing_without_edits_exits_with_0(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    press(cx, &o, "secondary-w");
    assert!(!cx.has_pending_prompt());
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn closing_with_edits_asks_and_keep_editing_stays(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(KEEP_EDITING);
    cx.run_until_parked();
    assert_eq!(o.finished.codes(), []);
    assert_eq!(files.read(Side::Left), "a\n");
}

#[gpui_kit::test]
fn closing_with_edits_and_discard_writes_nothing(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
    assert_eq!(files.read(Side::Left), "a\n");
}

#[gpui_kit::test(iterations = 20)]
fn closing_with_discard_waits_for_a_save_already_running(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    // Left's file as it is when the window finishes.
    let on_finish = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&on_finish);
    let left = files.path(Side::Left);
    cx.update(|cx| {
        cx.set_global(merge_app::Finish::new(move |code, _| {
            let text = std::fs::read_to_string(&left).expect("left reads");
            record.borrow_mut().push((code, text));
        }));
    });
    press(cx, &o, "secondary-s");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert_eq!(*on_finish.borrow(), [(ExitCode::Resolved, "xa\n".to_owned())]);
}

#[gpui_kit::test(iterations = 20)]
fn closing_with_discard_stays_open_when_the_running_save_fails(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 0, "x");
    // A directory where the file was: the write's rename cannot replace it.
    std::fs::remove_file(files.path(Side::Right)).expect("removed");
    std::fs::create_dir(files.path(Side::Right)).expect("a directory");
    press(cx, &o, "secondary-s");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(DISCARD);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "an alert says why");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(o.finished.codes(), []);
    let expected = files.path(Side::Right).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Right), expected);
}

#[gpui_kit::test]
fn a_save_that_succeeds_after_one_that_failed_lets_close_exit(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 0, "x");
    std::fs::remove_file(files.path(Side::Right)).expect("removed");
    std::fs::create_dir(files.path(Side::Right)).expect("a directory");
    save(cx, &o);
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    std::fs::remove_dir(files.path(Side::Right)).expect("the directory goes");
    save(cx, &o);
    press(cx, &o, "secondary-w");
    cx.run_until_parked();
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
    assert_eq!(files.read(Side::Right), "xb\n");
}

#[gpui_kit::test]
fn closing_with_edits_and_save_writes_then_exits(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(SAVE);
    cx.run_until_parked();
    assert_eq!(files.read(Side::Left), "xa\n");
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn save_and_exit_writes_without_asking_then_exits(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-q");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(files.read(Side::Left), "xa\n");
    assert_eq!(files.read(Side::Right), "b\n");
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn save_and_exit_stays_open_for_an_edit_made_during_the_write(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-q");
    type_at(cx, &o, Side::Left, 0, "y");
    cx.run_until_parked();
    assert_eq!(files.read(Side::Left), "xa\n");
    assert_eq!(texts(cx, &o.view, Side::Left), ("yxa\n".to_owned(), "yxa\n".to_owned()));
    assert_eq!(o.finished.codes(), []);
    let expected = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), expected);
    press(cx, &o, "secondary-q");
    cx.run_until_parked();
    assert_eq!(files.read(Side::Left), "yxa\n");
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn save_and_exit_waits_for_a_save_asked_for_after_it(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    // Right's file as it is when the window finishes.
    let on_finish = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&on_finish);
    let right = files.path(Side::Right);
    cx.update(|cx| {
        cx.set_global(merge_app::Finish::new(move |code, _| {
            let text = std::fs::read_to_string(&right).expect("right reads");
            record.borrow_mut().push((code, text));
        }));
    });
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-q");
    type_at(cx, &o, Side::Right, 0, "y");
    press(cx, &o, "secondary-s");
    cx.run_until_parked();
    assert_eq!(files.read(Side::Left), "xa\n");
    assert_eq!(*on_finish.borrow(), [(ExitCode::Resolved, "yb\n".to_owned())]);
}

#[gpui_kit::test]
fn save_and_exit_that_fails_alerts_and_stays_open(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    std::fs::remove_dir_all(files.path(Side::Left).parent().expect("a parent")).expect("removed");
    press(cx, &o, "secondary-q");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "an alert says why");
    assert_eq!(o.finished.codes(), []);
}

#[gpui_kit::test]
fn undo_to_the_saved_text_still_counts_as_an_edit(cx: &mut TestAppContext) {
    // The marker tracks saves, not content: undo after a save leaves the side unsaved.
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    save(cx, &o);
    press(cx, &o, "secondary-z");
    let expected = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), expected);
    save(cx, &o);
    assert_eq!(files.read(Side::Left), "a\n");
}

/// Tell the window that `side`'s file changed on disk, as its watcher does.
fn disk_changed(cx: &mut TestAppContext, o: &Opened, side: Side) {
    let view = o.view.clone();
    act(cx, o.window, |window, cx| {
        view.update(cx, |view, cx| view.disk_changed(side, window, cx));
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_pane_without_edits_reloads_a_change_on_disk(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "a\nb\n");
    let o = open(cx, &files);
    std::fs::write(files.path(Side::Left), "a\nb\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt());
    assert_eq!(texts(cx, &o.view, Side::Left), ("a\nb\n".to_owned(), "a\nb\n".to_owned()));
    let path = files.path(Side::Left).display().to_string();
    assert_eq!(title(cx, &o.view, Side::Left), path);
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(status(cx, &o.view), "no repo · 0 differences · whitespace significant");
}

#[gpui_kit::test]
fn a_change_on_disk_is_read_off_the_ui_thread(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    std::fs::write(files.path(Side::Left), "a\nb\n").expect("left");
    let view = o.view.clone();
    act(cx, o.window, |window, cx| {
        view.update(cx, |view, cx| view.disk_changed(Side::Left, window, cx));
    });
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\n", "not read yet");
    cx.run_until_parked();
    assert_eq!(texts(cx, &o.view, Side::Left), ("a\nb\n".to_owned(), "a\nb\n".to_owned()));
}

#[gpui_kit::test]
fn a_pane_with_edits_asks_and_reload_takes_the_disk(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    std::fs::write(files.path(Side::Left), "new\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(RELOAD);
    cx.run_until_parked();
    assert_eq!(texts(cx, &o.view, Side::Left), ("new\n".to_owned(), "new\n".to_owned()));
    let path = files.path(Side::Left).display().to_string();
    assert_eq!(title(cx, &o.view, Side::Left), path);
}

#[gpui_kit::test]
fn keep_mine_keeps_the_edits_and_the_marker(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    std::fs::write(files.path(Side::Left), "new\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    cx.simulate_prompt_answer(KEEP_MINE);
    cx.run_until_parked();
    assert_eq!(texts(cx, &o.view, Side::Left).0, "xa\n");
    let expected = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), expected);
    assert_eq!(files.read(Side::Left), "new\n");
}

#[gpui_kit::test]
fn a_second_change_while_asking_asks_once(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    std::fs::write(files.path(Side::Left), "new\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    std::fs::write(files.path(Side::Left), "newer\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    cx.simulate_prompt_answer(RELOAD);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "one prompt for both changes");
    assert_eq!(texts(cx, &o.view, Side::Left).0, "newer\n");
}

#[gpui_kit::test]
fn the_windows_own_save_changes_nothing(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    save(cx, &o);
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt());
    // A reload would have dropped the history.
    press(cx, &o, "secondary-z");
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\n");
}

#[gpui_kit::test]
fn a_save_in_flight_is_the_windows_own_until_it_fails(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-s");
    // The watcher can report the write before its result arrives.
    let own = |cx: &mut TestAppContext, text| {
        cx.read(|cx| o.view.read(cx).is_own_write(Side::Left, text))
    };
    assert!(own(cx, "xa\n"), "own while the write runs");
    assert!(!own(cx, "a\n"));
    cx.run_until_parked();
    assert!(own(cx, "xa\n"), "own once it lands");
    // A write that fails is not the window's.
    std::fs::remove_file(files.path(Side::Left)).expect("removed");
    std::fs::create_dir(files.path(Side::Left)).expect("a directory in its place");
    type_at(cx, &o, Side::Left, 0, "y");
    save(cx, &o);
    assert!(cx.has_pending_prompt(), "the save failed");
    assert!(!own(cx, "yxa\n"));
}

#[gpui_kit::test]
fn a_file_gone_from_disk_is_left_as_it_is(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    std::fs::remove_file(files.path(Side::Left)).expect("removed");
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt());
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\n");
}

/// The label of `side`'s banner for a failed reload, if it shows.
fn read_banner(cx: &mut TestAppContext, o: &Opened, side: Side) -> Option<String> {
    act(cx, o.window, |window, cx| {
        window.render_frame(cx);
        window.try_find(read_failed_banner_id(side)).map(|banner| {
            assert_eq!(banner.role(), Some(Role::Alert));
            banner.label().map_or_else(String::new, str::to_owned)
        })
    })
}

/// One byte past a one-MiB limit.
const PAST_ONE_MIB: usize = 1_048_577;

#[gpui_kit::test]
fn a_reload_past_the_byte_limit_shows_a_banner_and_keeps_the_edits(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let settings =
        DiffSettings { limit: ByteLimit::from_mib(1).expect("one MiB"), ..DiffSettings::default() };
    let o = open_files_with(
        cx,
        files.file(Side::Left, false),
        files.file(Side::Right, false),
        &settings,
    );
    type_at(cx, &o, Side::Left, 0, "x");
    std::fs::write(files.path(Side::Left), "z".repeat(PAST_ONE_MIB)).expect("left");
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt());
    assert_eq!(texts(cx, &o.view, Side::Left), ("xa\n".to_owned(), "xa\n".to_owned()));
    let path = files.path(Side::Left).display().to_string();
    assert_eq!(title(cx, &o.view, Side::Left), path.clone() + MODIFIED);
    let expected = format!(
        "left.txt could not be reloaded, so its pane keeps its text: cannot read {path}: \
         The file holds 1048577 bytes or more, past the 1 MiB limit set by max-file-size-mib."
    );
    assert_eq!(read_banner(cx, &o, Side::Left), Some(expected));
    assert_eq!(read_banner(cx, &o, Side::Right), None, "the other side read nothing");
}

#[gpui_kit::test]
fn a_later_reload_clears_the_banner(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    std::fs::remove_file(files.path(Side::Right)).expect("removed");
    std::fs::create_dir(files.path(Side::Right)).expect("a directory in its place");
    disk_changed(cx, &o, Side::Right);
    assert!(read_banner(cx, &o, Side::Right).is_some_and(|text| text.starts_with("right.txt ")));
    assert_eq!(texts(cx, &o.view, Side::Right).0, "b\n");
    std::fs::remove_dir(files.path(Side::Right)).expect("directory removed");
    std::fs::write(files.path(Side::Right), "c\n").expect("right");
    disk_changed(cx, &o, Side::Right);
    assert_eq!(texts(cx, &o.view, Side::Right).0, "c\n");
    assert_eq!(read_banner(cx, &o, Side::Right), None);
}

#[gpui_kit::test]
fn a_later_read_of_the_panes_own_text_clears_the_banner(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    std::fs::remove_file(files.path(Side::Left)).expect("removed");
    disk_changed(cx, &o, Side::Left);
    assert!(read_banner(cx, &o, Side::Left).is_some());
    std::fs::write(files.path(Side::Left), "xa\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt(), "the file holds the pane's text");
    assert_eq!(read_banner(cx, &o, Side::Left), None);
}

#[gpui_kit::test]
fn a_reload_takes_the_files_new_encoding(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    std::fs::write(files.path(Side::Right), utf16("c\n")).expect("right");
    disk_changed(cx, &o, Side::Right);
    type_at(cx, &o, Side::Right, 0, "x");
    save(cx, &o);
    assert_eq!(std::fs::read(files.path(Side::Right)).expect("readable"), utf16("xc\n"));
}

#[gpui_kit::test]
fn the_same_text_in_a_new_encoding_reloads(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    std::fs::write(files.path(Side::Right), utf16("b\n")).expect("right");
    disk_changed(cx, &o, Side::Right);
    type_at(cx, &o, Side::Right, 0, "x");
    save(cx, &o);
    assert_eq!(std::fs::read(files.path(Side::Right)).expect("readable"), utf16("xb\n"));
}

#[gpui_kit::test]
fn a_reload_keeps_the_caret_on_its_line_as_lines_arrive_above(cx: &mut TestAppContext) {
    let files = Files::new("a\nbcd\n", "a\nbcd\n");
    let o = open(cx, &files);
    // After "bc".
    focus_at(cx, &o, Side::Left, 4);
    std::fs::write(files.path(Side::Left), "x\ny\na\nbcd\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    // "x\ny\na\n" is 6 bytes; the caret stays after "bc".
    assert_eq!(carets(cx, &o.view).0, 8);
}

#[gpui_kit::test]
fn a_reload_puts_a_caret_on_a_changed_line_at_the_start_of_the_change(cx: &mut TestAppContext) {
    let files = Files::new("a\nbcd\ne\n", "a\n");
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 4);
    std::fs::write(files.path(Side::Left), "a\nzz\nyy\ne\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    assert_eq!(carets(cx, &o.view).0, 2);
}

#[gpui_kit::test]
fn a_reload_after_keep_mine_maps_the_caret_from_the_edited_text(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\n", "a\n");
    let o = open(cx, &files);
    // "a\nqb\n" with the caret after "q".
    type_at(cx, &o, Side::Left, 2, "q");
    std::fs::write(files.path(Side::Left), "n\na\nqb\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    cx.simulate_prompt_answer(RELOAD);
    cx.run_until_parked();
    assert_eq!(carets(cx, &o.view).0, 5);
}

/// Lines the file gains above the view in the reload tests.
const ARRIVING: usize = 10;
/// Where the reload tests scroll to, in lines.
const SCROLLED: usize = 50;

#[gpui_kit::test]
fn a_reload_keeps_the_view_on_the_lines_it_showed(cx: &mut TestAppContext) {
    let files = Files::new(&numbered(0), &numbered(0));
    let o = open(cx, &files);
    let (_, _, line) = scroll_tops(cx, &o.view);
    wheel(cx, &o, Side::Left, line * to_f32(SCROLLED));
    let arriving = "new\n".repeat(ARRIVING);
    std::fs::write(files.path(Side::Left), arriving + &numbered(0)).expect("left");
    disk_changed(cx, &o, Side::Left);
    settle_scroll(cx, o.window);
    let kept = line * to_f32(SCROLLED + ARRIVING);
    assert_eq!(scroll_tops(cx, &o.view).0, kept, "l50 stays at the top of the left pane");
    // The recompute gives the right pane spacers for the new lines; l50 stays put on both.
    wait(cx, DIFF_DEBOUNCE);
    settle_scroll(cx, o.window);
    assert_eq!(scroll_tops(cx, &o.view), (kept, kept, line));
}

#[gpui_kit::test]
fn a_reload_that_drops_lines_above_keeps_the_view_once_the_panes_level(cx: &mut TestAppContext) {
    let files = Files::new(&numbered(0), &numbered(0));
    let o = open(cx, &files);
    let (_, _, line) = scroll_tops(cx, &o.view);
    wheel(cx, &o, Side::Left, line * to_f32(SCROLLED));
    std::fs::write(files.path(Side::Left), numbered(ARRIVING)).expect("left");
    disk_changed(cx, &o, Side::Left);
    settle_scroll(cx, o.window);
    let early = line * to_f32(SCROLLED - ARRIVING);
    assert_eq!(scroll_tops(cx, &o.view).0, early, "l50 is the left's line 40 until it levels");
    // The recompute gives the left pane spacers for the lines it lost: l50 is back on row 50.
    wait(cx, DIFF_DEBOUNCE);
    settle_scroll(cx, o.window);
    let kept = line * to_f32(SCROLLED);
    assert_eq!(scroll_tops(cx, &o.view), (kept, kept, line));
}

#[gpui_kit::test]
fn a_reload_below_the_view_leaves_it_where_it_was(cx: &mut TestAppContext) {
    let files = Files::new(&numbered(0), &numbered(0));
    let o = open(cx, &files);
    let (_, _, line) = scroll_tops(cx, &o.view);
    wheel(cx, &o, Side::Left, line * to_f32(SCROLLED));
    std::fs::write(files.path(Side::Left), numbered(0) + "tail\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    wait(cx, DIFF_DEBOUNCE);
    settle_scroll(cx, o.window);
    let kept = line * to_f32(SCROLLED);
    assert_eq!(scroll_tops(cx, &o.view), (kept, kept, line));
}

#[expect(clippy::cast_precision_loss, reason = "line counts in these tests are tiny")]
fn to_f32(n: usize) -> f32 {
    n as f32
}

/// Regions of these files: 0 a, 1 b→B, 2 c, 3 d→(none), 4 e. Bytes: left lines start at
/// 0 2 4 6 8, right lines at 0 2 4 6.
const FIVE_LEFT: &str = "a\nb\nc\nd\ne\n";
const FIVE_RIGHT: &str = "a\nB\nc\ne\n";

fn carets(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> (usize, usize) {
    cx.read(|cx| {
        let view = view.read(cx);
        let caret = |side| view.editor(side).read(cx).cursor();
        (caret(Side::Left), caret(Side::Right))
    })
}

/// Focus `side`'s pane with the caret at `at`.
fn focus_at(cx: &mut TestAppContext, o: &Opened, side: Side, at: usize) {
    act(cx, o.window, |window, cx| window.click(pane_id(side), cx));
    o.view.update(cx, |view, cx| {
        view.editor(side).update(cx, |state, cx| state.set_selected_range(at..at, cx));
    });
}

#[gpui_kit::test]
fn next_and_previous_difference_move_both_carets(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6), "no change after the last");
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2), "no change before the first");
}

/// `m1 m2` moves below `a b c`, among new lines `n` and `o`. Regions: 0 the deletion of
/// `m1 m2`, 1 `a b c`, 2 the insertion of `n m1 m2 o`. Left lines start at 0 3 6 8 10 12,
/// right lines at 0 2 4 6 8 11 14 16.
const MOVED_LEFT: &str = "m1\nm2\na\nb\nc\n";
const MOVED_RIGHT: &str = "a\nb\nc\nn\nm1\nm2\no\n";

fn click_gutter_mark(cx: &mut TestAppContext, o: &Opened, side: Side, line: usize) {
    o.view.update(cx, |view, cx| {
        view.editor(side).update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::GutterMarkClick { line });
        });
    });
    cx.run_until_parked();
}

fn char_marks(cx: &mut TestAppContext, o: &Opened, side: Side) -> Vec<Range<usize>> {
    cx.read(|cx| o.view.read(cx).mark_ranges(side, cx))
}

#[gpui_kit::test]
fn the_characters_that_differ_are_marked_in_each_pane(cx: &mut TestAppContext) {
    // "a\n" is 2 bytes and "let " 4, so the name sits at byte 6 and the value at 10.
    let o = open(cx, &Files::new("a\nlet x = 1;\n", "a\nlet y = 2;\n"));
    cx.run_until_parked();
    assert_eq!(char_marks(cx, &o, Side::Left), [6..7, 10..11]);
    assert_eq!(char_marks(cx, &o, Side::Right), [6..7, 10..11]);
}

#[gpui_kit::test]
fn the_marks_follow_an_edit_once_the_regions_are_recomputed(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nlet x = 1;\n", "a\nlet y = 2;\n"));
    cx.run_until_parked();
    type_at(cx, &o, Side::Right, 2, "q");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(char_marks(cx, &o, Side::Left), [6..7, 10..11]);
    assert_eq!(char_marks(cx, &o, Side::Right), [2..3, 7..8, 11..12]);
}

#[gpui_kit::test]
fn unchanged_lines_and_whole_inserted_lines_get_no_marks(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nb\n", "a\nb\nnew line\n"));
    cx.run_until_parked();
    assert_eq!(char_marks(cx, &o, Side::Left), Vec::<Range<usize>>::new());
    assert_eq!(char_marks(cx, &o, Side::Right), Vec::<Range<usize>>::new());
}

#[gpui_kit::test]
fn a_moved_block_has_its_own_band_at_each_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    let bands = |cx: &mut TestAppContext, side| cx.read(|cx| o.view.read(cx).band_ranges(side, cx));
    assert_eq!(bands(cx, Side::Left), [0..6]);
    assert_eq!(bands(cx, Side::Right), [6..8, 8..14, 14..16]);
}

#[gpui_kit::test]
fn a_click_on_a_move_mark_goes_to_the_other_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    focus_at(cx, &o, Side::Left, 0);
    click_gutter_mark(cx, &o, Side::Left, 1);
    assert_eq!(carets(cx, &o.view), (12, 8), "the left caret at region 2, the right on m1");
    click_gutter_mark(cx, &o, Side::Right, 4);
    assert_eq!(carets(cx, &o.view), (0, 0), "back at the start of region 0");
    act(cx, o.window, |window, cx| window.input("z", cx));
    assert_eq!(texts(cx, &o.view, Side::Left).0, format!("z{MOVED_LEFT}"), "the focus follows");
    assert_eq!(texts(cx, &o.view, Side::Right).0, MOVED_RIGHT);
}

#[gpui_kit::test]
fn a_click_beside_lines_no_move_holds_does_nothing(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    focus_at(cx, &o, Side::Right, 6);
    click_gutter_mark(cx, &o, Side::Right, 3);
    click_gutter_mark(cx, &o, Side::Right, 6);
    click_gutter_mark(cx, &o, Side::Left, 2);
    assert_eq!(carets(cx, &o.view), (0, 6));
}

/// The pill over `side`'s end of the move from region 0, if it shows.
fn move_pill(cx: &mut TestAppContext, o: &Opened, side: Side) -> Option<gpui_kit::Bounds<Pixels>> {
    let mut bounds = None;
    act(cx, o.window, |window, _| {
        bounds = window.try_find(move_pill_id(side, RegionIx::new(0))).map(|pill| pill.bounds());
    });
    bounds
}

#[gpui_kit::test]
fn each_end_of_a_move_shows_a_pill_naming_the_other_ends_line(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    assert_eq!(
        named(cx, o.window, move_pill_id(Side::Left, RegionIx::new(0))),
        (Some(Role::Button), Some("Moved block: go to its other end, right line 5".to_owned()))
    );
    assert_eq!(
        named(cx, o.window, move_pill_id(Side::Right, RegionIx::new(0))),
        (Some(Role::Button), Some("Moved block: go to its other end, left line 1".to_owned()))
    );
}

#[gpui_kit::test]
fn a_move_pill_sits_on_its_blocks_first_row_against_the_panes_right_edge(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    let left = move_pill(cx, &o, Side::Left).expect("the left pill shows");
    let right = move_pill(cx, &o, Side::Right).expect("the right pill shows");
    // Region 0 starts on row 0. Region 2 starts on row 5, below right's two spacer rows and
    // `a b c`; `m1` is right line 4, on row 6.
    assert_eq!(left.top(), copy_top(cx, &o, RegionIx::new(0), Side::Right));
    assert_eq!(right.top(), copy_top(cx, &o, RegionIx::new(2), Side::Right) + LINE);
    assert_eq!(left.size.height, LINE);
    let edge = |cx: &mut TestAppContext, side| {
        cx.read(|cx| o.view.read(cx).editor(side).read(cx).input_bounds().right())
    };
    assert_eq!(left.right(), edge(cx, Side::Left) - gpui_kit::px(16.));
    assert_eq!(right.right(), edge(cx, Side::Right) - gpui_kit::px(16.));
}

#[gpui_kit::test]
fn a_click_on_a_move_pill_goes_to_the_other_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    act(cx, o.window, |window, cx| window.click(move_pill_id(Side::Left, RegionIx::new(0)), cx));
    assert_eq!(carets(cx, &o.view), (12, 8), "the left caret at region 2, the right on m1");
    act(cx, o.window, |window, cx| window.click(move_pill_id(Side::Right, RegionIx::new(0)), cx));
    assert_eq!(carets(cx, &o.view), (0, 0), "back at the start of region 0");
}

#[gpui_kit::test]
fn move_pills_hide_while_the_regions_lag_the_text_and_return_after(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    type_at(cx, &o, Side::Left, MOVED_LEFT.len(), "x");
    act(cx, o.window, TestWindowExt::render_frame);
    assert_eq!(move_pill(cx, &o, Side::Left), None);
    assert_eq!(move_pill(cx, &o, Side::Right), None);
    wait(cx, DIFF_DEBOUNCE);
    act(cx, o.window, TestWindowExt::render_frame);
    assert!(move_pill(cx, &o, Side::Left).is_some(), "an edit outside the block keeps the move");
}

#[gpui_kit::test]
fn a_move_pill_scrolled_out_of_view_hides(cx: &mut TestAppContext) {
    // 200 lines after the block push its other end below the window.
    let tail = numbered(0);
    let o = open(cx, &Files::new(&format!("m1\nm2\n{tail}"), &format!("{tail}m1\nm2\n")));
    assert!(move_pill(cx, &o, Side::Left).is_some());
    assert_eq!(move_pill(cx, &o, Side::Right), None);
}

#[gpui_kit::test]
fn the_move_key_goes_from_the_caret_to_the_other_end(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    // Left byte 4 is inside `m2`.
    focus_at(cx, &o, Side::Left, 4);
    press(cx, &o, "secondary-shift-m");
    assert_eq!(carets(cx, &o.view), (12, 8), "the left caret at region 2, the right on m1");
    // The focus is now right; move its caret into `m1`, right byte 9.
    o.view.update(cx, |view, cx| {
        view.editor(Side::Right).update(cx, |state, cx| state.set_selected_range(9..9, cx));
    });
    press(cx, &o, "secondary-shift-m");
    assert_eq!(carets(cx, &o.view), (0, 0), "back at the start of region 0");
}

#[gpui_kit::test]
fn the_move_key_does_nothing_off_a_moved_block(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    // Right byte 6 starts `n`, new but not moved.
    focus_at(cx, &o, Side::Right, 6);
    press(cx, &o, "secondary-shift-m");
    assert_eq!(carets(cx, &o.view), (0, 6));
}

#[gpui_kit::test]
fn a_move_mark_does_nothing_while_the_regions_lag_the_text(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MOVED_LEFT, MOVED_RIGHT));
    type_at(cx, &o, Side::Right, 0, "z\n");
    focus_at(cx, &o, Side::Right, 0);
    click_gutter_mark(cx, &o, Side::Left, 0);
    assert_eq!(carets(cx, &o.view), (0, 0));
}

#[gpui_kit::test]
fn the_bracket_chords_go_to_differences(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-]");
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-]");
    assert_eq!(carets(cx, &o.view), (6, 6));
    press(cx, &o, "secondary-[");
    assert_eq!(carets(cx, &o.view), (2, 2));
}

#[gpui_kit::test]
fn an_empty_region_reached_by_navigation_stays_current(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6));
    // Right byte 6 starts line e, in region 4 by line; the pin keeps region 3 current.
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2));
}

#[gpui_kit::test]
fn a_moved_caret_drops_the_pin(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    // Caret on right line 0: region 0, so the next change is region 1.
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (2, 2));
}

#[gpui_kit::test]
fn navigation_sees_edits_not_yet_recomputed(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    cx.run_until_parked();
    assert_eq!(carets(cx, &o.view), (4, 4));
}

#[gpui_kit::test]
fn navigation_after_an_edit_waits_for_the_recompute_off_the_ui_thread(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    let before = carets(cx, &o.view);
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), before, "no diff ran on the UI thread");
    // No clock advance: navigation does not wait out the debounce.
    cx.run_until_parked();
    assert_eq!(carets(cx, &o.view), (4, 4));
    assert_eq!(
        regions(cx, &o.view),
        [region(Kind2::Unchanged, 0..2, 0..2), region(Kind2::Changed, 2..3, 2..3),]
    );
}

#[gpui_kit::test]
fn navigations_waiting_for_a_recompute_run_in_turn(cx: &mut TestAppContext) {
    // Left becomes a b xc d xe: changes on lines 2 and 4.
    let files = Files::new("a\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 8, "x");
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    cx.run_until_parked();
    // Line 4 starts at left byte 9 (a b xc d) and right byte 8 (a b c d).
    assert_eq!(carets(cx, &o.view), (9, 8));
}

#[gpui_kit::test]
fn an_edit_drops_a_navigation_waiting_for_the_recompute(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 4, "x");
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    type_at(cx, &o, Side::Left, 0, "y");
    wait(cx, DIFF_DEBOUNCE);
    let left = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).cursor());
    assert_eq!(left, 1, "the caret stays after the typed y");
}

pub(crate) const JJ_BANNER: &str = "These are temporary copies from jj diff --tool, deleted after the diff, \
    so they are read-only. To edit the working copy, run triad-merge diff PATH.";
pub(crate) const GIT_BANNER: &str = "These are temporary copies from git difftool, deleted after the diff, \
    so they are read-only. To edit the working copy, run triad-merge diff PATH.";

fn banner(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> Option<String> {
    cx.read(|cx| view.read(cx).banner().map(ToString::to_string))
}

/// Two files in a temporary directory holding `texts`, editable unless `read_only` says.
fn files_in(dir: &Path, texts: [&str; 2], read_only: [bool; 2]) -> [DiffFile; 2] {
    let mut sides = [("left.txt", texts[0], read_only[0]), ("right.txt", texts[1], read_only[1])];
    sides.each_mut().map(|(name, text, read_only)| {
        let path = dir.join(*name);
        std::fs::write(&path, *text).expect("written");
        DiffFile {
            origin: Origin::File(path),
            text: Text::decode(text.as_bytes()).expect("decodes"),
            read_only: *read_only,
        }
    })
}

#[gpui_kit::test]
fn a_temporary_copy_shows_a_banner_naming_its_tool(cx: &mut TestAppContext) {
    for (tool, expected) in [(DiffTool::Jj, JJ_BANNER), (DiffTool::Git, GIT_BANNER)] {
        let dir = tempfile::tempdir().expect("tempdir");
        let [left, right] = files_in(dir.path(), ["a\n", "b\n"], [true, true]);
        let settings = DiffSettings { temporary: Some(tool), ..DiffSettings::default() };
        let view = open_files_with(cx, left, right, &settings).view;
        assert_eq!(banner(cx, &view).as_deref(), Some(expected), "{tool:?}");
    }
}

#[gpui_kit::test]
fn files_the_caller_opened_show_no_banner(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let [left, right] = files_in(dir.path(), ["a\n", "b\n"], [true, false]);
    let view = open_files(cx, left, right).view;
    assert_eq!(banner(cx, &view), None);
}

#[gpui_kit::test]
fn other_files_show_no_banner(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    assert_eq!(banner(cx, &o.view), None);
}

/// `side`'s spacer requests and display row count.
fn rows(
    cx: &mut TestAppContext,
    view: &Entity<DiffWindow>,
    side: Side,
) -> (Vec<(usize, usize)>, usize) {
    cx.read(|cx| {
        let map = view.read(cx).editor(side).read(cx).display_map();
        (common::spacer_rows(map), map.display_row_count())
    })
}

#[gpui_kit::test]
fn the_shorter_side_of_a_change_gets_spacer_rows(cx: &mut TestAppContext) {
    // b against x y: left needs one row above c. Each editor has a last, empty line.
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![(2, 1)], 5));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![], 5));
}

#[gpui_kit::test]
fn spacers_follow_the_regions_once_typing_pauses(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    // A line typed before c levels the change: a b q c against a x y c.
    type_at(cx, &o, Side::Left, 4, "q\n");
    wait(cx, JUST_BEFORE);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![(2, 1)], 6), "not yet");
    wait(cx, ONE_MS);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![], 5));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![], 5));
    // Two more lines on the left: the right is now short by two above c.
    type_at(cx, &o, Side::Left, 6, "r\ns\n");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![], 7));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![(3, 2)], 7));
}

#[gpui_kit::test]
fn an_insertion_at_the_end_puts_spacers_after_the_last_line(cx: &mut TestAppContext) {
    // Left "a" has one line and no newline; right has three.
    let files = Files::new("a", "a\nb\nc");
    let o = open(cx, &files);
    assert_eq!(rows(cx, &o.view, Side::Left), (vec![(1, 2)], 3));
    assert_eq!(rows(cx, &o.view, Side::Right), (vec![], 3));
}

#[gpui_kit::test]
fn the_panes_use_the_default_text_size(cx: &mut TestAppContext) {
    // 10 pt text at 1.5 lines (spec §6.4).
    const DEFAULT_ROW: gpui_kit::Pixels = gpui_kit::px(15.);
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    for side in SIDES_OF_TEST {
        let line = cx.read(|cx| o.view.read(cx).editor(side).read(cx).line_height());
        assert_eq!(line, Some(DEFAULT_ROW), "{side:?}");
    }
}

const SCROLL_LINES: usize = 200;
/// Lines the left has above the right's first line, so the right starts with spacers.
const LEFT_ONLY: usize = 3;

fn numbered(from: usize) -> String {
    use std::fmt::Write as _;
    (from..SCROLL_LINES).fold(String::new(), |mut text, n| {
        writeln!(text, "l{n}").expect("a String takes any write");
        text
    })
}

/// Scroll the pane of `side` down by `by`, and draw until both panes settle.
fn wheel(cx: &mut TestAppContext, o: &Opened, side: Side, by: gpui_kit::Pixels) {
    use gpui_kit::{ScrollDelta, point, px};
    act(cx, o.window, |window, cx| {
        window.scroll(pane_id(side), ScrollDelta::Pixels(point(px(0.), -by)), cx);
    });
    settle_scroll(cx, o.window);
}

/// How far each pane is scrolled down, and the line height.
fn scroll_tops(
    cx: &mut TestAppContext,
    view: &Entity<DiffWindow>,
) -> (gpui_kit::Pixels, gpui_kit::Pixels, gpui_kit::Pixels) {
    cx.read(|cx| {
        let view = view.read(cx);
        let top = |side| -view.editor(side).read(cx).scroll_offset().y;
        let line = view.editor(Side::Left).read(cx).line_height().expect("laid out");
        (top(Side::Left), top(Side::Right), line)
    })
}

#[gpui_kit::test]
fn scrolling_one_pane_scrolls_the_other_to_the_same_row(cx: &mut TestAppContext) {
    let files = Files::new(&numbered(0), &numbered(LEFT_ONLY));
    let o = open(cx, &files);
    let (_, _, line) = scroll_tops(cx, &o.view);
    wheel(cx, &o, Side::Left, line * 10.);
    assert_eq!(scroll_tops(cx, &o.view), (line * 10., line * 10., line));
    wheel(cx, &o, Side::Right, line * 4.);
    assert_eq!(scroll_tops(cx, &o.view), (line * 14., line * 14., line));
    // Back up past the top: both stop at 0.
    wheel(cx, &o, Side::Right, line * -100.);
    assert_eq!(scroll_tops(cx, &o.view).0, gpui_kit::px(0.));
    assert_eq!(scroll_tops(cx, &o.view).1, gpui_kit::px(0.));
}

#[gpui_kit::test]
fn a_caret_that_scrolls_its_pane_scrolls_the_other(cx: &mut TestAppContext) {
    let files = Files::new(&numbered(0), &numbered(LEFT_ONLY));
    let o = open(cx, &files);
    // The right's last line, then one step left so the editor scrolls to the caret.
    let end = numbered(LEFT_ONLY).len();
    focus_at(cx, &o, Side::Right, end);
    press(cx, &o, "left");
    settle_scroll(cx, o.window);
    let (left, right, _) = scroll_tops(cx, &o.view);
    assert_ne!(right, gpui_kit::px(0.), "the right scrolled to its caret");
    assert_eq!(left, right);
}

/// One line, the editors' line height (spec §6.4).
const LINE: gpui_kit::Pixels = gpui_kit::px(15.);

fn copy(cx: &mut TestAppContext, o: &Opened, region: RegionIx, to: Side) {
    act(cx, o.window, |window, cx| {
        window.click(copy_id(region, to), cx);
    });
}

fn has_copy(cx: &mut TestAppContext, o: &Opened, region: RegionIx, to: Side) -> bool {
    let mut found = false;
    act(cx, o.window, |window, _| {
        found = window.try_find(copy_id(region, to)).is_some();
    });
    found
}

/// The top of the copy button of `region` that copies to `to`.
fn copy_top(cx: &mut TestAppContext, o: &Opened, region: RegionIx, to: Side) -> gpui_kit::Pixels {
    let mut top = gpui_kit::px(0.);
    act(cx, o.window, |window, _| {
        top = window.find(copy_id(region, to)).bounds().top();
    });
    top
}

#[gpui_kit::test]
fn copy_to_the_left_takes_the_rights_lines(cx: &mut TestAppContext) {
    // Region 1: b against x y.
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    copy(cx, &o, RegionIx::new(1), Side::Left);
    let left = texts(cx, &o.view, Side::Left);
    assert_eq!(left, ("a\nx\ny\nc\n".to_owned(), "a\nx\ny\nc\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Right).0, "a\nx\ny\nc\n");
    let left_title = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), left_title);
    let right_title = files.path(Side::Right).display().to_string();
    assert_eq!(title(cx, &o.view, Side::Right), right_title);
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(status(cx, &o.view), "no repo · 0 differences · whitespace significant");
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "no change left to copy");
}

#[gpui_kit::test]
fn copy_to_the_right_takes_the_lefts_lines(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    copy(cx, &o, RegionIx::new(1), Side::Right);
    let right = texts(cx, &o.view, Side::Right);
    assert_eq!(right, ("a\nb\nc\n".to_owned(), "a\nb\nc\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\nb\nc\n");
}

#[gpui_kit::test]
fn undo_reverses_a_copy(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    copy(cx, &o, RegionIx::new(1), Side::Left);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-z");
    let left = texts(cx, &o.view, Side::Left);
    assert_eq!(left, ("a\nb\nc\n".to_owned(), "a\nb\nc\n".to_owned()));
}

#[gpui_kit::test]
fn only_changes_have_copy_buttons_and_never_into_a_read_only_side(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open_with(cx, &files, [true, false]);
    assert!(!has_copy(cx, &o, RegionIx::new(0), Side::Right), "region 0 is unchanged");
    assert!(!has_copy(cx, &o, RegionIx::new(2), Side::Right), "region 2 is unchanged");
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Right));
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "the left is read-only");
}

#[gpui_kit::test]
fn copy_buttons_sit_on_their_regions_first_row(cx: &mut TestAppContext) {
    // Rows: 0 a, 1 b|x (region 1), 2 spacer|y, 3 c, 4 d|D (region 3), 5 e.
    let files = Files::new("a\nb\nc\nd\ne\n", "a\nx\ny\nc\nD\ne\n");
    let o = open(cx, &files);
    let first = copy_top(cx, &o, RegionIx::new(1), Side::Left);
    assert_eq!(first, rows_top(cx, &o.view, Side::Left) + LINE);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Right), first);
    assert_eq!(copy_top(cx, &o, RegionIx::new(3), Side::Left) - first, LINE * 3.);
}

#[gpui_kit::test]
fn copy_buttons_follow_the_scroll(cx: &mut TestAppContext) {
    // A change at line 50: the button moves up by what the panes scroll.
    let mut right = numbered(0);
    right.replace_range(
        right.find("l50\n").expect("line 50")..right.find("l51\n").expect("line 51"),
        "X\n",
    );
    let files = Files::new(&numbered(0), &right);
    let o = open(cx, &files);
    let before = copy_top(cx, &o, RegionIx::new(1), Side::Left);
    wheel(cx, &o, Side::Left, LINE * 10.);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Left), before - LINE * 10.);
}

/// The top of `side`'s first row, unscrolled.
fn rows_top(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> gpui_kit::Pixels {
    cx.read(|cx| view.read(cx).editor(side).read(cx).input_bounds().top())
}

#[gpui_kit::test]
fn an_insertions_button_sits_on_its_first_line_not_the_spacer(cx: &mut TestAppContext) {
    // Region 1 is b, on the right only. The left's spacer sits above its line 1, c.
    let files = Files::new("a\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    let first = rows_top(cx, &o.view, Side::Left);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Left), first + LINE);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Right), first + LINE);
}

#[gpui_kit::test]
fn copy_buttons_wait_for_the_recompute_after_an_edit(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "z");
    act(cx, o.window, TestWindowExt::render_frame);
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "regions lag the text");
    wait(cx, DIFF_DEBOUNCE);
    act(cx, o.window, TestWindowExt::render_frame);
    // za against a is a change now: a b against x y joins it as region 0.
    assert!(has_copy(cx, &o, RegionIx::new(0), Side::Left));
}

#[gpui_kit::test]
fn copy_buttons_off_screen_are_not_built(cx: &mut TestAppContext) {
    const FAR: usize = 150;
    const FAR_LINES: f32 = 150.;
    let mut right = numbered(0);
    let at = right.find(&format!("l{FAR}\n")).expect("line");
    right.insert_str(at, "X\n");
    let files = Files::new(&numbered(0), &right);
    let o = open(cx, &files);
    // The window opens on the far change, so go back to the top first.
    wheel(cx, &o, Side::Left, -LINE * FAR_LINES);
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left));
    wheel(cx, &o, Side::Left, LINE * FAR_LINES);
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Left));
}

#[gpui_kit::test]
fn copy_buttons_are_built_for_each_change_in_view_and_no_other(cx: &mut TestAppContext) {
    // Every even line differs: region 2k is the change on line 2k, region 2k + 1 the line after.
    const TOP: usize = 10;
    let right: String = (0..SCROLL_LINES)
        .map(|n| if n % 2 == 0 { format!("x{n}\n") } else { format!("l{n}\n") })
        .collect();
    let files = Files::new(&numbered(0), &right);
    let o = open(cx, &files);
    let (mut gutter, mut viewport) = (gpui_kit::Bounds::default(), Pixels::ZERO);
    act(cx, o.window, |window, _| {
        gutter = window.find(DIFF_GUTTER_ID).bounds();
        viewport = window.viewport_size().height;
    });
    // Scroll region TOP's row half above the gutter's top.
    let first = copy_top(cx, &o, RegionIx::new(0), Side::Left);
    let rows = |n: usize| LINE * f32::from(u16::try_from(n).expect("a few hundred rows"));
    wheel(cx, &o, Side::Left, first + rows(TOP) - gutter.top() + LINE / 2.);
    let built: Vec<usize> = (0..SCROLL_LINES)
        .filter(|&region| has_copy(cx, &o, RegionIx::new(region), Side::Left))
        .collect();
    let top = copy_top(cx, &o, RegionIx::new(TOP), Side::Left);
    let scrolled = |region: usize| top + rows(region - TOP);
    // The gutter clips its buttons; it builds those whose row starts within a window's
    // height of its top.
    let last = (TOP..SCROLL_LINES)
        .step_by(2)
        .take_while(|&region| scrolled(region) - gutter.top() < viewport)
        .last()
        .expect("changes in view");
    assert_eq!(built, (TOP..=last).step_by(2).collect::<Vec<_>>());
    assert!(last + 2 < SCROLL_LINES, "a change lies below the window: {built:?}");
}

/// Scroll both panes to `top` pixels from the start; the panes' scroll top after it.
fn scroll_to(cx: &mut TestAppContext, o: &Opened, top: Pixels) -> Pixels {
    let (now, _, _) = scroll_tops(cx, &o.view);
    wheel(cx, o, Side::Left, top - now);
    scroll_tops(cx, &o.view).0
}

/// Each region of `regions` with a copy button built, and its top below the gutter's top.
fn built_buttons(cx: &mut TestAppContext, o: &Opened, regions: usize) -> Vec<(usize, Pixels)> {
    let mut built = Vec::new();
    act(cx, o.window, |window, _| {
        let gutter = window.find(DIFF_GUTTER_ID).bounds().top();
        built = (0..regions)
            .filter_map(|region| {
                let button = window.try_find(copy_id(RegionIx::new(region), Side::Left))?;
                Some((region, button.bounds().top() - gutter))
            })
            .collect();
    });
    built
}

fn gutter_top(cx: &mut TestAppContext, o: &Opened) -> Pixels {
    let mut top = Pixels::ZERO;
    act(cx, o.window, |window, _| top = window.find(DIFF_GUTTER_ID).bounds().top());
    top
}

fn viewport_height(cx: &mut TestAppContext, o: &Opened) -> Pixels {
    let mut height = Pixels::ZERO;
    act(cx, o.window, |window, _| height = window.viewport_size().height);
    height
}

fn row_height(n: usize) -> Pixels {
    LINE * f32::from(u16::try_from(n).expect("a few thousand rows"))
}

/// The buttons the gutter builds with the panes scrolled to `scrolled`, for changes on
/// `change_rows`, given as (region, display row): those whose row shows any part below the
/// gutter's top and starts above a window's height below it, each on its row.
fn expected_buttons(
    change_rows: &[(usize, usize)],
    first_row: Pixels,
    scrolled: Pixels,
    viewport: Pixels,
) -> Vec<(usize, Pixels)> {
    change_rows
        .iter()
        .map(|&(region, row)| (region, first_row + row_height(row) - scrolled))
        .filter(|&(_, top)| top + LINE > Pixels::ZERO && top < viewport)
        .collect()
}

/// Line `CHANGE_OFFSET` of every block of `CHANGE_EVERY` changes; with three lines of context
/// each change shows as a fold row, three lines, the change and three lines.
const CHANGE_EVERY: usize = 100;
const CHANGE_OFFSET: usize = 50;
const FOLDED_CHANGES: usize = 20;
const FOLD_CONTEXT: usize = 3;
/// A fold row and the context on each side of a change: one block of display rows.
const FOLDED_BLOCK: usize = 1 + FOLD_CONTEXT + 1 + FOLD_CONTEXT;

#[gpui_kit::test]
fn copy_buttons_past_folds_are_built_from_the_first_row_in_view(cx: &mut TestAppContext) {
    let left = numbered_lines(CHANGE_EVERY * FOLDED_CHANGES);
    let mut right = left.clone();
    for k in 0..FOLDED_CHANGES {
        "changed\n".clone_into(&mut right[CHANGE_EVERY * k + CHANGE_OFFSET]);
    }
    let o = open_collapsed(cx, &Files::new(&left.concat(), &right.concat()), FOLD_CONTEXT);
    // Regions alternate: unchanged, then change k as region 2k + 1 on row 4 + 8k.
    let change_rows: Vec<(usize, usize)> =
        (0..FOLDED_CHANGES).map(|k| (2 * k + 1, 1 + FOLD_CONTEXT + FOLDED_BLOCK * k)).collect();
    let regions = 2 * FOLDED_CHANGES + 1;
    let first_row = rows_top(cx, &o.view, Side::Left) - gutter_top(cx, &o);
    let viewport = viewport_height(cx, &o);
    let fifth = change_rows[5].1;
    // The first change that starts below the window unscrolled.
    let (_, low) = *change_rows
        .iter()
        .find(|&&(_, row)| first_row + row_height(row) > viewport)
        .expect("changes below the window");
    // Half of change 5's row above the gutter's top; then all of it, ending at the top; then
    // that low change starting a window's height below the top, and a pixel above that.
    for wanted in [
        first_row + row_height(fifth) + LINE / 2.,
        first_row + row_height(fifth + 1),
        first_row + row_height(low) - viewport,
        first_row + row_height(low) - viewport + px(1.),
    ] {
        let scrolled = scroll_to(cx, &o, wanted);
        assert_eq!(scrolled, wanted, "the panes scroll that far");
        assert_eq!(
            built_buttons(cx, &o, regions),
            expected_buttons(&change_rows, first_row, scrolled, viewport),
            "scrolled to {scrolled:?}"
        );
    }
}

#[gpui_kit::test]
fn copy_buttons_sit_on_their_rows_past_uneven_changes_and_at_the_end(cx: &mut TestAppContext) {
    // Left: l00..l199. The right turns line 20 into three lines, drops lines 40..43 and
    // adds five lines at the end.
    let left = numbered_lines(SCROLL_LINES);
    let mut right = left.clone();
    right.splice(40..43, []);
    right.splice(20..21, ["x\n".to_owned(), "y\n".to_owned(), "z\n".to_owned()]);
    right.extend((0..5).map(|n| format!("e{n}\n")));
    let o = open(cx, &Files::new(&left.concat(), &right.concat()));
    // Rows: 0..20 lines 0..20; region 1 rows 20..23, two of them fillers on the left; left
    // lines 21..40 rows 23..42; region 3, the deletion, rows 42..45; left lines 43..200 rows
    // 45..202; region 5, the insertion at the end, rows 202..207.
    let change_rows = [(1, 20), (3, 42), (5, 202)];
    let first_row = rows_top(cx, &o.view, Side::Left) - gutter_top(cx, &o);
    let viewport = viewport_height(cx, &o);
    for wanted in [
        Pixels::ZERO,
        first_row + row_height(42) + LINE / 2.,
        first_row + row_height(43),
        first_row + row_height(202) - viewport,
        first_row + row_height(202) - viewport + px(1.),
    ] {
        let scrolled = scroll_to(cx, &o, wanted);
        assert_eq!(scrolled, wanted, "the panes scroll that far");
        assert_eq!(
            built_buttons(cx, &o, change_rows.len() * 2),
            expected_buttons(&change_rows, first_row, scrolled, viewport),
            "scrolled to {scrolled:?}"
        );
    }
}

#[gpui_kit::test]
fn a_deletion_at_the_end_gets_a_copy_button_on_its_first_row(cx: &mut TestAppContext) {
    // The right lacks the left's last three lines: region 1, rows 197..200.
    let left = numbered_lines(SCROLL_LINES);
    let right = &left[..SCROLL_LINES - 3];
    let o = open(cx, &Files::new(&left.concat(), &right.concat()));
    let first_row = rows_top(cx, &o.view, Side::Left) - gutter_top(cx, &o);
    let viewport = viewport_height(cx, &o);
    let scrolled = scroll_to(cx, &o, first_row + row_height(SCROLL_LINES) - viewport / 2.);
    assert_eq!(
        built_buttons(cx, &o, 2),
        expected_buttons(&[(1, SCROLL_LINES - 3)], first_row, scrolled, viewport)
    );
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Left), "the deletion's button is built");
}

#[gpui_kit::test]
fn copy_buttons_sit_on_their_rows_below_a_banner(cx: &mut TestAppContext) {
    // The banner pushes the panes down.
    let dir = tempfile::tempdir().expect("tempdir");
    let [left, right] = files_in(dir.path(), ["same\nleft\n", "same\nright\n"], [false, false]);
    let settings = DiffSettings { temporary: Some(DiffTool::Jj), ..DiffSettings::default() };
    let o = open_files_with(cx, left, right, &settings);
    assert_eq!(banner(cx, &o.view).as_deref(), Some(JJ_BANNER));
    act(cx, o.window, TestWindowExt::render_frame);
    let first = rows_top(cx, &o.view, Side::Left);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Left), first + LINE);
}

fn open_set(cx: &mut TestAppContext, files: &Files, settings: &DiffSettings) -> Opened {
    open_files_with(cx, files.file(Side::Left, false), files.file(Side::Right, false), settings)
}

fn toggle_scroll_sync(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o.window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::ToggleScrollSync), cx);
    });
    settle_scroll(cx, o.window);
}

#[gpui_kit::test]
fn the_scroll_sync_toggle_leaves_the_diff_panes_scrolling_together(cx: &mut TestAppContext) {
    let o = open_set(cx, &Files::new(&numbered(0), &numbered(LEFT_ONLY)), &DiffSettings::default());
    // Spacer rows face each other only while the panes share a top (spec §5).
    toggle_scroll_sync(cx, &o);
    wheel(cx, &o, Side::Left, LINE * 10.);
    assert_eq!(scroll_tops(cx, &o.view), (LINE * 10., LINE * 10., LINE));
    toggle_scroll_sync(cx, &o);
    wheel(cx, &o, Side::Right, LINE * 4.);
    assert_eq!(scroll_tops(cx, &o.view), (LINE * 14., LINE * 14., LINE));
}

/// A sideways scroll well inside a long line.
const SIDEWAYS: Pixels = px(40.);
/// A sideways scroll past the end of any line.
const FAR: Pixels = px(100_000.);

/// `width` characters on line 1, after a line that differs on each side.
fn wide_file(first: &str, width: usize) -> String {
    format!("{first}\n{}\nend\n", "x".repeat(width))
}

/// How far `side`'s pane is scrolled right.
fn pane_left(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> Pixels {
    cx.read(|cx| -view.read(cx).editor(side).read(cx).scroll_offset().x)
}

/// Scroll `side`'s pane `by` to the right, as its scrollbar does, and let the panes settle.
fn scroll_right(cx: &mut TestAppContext, o: &Opened, side: Side, by: Pixels) {
    o.view.update(cx, |view, cx| {
        view.editor(side).update(cx, |state, cx| {
            let offset = state.scroll_offset();
            state.set_scroll_offset(point(offset.x - by, offset.y), cx);
        });
    });
    settle_scroll(cx, o.window);
}

fn toggle_soft_wrap(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o.window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::ToggleSoftWrap), cx);
    });
    settle_scroll(cx, o.window);
}

#[gpui_kit::test]
fn the_panes_scroll_sideways_by_default(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)));
    scroll_right(cx, &o, Side::Left, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Left), SIDEWAYS);
}

#[gpui_kit::test]
fn the_soft_wrap_setting_wraps_both_panes(cx: &mut TestAppContext) {
    let settings = DiffSettings { soft_wrap: true, ..DiffSettings::default() };
    let o = open_set(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)), &settings);
    for side in SIDES_OF_TEST {
        scroll_right(cx, &o, side, SIDEWAYS);
        assert_eq!(pane_left(cx, &o.view, side), px(0.), "{side:?}");
    }
}

#[gpui_kit::test]
fn the_action_turns_soft_wrap_on_and_off_in_both_panes(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)));
    toggle_soft_wrap(cx, &o);
    for side in SIDES_OF_TEST {
        scroll_right(cx, &o, side, SIDEWAYS);
        assert_eq!(pane_left(cx, &o.view, side), px(0.), "{side:?} wrapped");
    }
    toggle_soft_wrap(cx, &o);
    scroll_right(cx, &o, Side::Right, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Right), SIDEWAYS, "unwrapped");
}

#[gpui_kit::test]
fn scrolling_one_pane_sideways_moves_the_other(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 400)));
    scroll_right(cx, &o, Side::Left, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Right), SIDEWAYS);
    scroll_right(cx, &o, Side::Right, SIDEWAYS);
    assert_eq!(pane_left(cx, &o.view, Side::Left), SIDEWAYS * 2.);
}

#[gpui_kit::test]
fn a_pane_held_at_its_end_does_not_pull_the_other_back(cx: &mut TestAppContext) {
    // The right side is a quarter as wide: it stops well short of the left's end.
    let o = open(cx, &Files::new(&wide_file("a", 400), &wide_file("b", 100)));
    scroll_right(cx, &o, Side::Left, FAR);
    let left = pane_left(cx, &o.view, Side::Left);
    let right = pane_left(cx, &o.view, Side::Right);
    assert!(right < left, "the right stops first: {right:?} < {left:?}");
    settle_scroll(cx, o.window);
    assert_eq!(
        (pane_left(cx, &o.view, Side::Left), pane_left(cx, &o.view, Side::Right)),
        (left, right)
    );
}

/// A file `SCROLL_LINES` long whose first line is `width` characters wide.
fn wide_and_tall(width: usize) -> String {
    format!("{}\n{}", "x".repeat(width), numbered(1))
}

/// How far `side`'s pane is scrolled right and down.
fn pane_offset(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> (Pixels, Pixels) {
    cx.read(|cx| {
        let offset = view.read(cx).editor(side).read(cx).scroll_offset();
        (-offset.x, -offset.y)
    })
}

#[gpui_kit::test]
fn a_diagonal_scroll_moves_the_other_pane_both_ways(cx: &mut TestAppContext) {
    // A trackpad swipe sideways drifts down a little, and one down drifts sideways.
    let down = LINE * 10.;
    let half = SIDEWAYS / 2.;
    for side in SIDES_OF_TEST {
        let o = open(cx, &Files::new(&wide_and_tall(400), &wide_and_tall(400)));
        // Off the left edge, which holds a move as steep as this one.
        scroll_right(cx, &o, side, half);
        act(cx, o.window, |window, cx| {
            window.scroll(pane_id(side), ScrollDelta::Pixels(point(-half, -down)), cx);
        });
        settle_scroll(cx, o.window);
        assert_eq!(pane_offset(cx, &o.view, side), (SIDEWAYS, down), "{side:?} itself");
        assert_eq!(pane_offset(cx, &o.view, side.other()), (SIDEWAYS, down), "from {side:?}");
    }
}

/// Packets in one gesture, each 5 px right: 50 px, past what leaves the left edge.
const DRIFTING_PACKETS: u8 = 10;

#[gpui_kit::test]
fn a_vertical_scroll_that_drifts_leaves_the_diff_panes_at_the_left_edge(cx: &mut TestAppContext) {
    for side in SIDES_OF_TEST {
        let o = open(cx, &Files::new(&wide_and_tall(400), &wide_and_tall(400)));
        for _ in 0..DRIFTING_PACKETS {
            act(cx, o.window, |window, cx| {
                window.scroll(pane_id(side), ScrollDelta::Pixels(point(px(-5.), -LINE)), cx);
            });
            settle_scroll(cx, o.window);
        }
        let down = LINE * f32::from(DRIFTING_PACKETS);
        assert_eq!(pane_offset(cx, &o.view, side), (px(0.), down), "{side:?} itself");
        assert_eq!(pane_offset(cx, &o.view, side.other()), (px(0.), down), "from {side:?}");
    }
}

#[gpui_kit::test]
fn a_vertical_scroll_that_drifts_leaves_the_unified_pane_at_the_left_edge(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&wide_and_tall(400), &wide_and_tall(400)));
    toggle_unified(cx, &o);
    settle_scroll(cx, o.window);
    for _ in 0..DRIFTING_PACKETS {
        act(cx, o.window, |window, cx| {
            let drift = ScrollDelta::Pixels(point(px(-5.), -LINE));
            window.scroll(merge_app::diff_window::UNIFIED_PANE_ID, drift, cx);
        });
        settle_scroll(cx, o.window);
    }
    let offset = cx.read(|cx| {
        o.view.read(cx).unified_editor().expect("the unified pane shows").read(cx).scroll_offset()
    });
    assert_eq!((-offset.x, -offset.y), (px(0.), LINE * f32::from(DRIFTING_PACKETS)));
}

#[gpui_kit::test]
fn the_scroll_sync_toggle_leaves_the_diff_panes_scrolling_sideways_together(
    cx: &mut TestAppContext,
) {
    let o = open_set(
        cx,
        &Files::new(&wide_file("a", 400), &wide_file("b", 400)),
        &DiffSettings::default(),
    );
    toggle_scroll_sync(cx, &o);
    scroll_right(cx, &o, Side::Left, SIDEWAYS);
    assert_eq!(
        (pane_left(cx, &o.view, Side::Left), pane_left(cx, &o.view, Side::Right)),
        (SIDEWAYS, SIDEWAYS)
    );
}

#[gpui_kit::test]
fn a_larger_text_size_makes_taller_lines(cx: &mut TestAppContext) {
    // 13 pt at 1.5 lines is 19.5, which GPUI rounds to 20.
    let settings = DiffSettings {
        typography: merge_app::Typography {
            size: gpui_kit::px(13.),
            ..merge_app::Typography::default()
        },
        ..DiffSettings::default()
    };
    let o = open_set(cx, &Files::new("a\n", "b\n"), &settings);
    for side in SIDES_OF_TEST {
        let line = cx.read(|cx| o.view.read(cx).editor(side).read(cx).line_height());
        assert_eq!(line, Some(gpui_kit::px(20.)), "{side:?}");
    }
}

#[gpui_kit::test]
fn a_line_height_of_2_makes_lines_twice_the_text_size(cx: &mut TestAppContext) {
    let settings = DiffSettings {
        typography: merge_app::Typography { spacing: 2., ..merge_app::Typography::default() },
        ..DiffSettings::default()
    };
    let o = open_set(cx, &Files::new("a\n", "b\n"), &settings);
    for side in SIDES_OF_TEST {
        let line = cx.read(|cx| o.view.read(cx).editor(side).read(cx).line_height());
        assert_eq!(line, Some(gpui_kit::px(20.)), "{side:?}");
    }
}

#[gpui_kit::test]
fn a_dark_theme_setting_opens_the_diff_window_dark(cx: &mut TestAppContext) {
    use gpui_kit::component::ActiveTheme as _;
    let settings =
        DiffSettings { theme: merge_config::settings::Theme::Dark, ..DiffSettings::default() };
    let _o = open_set(cx, &Files::new("a\n", "b\n"), &settings);
    assert!(cx.read(|cx| cx.theme().is_dark()));
}

#[gpui_kit::test]
fn the_tab_key_types_the_tab_width_in_spaces(cx: &mut TestAppContext) {
    const TAB_WIDTH: usize = 6;
    let settings = DiffSettings {
        typography: merge_app::Typography {
            tab_width: TAB_WIDTH,
            ..merge_app::Typography::default()
        },
        ..DiffSettings::default()
    };
    let o = open_set(cx, &Files::new("a\n", "b\n"), &settings);
    for side in SIDES_OF_TEST {
        focus_at(cx, &o, side, 0);
        press(cx, &o, "tab");
    }
    assert_eq!(texts(cx, &o.view, Side::Left), ("      a\n".to_owned(), "      a\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Right), ("      b\n".to_owned(), "      b\n".to_owned()));
}

#[gpui_kit::test]
fn the_panes_copy_buttons_and_status_are_named(cx: &mut TestAppContext) {
    use merge_app::diff_window::STATUS_ID;

    let files = Files::new("a\nb\n", "a\nB\n");
    let o = open(cx, &files);
    for side in SIDES_OF_TEST {
        let editor = cx.read(|cx| o.view.read(cx).editor(side).entity_id());
        let path = files.path(side);
        assert_eq!(
            named(cx, o.window, ("input", editor)),
            (Some(Role::MultilineTextInput), Some(format!("{side:?}: {}", path.display())))
        );
    }
    assert_eq!(
        named(cx, o.window, copy_id(RegionIx::new(1), Side::Right)),
        (Some(Role::Button), Some("Copy this difference to the right".to_owned()))
    );
    assert_eq!(
        named(cx, o.window, copy_id(RegionIx::new(1), Side::Left)),
        (Some(Role::Button), Some("Copy this difference to the left".to_owned()))
    );
    assert_eq!(
        named(cx, o.window, STATUS_ID),
        (Some(Role::Status), Some("no repo · 1 difference · whitespace significant".to_owned()))
    );
}

#[gpui_kit::test]
fn the_temporary_copy_banner_is_an_alert(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let [left, right] = files_in(dir.path(), ["left", "right"], [true, true]);
    let settings = DiffSettings { temporary: Some(DiffTool::Jj), ..DiffSettings::default() };
    let o = open_files_with(cx, left, right, &settings);
    assert_eq!(
        named(cx, o.window, merge_app::diff_window::BANNER_ID),
        (Some(gpui_kit::Role::Alert), Some(JJ_BANNER.to_owned()))
    );
}

const SHRINK_LEFT: &str = "a\nb\nc\nd\ne\n";
const SHRINK_RIGHT: &str = "a\nB\nc\nD\ne\n";

#[gpui_kit::test]
fn regions_left_past_the_end_by_a_deletion_are_harmless_until_the_recompute(
    cx: &mut TestAppContext,
) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    // Delete left's lines b to e, bytes 2..10. Regions 3 and 4 now lie past left's end.
    focus_at(cx, &o, Side::Left, 2);
    o.view.update(cx, |view, cx| {
        view.editor(Side::Left).update(cx, |state, cx| state.set_selected_range(2..10, cx));
    });
    press(cx, &o, "backspace");
    act(cx, o.window, TestWindowExt::render_frame);
    assert_eq!(texts(cx, &o.view, Side::Left), ("a\n".into(), "a\n".into()));
    assert!(
        !has_copy(cx, &o, RegionIx::new(1), Side::Left)
            && !has_copy(cx, &o, RegionIx::new(3), Side::Left),
        "regions that lag the text offer no copy"
    );
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(
        regions(cx, &o.view),
        [region(Kind2::Unchanged, 0..1, 0..1), region(Kind2::Changed, 1..1, 1..5),]
    );
    copy(cx, &o, RegionIx::new(1), Side::Left);
    assert_eq!(texts(cx, &o.view, Side::Left), (SHRINK_RIGHT.into(), SHRINK_RIGHT.into()));
}

#[gpui_kit::test]
fn navigation_from_a_pin_past_the_end_after_an_undo(cx: &mut TestAppContext) {
    // Typing two lines at the end of left adds region 5; navigation pins it. Undo removes
    // the lines, so the pin's region and caret lie past the text until the recompute.
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    type_at(cx, &o, Side::Left, 10, "f\ng\n");
    wait(cx, DIFF_DEBOUNCE);
    focus_at(cx, &o, Side::Left, 0);
    for _ in 0..3 {
        press(cx, &o, "secondary-down");
    }
    assert_eq!(carets(cx, &o.view), (10, 10), "the added lines' region");
    press(cx, &o, "secondary-z");
    assert_eq!(texts(cx, &o.view, Side::Left), (SHRINK_LEFT.into(), SHRINK_LEFT.into()));
    press(cx, &o, "secondary-up");
    cx.run_until_parked();
    assert_eq!(carets(cx, &o.view), (6, 6), "region 3, the last change before the end");
}

#[gpui_kit::test]
fn navigation_keeps_typing_in_the_pane_it_started_from(cx: &mut TestAppContext) {
    for side in SIDES_OF_TEST {
        let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
        focus_at(cx, &o, side, 0);
        press(cx, &o, "secondary-down");
        assert_eq!(carets(cx, &o.view), (2, 2));
        act(cx, o.window, |window, cx| window.input("z", cx));
        let (typed, other) = match side {
            Side::Left => ("a\nzb\nc\nd\ne\n", SHRINK_RIGHT),
            Side::Right => ("a\nzB\nc\nD\ne\n", SHRINK_LEFT),
        };
        assert_eq!(texts(cx, &o.view, side).0, typed, "{side:?} takes the typing");
        assert_eq!(texts(cx, &o.view, side.other()).0, other);
        press(cx, &o, "secondary-z");
        let original = match side {
            Side::Left => SHRINK_LEFT,
            Side::Right => SHRINK_RIGHT,
        };
        assert_eq!(texts(cx, &o.view, side).0, original, "undo acts on {side:?}");
    }
}

#[gpui_kit::test]
fn the_window_opens_on_the_first_difference(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6), "the next is the second");
}

#[gpui_kit::test]
fn the_window_opens_with_the_focus_in_the_left_pane(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    act(cx, o.window, |window, cx| window.input("z", cx));
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\nzb\nc\nd\ne\n");
    assert_eq!(texts(cx, &o.view, Side::Right).0, SHRINK_RIGHT);
}

#[gpui_kit::test]
fn a_change_on_the_first_line_is_the_first_difference(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("x\nb\nc\n", "y\nb\nC\n"));
    assert_eq!(carets(cx, &o.view), (0, 0));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (4, 4), "region 0 is current");
}

#[gpui_kit::test]
fn an_insertion_opens_with_the_caret_where_it_goes_on_the_other_side(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nc\n", "a\nb\nc\n"));
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2), "nothing changes before it");
}

#[gpui_kit::test]
fn identical_files_open_at_the_start(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nb\n", "a\nb\n"));
    assert_eq!(carets(cx, &o.view), (0, 0));
}

/// `numbered`'s text with line `line` replaced.
fn numbered_with_change(line: u16) -> String {
    numbered(0).replace(&format!("l{line}\n"), "changed\n")
}

/// Line 150 lies well below the first window of lines.
const FAR_LINE: u16 = 150;

#[gpui_kit::test]
fn a_far_first_difference_is_scrolled_into_view_in_both_panes(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&numbered(0), &numbered_with_change(FAR_LINE)));
    settle_scroll(cx, o.window);
    let (left, right, line) = scroll_tops(cx, &o.view);
    assert_eq!(left, right, "the panes show the same rows");
    let height = cx.read(|cx| {
        let view = o.view.read(cx);
        view.editor(Side::Left).read(cx).input_bounds().size.height
    });
    let row = line * f32::from(FAR_LINE);
    assert!(left <= row && row + line <= left + height, "row at {row:?} in {left:?} + {height:?}");
}

/// The tools the diff window has, with their accessible labels.
const DIFF_TOOLS: [(Tool, &str); 8] = [
    (Tool::PreviousDifference, "Previous difference"),
    (Tool::NextDifference, "Next difference"),
    (Tool::Undo, "Undo"),
    (Tool::Redo, "Redo"),
    (Tool::Find, "Find"),
    (Tool::Syntax, "Turn syntax colours on or off"),
    (Tool::SoftWrap, "Turn soft wrap on or off"),
    (Tool::Whitespace, "Show or hide whitespace"),
];

#[gpui_kit::test]
fn the_toolbar_names_its_tools(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    assert_eq!(
        named(cx, o.window, TOOLBAR_ID),
        (Some(Role::Toolbar), Some("Diff tools".to_owned()))
    );
    for (tool, label) in DIFF_TOOLS {
        assert_eq!(named(cx, o.window, tool.id()), (Some(Role::Button), Some(label.to_owned())));
    }
}

#[gpui_kit::test]
fn the_view_toggles_show_pressed_while_their_view_is_on(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    let pressed = |cx: &mut TestAppContext| {
        let mut state = None;
        act(cx, o.window, |window, _| {
            state = Some(
                [Tool::Syntax, Tool::SoftWrap, Tool::Whitespace, Tool::Undo]
                    .map(|tool| window.find(tool.id()).checked()),
            );
        });
        state.expect("the window ran")
    };
    let click = |cx: &mut TestAppContext, tool: Tool| {
        act(cx, o.window, |window, cx| window.click(tool.id(), cx));
    };
    // The defaults: syntax colours on, soft wrap and whitespace off (spec §6.4). Undo is no
    // toggle.
    assert_eq!(pressed(cx), [Some(true), Some(false), Some(false), None]);
    click(cx, Tool::Syntax);
    assert_eq!(pressed(cx), [Some(false), Some(false), Some(false), None]);
    click(cx, Tool::SoftWrap);
    assert_eq!(pressed(cx), [Some(false), Some(true), Some(false), None]);
    click(cx, Tool::Whitespace);
    assert_eq!(pressed(cx), [Some(false), Some(true), Some(true), None]);
    click(cx, Tool::Syntax);
    assert_eq!(pressed(cx), [Some(true), Some(true), Some(true), None]);
    click(cx, Tool::Whitespace);
    assert_eq!(pressed(cx), [Some(true), Some(true), Some(false), None]);
}

#[gpui_kit::test]
fn the_toolbar_labels_only_the_navigation_pair(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    let shown = |cx: &mut TestAppContext, tool: Tool| {
        let mut shown = false;
        act(cx, o.window, |window, _| {
            shown = window.try_find(tool.label_id()).is_some();
        });
        shown
    };
    assert!(shown(cx, Tool::PreviousDifference));
    for tool in [
        Tool::NextDifference,
        Tool::Undo,
        Tool::Redo,
        Tool::Find,
        Tool::Syntax,
        Tool::SoftWrap,
        Tool::Whitespace,
    ] {
        assert!(!shown(cx, tool), "{tool:?}");
    }
}

#[gpui_kit::test]
fn toolbar_navigation_moves_the_carets_and_keeps_the_focus(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    focus_at(cx, &o, Side::Right, 2);
    let click = |cx: &mut TestAppContext, tool: Tool| {
        act(cx, o.window, |window, cx| window.click(tool.id(), cx));
    };
    click(cx, Tool::NextDifference);
    assert_eq!(carets(cx, &o.view), (6, 6));
    click(cx, Tool::PreviousDifference);
    assert_eq!(carets(cx, &o.view), (2, 2));
    click(cx, Tool::NextDifference);
    act(cx, o.window, |window, cx| window.input("z", cx));
    assert_eq!(texts(cx, &o.view, Side::Right).0, "a\nB\nc\nzD\ne\n");
    assert_eq!(texts(cx, &o.view, Side::Left).0, SHRINK_LEFT);
}

#[gpui_kit::test]
fn toolbar_undo_and_redo_act_on_the_focused_pane(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    type_at(cx, &o, Side::Right, 0, "z");
    act(cx, o.window, |window, cx| {
        window.click(Tool::Undo.id(), cx);
    });
    assert_eq!(texts(cx, &o.view, Side::Right).0, SHRINK_RIGHT);
    act(cx, o.window, |window, cx| {
        window.click(Tool::Redo.id(), cx);
    });
    assert_eq!(texts(cx, &o.view, Side::Right).0, "za\nB\nc\nD\ne\n");
    assert_eq!(texts(cx, &o.view, Side::Left).0, SHRINK_LEFT);
}

#[gpui_kit::test]
fn a_stray_byte_on_one_side_reads_both_sides_alike(cx: &mut TestAppContext) {
    use merge_app::diff_window::STATUS_ID;
    // Right's FF makes it Windows-1252; left's `café` reads the same way, so line 1 matches.
    let o = open(cx, &Files::bytes(b"caf\xC3\xA9\nm\nx\n", b"caf\xC3\xA9\nm\ny\xFF\n"));
    assert_eq!(
        named(cx, o.window, STATUS_ID),
        (Some(Role::Status), Some("no repo · 1 difference · whitespace significant".to_owned()))
    );
}

#[gpui_kit::test]
fn a_reload_keeps_the_sides_one_fallback(cx: &mut TestAppContext) {
    // Left is plain UTF-8 on disk, but reads as Windows-1252 beside right; so does its reload.
    let files = Files::bytes(b"caf\xC3\xA9\nm\nx\n", b"caf\xC3\xA9\nm\ny\xFF\n");
    let o = open(cx, &files);
    // Line 1 matches; x against y-FF and the added z are one difference.
    std::fs::write(files.path(Side::Left), b"caf\xC3\xA9\nm\nx\nz\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    assert_eq!(texts(cx, &o.view, Side::Left).0, "caf\u{C3}\u{A9}\nm\nx\nz\n");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(status(cx, &o.view), "no repo · 1 difference · whitespace significant");
}

#[gpui_kit::test]
fn a_side_that_turns_windows_1252_on_a_reload_reads_the_other_alike(cx: &mut TestAppContext) {
    // Both sides open as UTF-8; left has an unsaved edit.
    let files = Files::bytes(b"caf\xC3\xA9\nm\nx\n", b"caf\xC3\xA9\nm\ny\n");
    let o = open(cx, &files);
    // `café\nm\n` is 8 bytes in UTF-8: the edit goes before `x`.
    type_at(cx, &o, Side::Left, 8, "q");
    // Right gains an FF, so it reads as Windows-1252; left must read byte by byte too.
    std::fs::write(files.path(Side::Right), b"caf\xC3\xA9\nm\ny\xFF\n").expect("right");
    disk_changed(cx, &o, Side::Right);
    assert_eq!(texts(cx, &o.view, Side::Left).0, "caf\u{C3}\u{A9}\nm\nqx\n");
    wait(cx, DIFF_DEBOUNCE);
    // Line 1 matches; only line 3 differs.
    assert_eq!(status(cx, &o.view), "no repo · 1 difference · whitespace significant");
    let expected = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), expected, "the edit is kept");
    // The edit saves as UTF-8, `é` as C3 A9.
    save(cx, &o);
    assert!(!cx.has_pending_prompt());
    assert_eq!(std::fs::read(files.path(Side::Left)).unwrap(), b"caf\xC3\xA9\nm\nqx\n");
}

#[gpui_kit::test]
fn a_utf8_side_read_as_windows_1252_refuses_a_save_that_is_not_utf8(cx: &mut TestAppContext) {
    let files = Files::bytes(b"caf\xC3\xA9\n", b"x\xFF\n");
    let o = open(cx, &files);
    // Left shows `cafÃ©`; `Ã` and `©` take two bytes each in the pane, so its `\n` is at 7.
    // A typed `é` is the byte E9, which would leave the file no longer UTF-8.
    type_at(cx, &o, Side::Left, 7, "é");
    save(cx, &o);
    assert!(cx.has_pending_prompt(), "an alert says why");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(std::fs::read(files.path(Side::Left)).unwrap(), b"caf\xC3\xA9\n");
    let expected = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), expected);
}

#[gpui_kit::test]
fn a_utf8_side_read_as_windows_1252_saves_its_own_bytes(cx: &mut TestAppContext) {
    let files = Files::bytes(b"caf\xC3\xA9\n", b"x\xFF\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "z");
    save(cx, &o);
    assert!(!cx.has_pending_prompt());
    assert_eq!(std::fs::read(files.path(Side::Left)).unwrap(), b"zcaf\xC3\xA9\n");
}

#[gpui_kit::test]
fn settings_errors_show_in_the_diff_window_and_close(cx: &mut TestAppContext) {
    use merge_app::settings_banner::{BANNER_ID, CLOSE_ID};
    let o = open(cx, &Files::new("a\n", "b\n"));
    let errors = vec!["/c/config.triad:1: expected `key = value`".to_owned()];
    o.view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
    act(cx, o.window, TestWindowExt::render_frame);
    assert_eq!(
        named(cx, o.window, BANNER_ID),
        (Some(gpui_kit::Role::Alert), Some(format!("The config file has errors: {}", errors[0])))
    );
    assert_eq!(
        cx.read(|cx| o.view.read(cx).settings_banner().map(ToString::to_string)),
        Some(errors[0].clone())
    );
    act(cx, o.window, |window, cx| window.click(CLOSE_ID, cx));
    assert_eq!(cx.read(|cx| o.view.read(cx).settings_banner().cloned()), None);
    o.view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
    o.view.update(cx, |view, cx| view.set_settings_errors(&[], cx));
    assert_eq!(cx.read(|cx| o.view.read(cx).settings_banner().cloned()), None);
}

/// `l0` to `l999`, with line 500 changed on the right.
fn thousand(changed: bool) -> String {
    (0..1000)
        .map(|n| if changed && n == 500 { "X\n".to_owned() } else { format!("l{n}\n") })
        .collect()
}

/// Across the ruler, inside its 12 px.
const ACROSS: Pixels = px(6.);
/// 10 pt text at 1.5 lines (spec §6.4).
const DIFF_LINE_HEIGHT: f32 = 15.;

/// Click the right pane's ruler `line` lines of its 1000 down.
fn click_ruler(cx: &mut TestAppContext, o: &Opened, line: f32) {
    act(cx, o.window, |window, cx| {
        let height = f32::from(window.find(DIFF_RULER_ID).bounds().size.height);
        window.click_at(DIFF_RULER_ID, point(ACROSS, px(line / 1000. * height)), cx);
    });
    settle_scroll(cx, o.window);
}

#[gpui_kit::test]
fn the_ruler_goes_to_a_marked_region_and_scrolls_elsewhere(cx: &mut TestAppContext) {
    let files = Files::new(&thousand(false), &thousand(true));
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 500.5);
    // Lines l0-l9 take 3 bytes, l10-l99 4 and l100-l499 5: line 500 starts at byte 2390.
    assert_eq!(carets(cx, &o.view), (2390, 2390));
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 100.5);
    let (top, view) = cx.read(|cx| {
        let state = o.view.read(cx).editor(Side::Right).read(cx);
        (-state.scroll_offset().y, f32::from(state.input_bounds().size.height))
    });
    // Line 100 in the middle of the view; the carets stay.
    assert_eq!(top, px(100. * DIFF_LINE_HEIGHT - view / 2.));
    assert_eq!(carets(cx, &o.view).1, 0);
}

#[gpui_kit::test]
fn the_ruler_scrolls_to_a_line_past_folds(cx: &mut TestAppContext) {
    // 100 lines of context round the change at 500: 0..400 and 601..1000 fold.
    let o = open_collapsed(cx, &Files::new(&thousand(false), &thousand(true)), 100);
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 550.5);
    let (top, view) = cx.read(|cx| {
        let state = o.view.read(cx).editor(Side::Right).read(cx);
        (-state.scroll_offset().y, f32::from(state.input_bounds().size.height))
    });
    // A fold row, 400..500, 500, 501..551: line 550 is row 151, in the middle of the view.
    assert_eq!(top, px(151. * DIFF_LINE_HEIGHT - view / 2.));
}

/// Inside the left pane's vertical bar: its thumb is 6 px wide, 4 px in from the pane's edge.
const BAR_FROM_RIGHT: Pixels = px(7.);

/// Click `side`'s pane `from_right` in from its right edge and `from_bottom` up from its foot.
fn click_pane(
    cx: &mut TestAppContext,
    o: &Opened,
    side: Side,
    from_right: Pixels,
    from_bottom: Pixels,
) {
    act(cx, o.window, |window, cx| {
        let pane = window.find(pane_id(side)).bounds().size;
        window.click_at(
            pane_id(side),
            point(pane.width - from_right, pane.height - from_bottom),
            cx,
        );
    });
    settle_scroll(cx, o.window);
}

fn pane_top_and_view(cx: &mut TestAppContext, o: &Opened, side: Side) -> (Pixels, Pixels) {
    cx.read(|cx| {
        let state = o.view.read(cx).editor(side).read(cx);
        (-state.scroll_offset().y, state.input_bounds().size.height)
    })
}

#[gpui_kit::test]
fn the_left_panes_bar_shows_by_default_so_a_click_at_its_foot_scrolls_to_the_end(
    cx: &mut TestAppContext,
) {
    let files = Files::new(&thousand(false), &thousand(false));
    let o = open(cx, &files);
    // The end of the scroll, where the wheel stops.
    act(cx, o.window, |window, cx| {
        window.scroll(pane_id(Side::Left), ScrollDelta::Pixels(point(px(0.), px(-1_000_000.))), cx);
    });
    settle_scroll(cx, o.window);
    let end = pane_top_and_view(cx, &o, Side::Left).0;
    o.view.update(cx, |view, cx| {
        view.editor(Side::Left).update(cx, |state, cx| {
            state.set_scroll_offset(point(Pixels::ZERO, Pixels::ZERO), cx);
        });
    });
    settle_scroll(cx, o.window);
    assert_eq!(pane_top_and_view(cx, &o, Side::Left).0, Pixels::ZERO);
    click_pane(cx, &o, Side::Left, BAR_FROM_RIGHT, px(1.));
    assert_eq!(pane_top_and_view(cx, &o, Side::Left).0, end);
}

#[gpui_kit::test]
fn the_right_panes_vertical_bar_is_its_ruler(cx: &mut TestAppContext) {
    let files = Files::new(&thousand(false), &thousand(false));
    let o = open(cx, &files);
    // Where the right pane's own vertical bar would take a click halfway down; the caret
    // lands in view, so nothing else scrolls.
    let half = pane_top_and_view(cx, &o, Side::Right).1 / 2.;
    click_pane(cx, &o, Side::Right, BAR_FROM_RIGHT, half);
    assert_eq!(pane_top_and_view(cx, &o, Side::Right).0, Pixels::ZERO);
}

/// After a jump the region's frame blinks for 500 ms in each pane where the region has
/// lines: shown and hidden in turn, each for `BLINK`, starting shown and ending hidden.
const BLINK: Duration = Duration::from_millis(100);
/// The blink's samples: at the jump, then after each `BLINK`.
const BLINK_SAMPLES: usize = 6;
/// No frame in either pane.
const NO_FRAMES: [Option<Range<usize>>; 2] = [None, None];

/// The framed byte range of the left and right panes. A pane holds one frame at most.
fn frames(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [Option<Range<usize>>; 2] {
    cx.read(|cx| {
        SIDES_OF_TEST.map(|side| {
            let frames = view.read(cx).flash_frames(side, cx);
            assert!(frames.len() <= 1, "{side:?} has frames {frames:?}");
            frames.into_iter().next()
        })
    })
}

fn flashing(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> bool {
    cx.read(|cx| view.read(cx).flashing())
}

/// The frames at the jump and after each `BLINK` that follows.
fn blink_samples(
    cx: &mut TestAppContext,
    view: &Entity<DiffWindow>,
) -> Vec<[Option<Range<usize>>; 2]> {
    let mut seen = vec![frames(cx, view)];
    for _ in 1..BLINK_SAMPLES {
        wait(cx, BLINK);
        seen.push(frames(cx, view));
    }
    seen
}

#[gpui_kit::test]
fn next_difference_blinks_the_region_in_both_panes(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    assert_eq!(frames(cx, &o.view), NO_FRAMES, "no jump yet");
    assert!(!flashing(cx, &o.view));
    press(cx, &o, "secondary-down");
    assert!(flashing(cx, &o.view));
    // Region 1: b\n at left 2..4, B\n at right 2..4.
    let on = [Some(2..4), Some(2..4)];
    assert_eq!(
        blink_samples(cx, &o.view),
        [on.clone(), NO_FRAMES, on.clone(), NO_FRAMES, on, NO_FRAMES]
    );
    assert!(!flashing(cx, &o.view), "the blink ends after 500 ms");
}

#[gpui_kit::test]
fn previous_difference_blinks_the_region_it_reaches(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    wait(cx, BLINK * 5);
    press(cx, &o, "secondary-up");
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
    assert!(flashing(cx, &o.view));
}

/// `side`'s filler runs that carry the edge bar: line, rows, framed.
fn filler_bars(cx: &mut TestAppContext, o: &Opened, side: Side) -> Vec<(usize, usize, bool)> {
    cx.read(|cx| o.view.read(cx).filler_bars(side, cx))
}

#[gpui_kit::test]
fn a_region_empty_on_one_side_blinks_its_filler_rows_there(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    // Region 3: d\n at left 6..8; on the right, one filler row above line 3, e.
    assert_eq!(frames(cx, &o.view), [Some(6..8), None]);
    assert_eq!(filler_bars(cx, &o, Side::Right), [(3, 1, true)]);
    assert_eq!(filler_bars(cx, &o, Side::Left), []);
    wait(cx, BLINK);
    assert_eq!(filler_bars(cx, &o, Side::Right), [], "hidden with the frame");
    wait(cx, BLINK * 4);
    assert!(!flashing(cx, &o.view));
    assert_eq!(filler_bars(cx, &o, Side::Right), [(3, 1, false)], "the bar stays, unframed");
}

#[gpui_kit::test]
fn a_shorter_sides_filler_rows_take_the_bar_without_the_frame(cx: &mut TestAppContext) {
    // b c on the left, B on the right: one filler row on the right above line 2, d.
    let files = Files::new("a\nb\nc\nd\n", "a\nB\nd\n");
    let o = open(cx, &files);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..6), Some(2..4)]);
    assert_eq!(filler_bars(cx, &o, Side::Right), [(2, 1, false)]);
    // A step past the only difference blinks it: the frame goes round B alone.
    press(cx, &o, "secondary-down");
    assert_eq!(frames(cx, &o.view), [Some(2..6), Some(2..4)]);
    assert_eq!(filler_bars(cx, &o, Side::Right), [(2, 1, false)]);
    // Left byte 0 is in a, unchanged: no bar anywhere.
    wait(cx, BLINK * 5);
    focus_at(cx, &o, Side::Left, 0);
    settle_scroll(cx, o.window);
    assert_eq!(filler_bars(cx, &o, Side::Right), []);
}

#[gpui_kit::test]
fn a_second_jump_restarts_the_blink(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    wait(cx, BLINK);
    press(cx, &o, "secondary-down");
    // 500 ms after the first jump, 400 ms after the second: the second's last shown step.
    wait(cx, BLINK * 4);
    assert!(flashing(cx, &o.view), "the first jump's timers are gone");
    assert_eq!(frames(cx, &o.view), [Some(6..8), None]);
    wait(cx, BLINK);
    assert!(!flashing(cx, &o.view));
    assert_eq!(frames(cx, &o.view), NO_FRAMES);
}

#[gpui_kit::test]
fn a_step_from_an_unchanged_region_that_finds_no_difference_does_not_blink(
    cx: &mut TestAppContext,
) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-up");
    assert!(!flashing(cx, &o.view), "nothing before a");
    assert_eq!(frames(cx, &o.view), NO_FRAMES);
    // Left byte 8 starts e, the unchanged region after the last difference.
    focus_at(cx, &o, Side::Left, 8);
    press(cx, &o, "secondary-down");
    assert!(!flashing(cx, &o.view), "nothing after e");
    assert_eq!(frames(cx, &o.view), NO_FRAMES);
}

#[gpui_kit::test]
fn a_step_past_the_last_difference_blinks_the_current_one(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    wait(cx, BLINK * 5);
    press(cx, &o, "secondary-down");
    assert!(flashing(cx, &o.view));
    assert_eq!(frames(cx, &o.view), [Some(6..8), None]);
    assert_eq!(carets(cx, &o.view), (6, 6), "the carets stay on it");
}

#[gpui_kit::test]
fn with_one_difference_both_steps_blink_it(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nB\nc\n");
    // The window opens with both carets on the difference.
    let o = open(cx, &files);
    press(cx, &o, "secondary-down");
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
    wait(cx, BLINK * 5);
    assert!(!flashing(cx, &o.view));
    press(cx, &o, "secondary-up");
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
}

#[gpui_kit::test]
fn the_toolbars_next_button_blinks_the_region(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    act(cx, o.window, |window, cx| {
        window.click(Tool::NextDifference.id(), cx);
    });
    assert!(flashing(cx, &o.view));
    assert_eq!(frames(cx, &o.view), [Some(2..4), Some(2..4)]);
}

#[gpui_kit::test]
fn a_ruler_mark_blinks_its_region(cx: &mut TestAppContext) {
    let files = Files::new(&thousand(false), &thousand(true));
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    click_ruler(cx, &o, 500.5);
    assert!(flashing(cx, &o.view));
    // Line 500 starts at byte 2390: l500\n on the left, X\n on the right.
    assert_eq!(frames(cx, &o.view), [Some(2390..2395), Some(2390..2392)]);
}

// The current difference's edge bar (spec §5, Two-way mode): a bar at each pane's left
// edge beside the lines of the difference holding the focused pane's caret.

/// The byte ranges beside which the left and right panes draw the edge bar. A pane holds
/// one at most.
fn edge_bars(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [Option<Range<usize>>; 2] {
    cx.read(|cx| {
        SIDES_OF_TEST.map(|side| {
            let bars = view.read(cx).edge_bars(side, cx);
            assert!(bars.len() <= 1, "{side:?} has bars {bars:?}");
            bars.into_iter().next()
        })
    })
}

#[gpui_kit::test]
fn the_current_difference_takes_an_edge_bar_in_both_panes(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    // The window opens with both carets on the first difference: b\n and B\n at 2..4.
    let o = open(cx, &files);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..4), Some(2..4)]);
    // Left byte 0 is in a, unchanged: no bar.
    focus_at(cx, &o, Side::Left, 0);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), NO_FRAMES);
    // Left byte 6 is in d, which the right deletes: the right pane has no lines for it.
    focus_at(cx, &o, Side::Left, 6);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), [Some(6..8), None]);
    // The right's filler row for d, above line 3, takes the bar instead.
    assert_eq!(filler_bars(cx, &o, Side::Right), [(3, 1, false)]);
}

#[gpui_kit::test]
fn the_edge_bar_follows_the_focused_panes_caret(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 6);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), [Some(6..8), None]);
    // Right byte 2 starts B, the first difference; the left caret stays in d.
    focus_at(cx, &o, Side::Right, 2);
    settle_scroll(cx, o.window);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..4), Some(2..4)]);
}

#[gpui_kit::test]
fn the_edge_bar_blinks_with_the_frame_and_stays_after(cx: &mut TestAppContext) {
    let files = Files::new(FIVE_LEFT, FIVE_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-down");
    let on = [Some(2..4), Some(2..4)];
    let mut seen = vec![edge_bars(cx, &o.view)];
    for _ in 1..BLINK_SAMPLES {
        wait(cx, BLINK);
        seen.push(edge_bars(cx, &o.view));
    }
    // Shown while the frame shows, then at rest once the frame has gone.
    assert_eq!(seen, [on.clone(), NO_FRAMES, on.clone(), NO_FRAMES, on.clone(), on]);
}

// Search and replace (spec §5, Two-way mode): search in both panes, replace in the right.

const SEARCH_LEFT: &str = "a\nb\nb\n";
const SEARCH_RIGHT: &str = "b\nc\nb\n";

/// Replace every match of `query` in `side`'s pane with `with`; how many it replaced.
fn replace_all(
    cx: &mut TestAppContext,
    o: &Opened,
    side: Side,
    query: &str,
    case_insensitive: bool,
    with: &str,
) -> usize {
    let editor = cx.read(|cx| o.view.read(cx).editor(side).clone());
    let mut replaced = 0;
    act(cx, o.window, |window, cx| {
        editor.update(cx, |state, cx| {
            state.set_search_query(query, case_insensitive, cx);
            replaced = state.replace_all_search_matches(with, window, cx);
        });
    });
    replaced
}

fn replaceable(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [bool; 2] {
    cx.read(|cx| {
        let view = view.read(cx);
        SIDES_OF_TEST.map(|side| view.editor(side).read(cx).is_replaceable())
    })
}

#[gpui_kit::test]
fn the_left_pane_refuses_a_replacement(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open(cx, &files);
    assert_eq!(replaceable(cx, &o.view), [false, true]);
    assert_eq!(replace_all(cx, &o, Side::Left, "b", false, "Z"), 0);
    assert_eq!(texts(cx, &o.view, Side::Left), (SEARCH_LEFT.to_owned(), SEARCH_LEFT.to_owned()));
    assert_eq!(title(cx, &o.view, Side::Left), files.path(Side::Left).display().to_string());
}

#[gpui_kit::test]
fn the_right_pane_replaces_through_the_core_and_undo_restores(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    assert_eq!(replace_all(cx, &o, Side::Right, "b", false, "Z"), 2);
    assert_eq!(texts(cx, &o.view, Side::Right), ("Z\nc\nZ\n".to_owned(), "Z\nc\nZ\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Left).0, SEARCH_LEFT);
    press(cx, &o, "secondary-z");
    assert_eq!(texts(cx, &o.view, Side::Right), (SEARCH_RIGHT.to_owned(), SEARCH_RIGHT.to_owned()));
}

#[gpui_kit::test]
fn a_replacement_follows_the_case_setting(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open(cx, &files);
    assert_eq!(replace_all(cx, &o, Side::Right, "B", false, "Z"), 0);
    assert_eq!(texts(cx, &o.view, Side::Right).0, SEARCH_RIGHT);
    assert_eq!(replace_all(cx, &o, Side::Right, "B", true, "Z"), 2);
    assert_eq!(texts(cx, &o.view, Side::Right).0, "Z\nc\nZ\n");
}

#[gpui_kit::test]
fn a_read_only_right_pane_refuses_a_replacement(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open_with(cx, &files, [false, true]);
    assert_eq!(replaceable(cx, &o.view), [false, false]);
    assert_eq!(replace_all(cx, &o, Side::Right, "b", false, "Z"), 0);
    assert_eq!(texts(cx, &o.view, Side::Right).0, SEARCH_RIGHT);
}

/// Whether each pane's search is open.
fn searching(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [bool; 2] {
    cx.read(|cx| {
        let view = view.read(cx);
        SIDES_OF_TEST.map(|side| view.editor(side).read(cx).search_session().open)
    })
}

#[gpui_kit::test]
fn find_opens_the_focused_panes_search(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    assert_eq!(searching(cx, &o.view), [false, true]);
}

#[gpui_kit::test]
fn the_toolbars_find_opens_the_focused_panes_search(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    act(cx, o.window, |window, cx| window.click(Tool::Find.id(), cx));
    assert_eq!(searching(cx, &o.view), [false, true]);
    focus_at(cx, &o, Side::Left, 0);
    act(cx, o.window, |window, cx| window.click(Tool::Find.id(), cx));
    assert_eq!(searching(cx, &o.view), [true, true]);
}

#[gpui_kit::test]
fn a_chord_bound_to_find_opens_the_focused_panes_search(cx: &mut TestAppContext) {
    let mut bindings = KeyBindings::default();
    bindings.apply(Keybind::parse("ctrl+j=find", Platform::CURRENT).expect("the line reads"));
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let (left, right) = (files.file(Side::Left, false), files.file(Side::Right, false));
    let (opening, _finished) = cx.update(|cx| {
        gpui_kit::init(cx);
        merge_app::init_with(&bindings, cx);
        let finished = Finished::install(cx);
        (merge_app::diff_window::open(left, right, DiffSettings::default(), cx), finished)
    });
    let (window, view) = common::opened(cx, opening);
    act(cx, window, TestWindowExt::render_frame);
    act(cx, window, |window, cx| {
        window.click(pane_id(Side::Right), cx);
    });
    act(cx, window, |window, cx| window.press("ctrl-j", cx));
    assert_eq!(searching(cx, &view), [false, true]);
}

#[gpui_kit::test]
fn each_key_typed_in_a_panes_search_adds_to_the_query(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    for key in ["b", "a", "s", "e"] {
        act(cx, o.window, |window, cx| window.input(key, cx));
        cx.run_until_parked();
    }
    let query =
        cx.read(|cx| o.view.read(cx).editor(Side::Right).read(cx).search_session().query.clone());
    assert_eq!(query, "base");
}

/// The match flashes of the left and right panes. A pane holds one at most.
fn find_flashes(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [Option<Range<usize>>; 2] {
    cx.read(|cx| {
        SIDES_OF_TEST.map(|side| {
            let flashes = view.read(cx).find_flashes(side, cx);
            assert!(flashes.len() <= 1, "{side:?} has flashes {flashes:?}");
            flashes.into_iter().next()
        })
    })
}

/// Set `side`'s search query, as its panel does on each key.
fn search_for(cx: &mut TestAppContext, o: &Opened, side: Side, query: &str) {
    act(cx, o.window, |_, cx| {
        o.view.read(cx).editor(side).clone().update(cx, |state, cx| {
            state.set_search_query(query, true, cx);
        });
    });
    cx.run_until_parked();
}

/// Step `side`'s search to its next match, as its panel's next button does.
fn next_match(cx: &mut TestAppContext, o: &Opened, side: Side) {
    act(cx, o.window, |_, cx| {
        o.view.read(cx).editor(side).clone().update(cx, |state, cx| {
            state.next_search_match(cx);
        });
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_search_step_blinks_the_match(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    search_for(cx, &o, Side::Right, "b");
    assert_eq!(find_flashes(cx, &o.view), NO_FRAMES, "typing blinks nothing");
    // `b` lies at 0..1 and 4..5 on the right; the step goes to the second.
    next_match(cx, &o, Side::Right);
    let on = [None, Some(4..5)];
    let mut seen = vec![find_flashes(cx, &o.view)];
    for _ in 1..BLINK_SAMPLES {
        wait(cx, BLINK);
        seen.push(find_flashes(cx, &o.view));
    }
    assert_eq!(seen, [on.clone(), NO_FRAMES, on.clone(), NO_FRAMES, on, NO_FRAMES]);
}

#[gpui_kit::test]
fn an_edit_that_moves_the_current_match_blinks_nothing(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    search_for(cx, &o, Side::Right, "b");
    next_match(cx, &o, Side::Right);
    wait(cx, BLINK * 5);
    // Typing `b` at the start adds a match before the current one.
    type_at(cx, &o, Side::Right, 0, "b");
    cx.run_until_parked();
    assert_eq!(find_flashes(cx, &o.view), NO_FRAMES);
}

const REVEAL_LINES: usize = 700;
/// A change shorter than the view and taller than half of it, at rows 100-139.
const SHORT_CHANGE: std::ops::Range<usize> = 100..140;
/// A change taller than the view, at rows 200-599.
const TALL_CHANGE: std::ops::Range<usize> = 200..600;

fn two_changes(changed: &str) -> String {
    use std::fmt::Write as _;
    (0..REVEAL_LINES).fold(String::new(), |mut text, n| {
        let prefix =
            if SHORT_CHANGE.contains(&n) || TALL_CHANGE.contains(&n) { changed } else { "l" };
        writeln!(text, "{prefix}{n}").expect("a String takes any write");
        text
    })
}

fn lines_tall(count: usize) -> gpui_kit::Pixels {
    #[expect(clippy::cast_precision_loss, reason = "a few hundred lines")]
    let count = count as f32;
    LINE * count
}

#[gpui_kit::test]
fn navigation_centres_a_change_that_fits_and_tops_one_that_does_not(cx: &mut TestAppContext) {
    let files = Files::new(&two_changes("L"), &two_changes("R"));
    let o = open(cx, &files);
    settle_scroll(cx, o.window);
    let height =
        cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).input_bounds().size.height);
    let short = lines_tall(SHORT_CHANGE.len());
    assert!(short <= height && short * 2. > height, "the short change fits, just");
    assert!(lines_tall(TALL_CHANGE.len()) > height, "the tall change does not fit");
    // Opening goes to the first change: centred, with the room left split above and below.
    let centred = lines_tall(SHORT_CHANGE.start) - (height - short) / 2.;
    assert_eq!(scroll_tops(cx, &o.view), (centred, centred, LINE));

    press(cx, &o, "secondary-down");
    settle_scroll(cx, o.window);
    let top = lines_tall(TALL_CHANGE.start);
    assert_eq!(scroll_tops(cx, &o.view), (top, top, LINE));

    press(cx, &o, "secondary-up");
    settle_scroll(cx, o.window);
    assert_eq!(scroll_tops(cx, &o.view), (centred, centred, LINE));
}

/// The View menu's items and whether each shows a tick.
fn view_ticks(cx: &mut TestAppContext) -> Vec<(String, bool)> {
    let menus = cx.update(|cx| cx.get_menus()).expect("the test platform keeps menus");
    menus
        .into_iter()
        .find(|menu| menu.name.as_ref() == "View")
        .expect("a View menu")
        .items
        .into_iter()
        .filter_map(|item| match item {
            gpui_kit::OwnedMenuItem::Action { name, checked, .. } => Some((name, checked)),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
fn the_view_menu_ticks_what_the_diff_window_shows(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\n", "b\n"));
    act(cx, o.window, |window, _| window.activate_window());
    cx.run_until_parked();
    act(cx, o.window, TestWindowExt::render_frame);
    let ticks = |syntax, wrap, whitespace| {
        // The diff window has no base pane and no result, and these files have no origins,
        // so no Blame item.
        [
            ("Base Pane", false),
            ("Syntax Highlighting", syntax),
            ("Soft Wrap", wrap),
            ("Show Whitespace", whitespace),
            ("Collapse Unchanged", false),
            ("Unified", false),
            ("Sync Result Scrolling", false),
        ]
        .map(|(name, ticked)| (name.to_owned(), ticked))
        .to_vec()
    };
    assert_eq!(view_ticks(cx), ticks(true, false, false));
    let toggle = |cx: &mut TestAppContext, action: &dyn gpui_kit::Action| {
        act(cx, o.window, |window, cx| {
            window.dispatch_action(action.boxed_clone(), cx);
        });
        act(cx, o.window, TestWindowExt::render_frame);
    };
    toggle(cx, &merge_app::ToggleOriginColumn);
    assert_eq!(view_ticks(cx), ticks(true, false, false));
    toggle(cx, &merge_app::ToggleSyntax);
    assert_eq!(view_ticks(cx), ticks(false, false, false));
    toggle(cx, &merge_app::ToggleSoftWrap);
    assert_eq!(view_ticks(cx), ticks(false, true, false));
    toggle(cx, &merge_app::ToggleWhitespace);
    assert_eq!(view_ticks(cx), ticks(false, true, true));
    let shown = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            SIDES_OF_TEST.map(|side| o.view.read(cx).editor(side).read(cx).shows_whitespaces())
        })
    };
    assert_eq!(shown(cx), [true, true]);
    toggle(cx, &merge_app::ToggleWhitespace);
    assert_eq!(shown(cx), [false, false]);
}

/// `side`'s display row of buffer line `line`, and its display row count.
fn display_row(
    cx: &mut TestAppContext,
    view: &Entity<DiffWindow>,
    side: Side,
    line: usize,
) -> (usize, usize) {
    cx.read(|cx| {
        let map = view.read(cx).editor(side).read(cx).display_map();
        (map.buffer_line_to_display_row(line), map.display_row_count())
    })
}

/// The display rows `side`'s buffer line `line` wraps to.
fn wrap_rows(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side, line: usize) -> usize {
    cx.read(|cx| {
        view.read(cx)
            .editor(side)
            .read(cx)
            .display_map()
            .visible_wrap_row_count_for_buffer_line(line)
    })
}

/// A long line on the left against a short one on the right, between equal lines: one
/// changed region whose sides have one line each.
fn long_against_short() -> Files {
    Files::new(&wide_file("a", 400), "a\nshort\nend\n")
}

#[gpui_kit::test]
fn wrapped_panes_stay_level_below_a_long_changed_line(cx: &mut TestAppContext) {
    let settings = DiffSettings { soft_wrap: true, ..DiffSettings::default() };
    let o = open_set(cx, &long_against_short(), &settings);
    settle_scroll(cx, o.window);
    let wrapped = wrap_rows(cx, &o.view, Side::Left, 1);
    assert!(wrapped > 1, "the long line wraps: {wrapped} rows");
    // `end`, line 2 on both sides, sits on the same display row; the right pane takes the
    // long line's extra rows as spacers above it.
    assert_eq!(display_row(cx, &o.view, Side::Right, 2), display_row(cx, &o.view, Side::Left, 2));
    assert_eq!(rows(cx, &o.view, Side::Right).0, [(2, wrapped - 1)]);
    assert_eq!(rows(cx, &o.view, Side::Left).0, []);
}

#[gpui_kit::test]
fn turning_wrap_on_and_off_levels_the_panes_each_time(cx: &mut TestAppContext) {
    let o = open(cx, &long_against_short());
    assert_eq!(rows(cx, &o.view, Side::Right).0, [], "one line each, unwrapped");
    toggle_soft_wrap(cx, &o);
    let wrapped = wrap_rows(cx, &o.view, Side::Left, 1);
    assert!(wrapped > 1, "the long line wraps: {wrapped} rows");
    assert_eq!(rows(cx, &o.view, Side::Right).0, [(2, wrapped - 1)]);
    assert_eq!(display_row(cx, &o.view, Side::Right, 2), display_row(cx, &o.view, Side::Left, 2));
    toggle_soft_wrap(cx, &o);
    assert_eq!(rows(cx, &o.view, Side::Right).0, [], "unwrapped again");
    assert_eq!(display_row(cx, &o.view, Side::Right, 2), (2, 4));
}

/// Equal long lines above the panes' one change, so the rows above it wrap.
const WRAPPED_ABOVE: usize = 30;

#[gpui_kit::test]
fn navigation_reveals_a_change_below_wrapped_lines(cx: &mut TestAppContext) {
    let long = format!("{}\n", "x".repeat(400)).repeat(WRAPPED_ABOVE);
    let files = Files::new(&format!("{long}left\nend\n"), &format!("{long}right\nend\n"));
    let settings = DiffSettings { soft_wrap: true, ..DiffSettings::default() };
    let o = open_set(cx, &files, &settings);
    settle_scroll(cx, o.window);
    assert!(wrap_rows(cx, &o.view, Side::Left, 0) > 1, "the lines above wrap");
    act(cx, o.window, |window, cx| {
        window.click(Tool::NextDifference.id(), cx);
    });
    settle_scroll(cx, o.window);
    let (row, _) = display_row(cx, &o.view, Side::Left, WRAPPED_ABOVE);
    let change_top = LINE * f32::from(u16::try_from(row).expect("a few hundred rows"));
    let view = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).input_bounds().size.height);
    let (left, right, _) = scroll_tops(cx, &o.view);
    assert_eq!(left, right);
    assert!(
        left <= change_top && change_top + LINE <= left + view,
        "the change, rows {change_top:?}.., shows in the pane, {left:?}..{:?}",
        left + view
    );
}

#[gpui_kit::test]
fn a_save_writes_off_the_ui_thread(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-s");
    assert_eq!(files.read(Side::Left), "a\n", "not written yet");
    let path = files.path(Side::Left).display().to_string();
    assert_eq!(title(cx, &o.view, Side::Left), path.clone() + MODIFIED);
    cx.run_until_parked();
    assert_eq!(files.read(Side::Left), "xa\n");
    assert_eq!(title(cx, &o.view, Side::Left), path);
}

#[gpui_kit::test]
fn an_edit_while_saving_keeps_the_marker(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-s");
    type_at(cx, &o, Side::Left, 0, "y");
    cx.run_until_parked();
    assert_eq!(files.read(Side::Left), "xa\n");
    let expected = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), expected);
}

#[gpui_kit::test]
fn the_windows_own_save_changes_nothing_after_an_edit_while_saving(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-s");
    type_at(cx, &o, Side::Left, 0, "y");
    cx.run_until_parked();
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt(), "the file holds the window's own save");
    assert_eq!(texts(cx, &o.view, Side::Left).0, "yxa\n");
}

#[gpui_kit::test]
fn a_change_on_disk_after_a_reload_is_not_taken_for_the_windows_save(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    save(cx, &o);
    std::fs::write(files.path(Side::Left), "other\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    assert_eq!(texts(cx, &o.view, Side::Left).0, "other\n");
    // The file goes back to the bytes the window once saved: a change all the same.
    std::fs::write(files.path(Side::Left), "xa\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    assert_eq!(texts(cx, &o.view, Side::Left).0, "xa\n");
}

#[gpui_kit::test]
fn saves_land_in_the_order_asked(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-s");
    type_at(cx, &o, Side::Left, 0, "y");
    press(cx, &o, "secondary-s");
    cx.run_until_parked();
    assert_eq!(files.read(Side::Left), "yxa\n");
    let path = files.path(Side::Left).display().to_string();
    assert_eq!(title(cx, &o.view, Side::Left), path);
}

#[gpui_kit::test]
fn closing_with_save_exits_once_the_write_lands(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    // What the file holds when the window exits.
    let at_exit = Rc::new(RefCell::new(None));
    let seen = Rc::clone(&at_exit);
    let path = files.path(Side::Left);
    cx.update(|cx| {
        cx.set_global(merge_app::Finish::new(move |_, _| {
            *seen.borrow_mut() = Some(std::fs::read_to_string(&path).expect("left"));
        }));
    });
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(SAVE);
    cx.run_until_parked();
    assert_eq!(at_exit.borrow().as_deref(), Some("xa\n"));
}

// Collapsed unchanged regions (spec §5).

/// Typed: `jj-core`'s regex dependencies add `PartialEq<Span>` impls for `Range`.
const NO_LINES: [Range<usize>; 0] = [];
const NO_NOTES: [(usize, String); 0] = [];

/// `n` lines, `l00` to `l{n-1}`, each ending in a newline.
fn numbered_lines(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("l{i:02}\n")).collect()
}

/// `numbered_lines(n)` on the left, with line `changed` replaced on the right.
fn one_change(n: usize, changed: usize) -> Files {
    let left = numbered_lines(n);
    let mut right = left.clone();
    "changed\n".clone_into(&mut right[changed]);
    Files::new(&left.concat(), &right.concat())
}

fn collapsed(context_lines: usize) -> DiffSettings {
    DiffSettings { collapsing: Collapsing { on: true, context_lines }, ..DiffSettings::default() }
}

fn open_collapsed(cx: &mut TestAppContext, files: &Files, context_lines: usize) -> Opened {
    open_set(cx, files, &collapsed(context_lines))
}

/// The lines `side`'s editor hides.
fn hidden(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> Vec<Range<usize>> {
    cx.read(|cx| view.read(cx).editor(side).read(cx).display_map().hidden_lines().to_vec())
}

/// The fold rows' notes on `side`: the line each sits above, and its text.
fn fold_notes(
    cx: &mut TestAppContext,
    view: &Entity<DiffWindow>,
    side: Side,
) -> Vec<(usize, String)> {
    cx.read(|cx| {
        view.read(cx)
            .editor(side)
            .read(cx)
            .spacer_notes()
            .iter()
            .filter(|note| !note.text().is_empty())
            .map(|note| (note.line(), note.text().to_string()))
            .collect()
    })
}

/// The display row of each fold row on `side`: the last spacer row above its line.
fn fold_row_rows(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> Vec<usize> {
    let lines: Vec<usize> = fold_notes(cx, view, side).into_iter().map(|(line, _)| line).collect();
    cx.read(|cx| {
        let map = view.read(cx).editor(side).read(cx).display_map();
        lines
            .into_iter()
            .map(|line| {
                if line < map.buffer_line_count() {
                    map.buffer_line_to_display_row(line) - 1
                } else {
                    map.display_row_count() - 1
                }
            })
            .collect()
    })
}

fn display_rows(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [usize; 2] {
    cx.read(|cx| {
        SIDES_OF_TEST
            .map(|side| view.read(cx).editor(side).read(cx).display_map().display_row_count())
    })
}

fn toggle_collapse(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o.window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::ToggleCollapseUnchanged), cx);
    });
    act(cx, o.window, TestWindowExt::render_frame);
}

/// A press on the spacer row above `line` of `side`, as the editor reports it.
fn click_spacer(cx: &mut TestAppContext, o: &Opened, side: Side, line: usize) {
    act(cx, o.window, |_, cx| {
        o.view.read(cx).editor(side).clone().update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::SpacerClick { line });
        });
    });
    act(cx, o.window, TestWindowExt::render_frame);
}

#[gpui_kit::test]
fn the_panes_open_whole_by_default(cx: &mut TestAppContext) {
    let o = open(cx, &one_change(20, 10));
    for side in SIDES_OF_TEST {
        assert_eq!(hidden(cx, &o.view, side), NO_LINES, "{side:?}");
        assert_eq!(fold_notes(cx, &o.view, side), NO_NOTES, "{side:?}");
    }
}

#[gpui_kit::test]
fn the_setting_collapses_unchanged_regions_to_their_context(cx: &mut TestAppContext) {
    // 0..10 unchanged, 10 changed, 11..20 unchanged; three lines of context face the change.
    let o = open_collapsed(cx, &one_change(20, 10), 3);
    for side in SIDES_OF_TEST {
        assert_eq!(hidden(cx, &o.view, side), [0..7, 14..20], "{side:?}");
        assert_eq!(
            fold_notes(cx, &o.view, side),
            [(7, "7 unchanged lines".to_owned()), (20, "6 unchanged lines".to_owned())],
            "{side:?}"
        );
    }
    // 21 editor lines, the last empty: 13 hidden, two fold rows.
    assert_eq!(display_rows(cx, &o.view), [10, 10]);
}

#[gpui_kit::test]
fn the_context_lines_setting_sets_what_stays(cx: &mut TestAppContext) {
    let o = open_collapsed(cx, &one_change(20, 10), 5);
    assert_eq!(hidden(cx, &o.view, Side::Left), [0..5, 16..20]);
}

#[gpui_kit::test]
fn with_no_context_the_panes_stay_level_round_a_deletion(cx: &mut TestAppContext) {
    // Left line 1 is gone on the right; the right's filler row sits above a hidden line.
    let left = numbered_lines(10);
    let mut right = left.clone();
    right.remove(1);
    let o = open_collapsed(cx, &Files::new(&left.concat(), &right.concat()), 0);
    assert_eq!(hidden(cx, &o.view, Side::Left), [2..10]);
    assert_eq!(hidden(cx, &o.view, Side::Right), [1..9]);
    assert_eq!(display_rows(cx, &o.view), [4, 4]);
    // l00, then the deleted line or its filler, then the fold row.
    assert_eq!(fold_row_rows(cx, &o.view, Side::Left), [2]);
    assert_eq!(fold_row_rows(cx, &o.view, Side::Right), [2]);
}

#[gpui_kit::test]
fn the_action_collapses_and_expands_every_region(cx: &mut TestAppContext) {
    let o = open(cx, &one_change(20, 10));
    toggle_collapse(cx, &o);
    assert_eq!(hidden(cx, &o.view, Side::Right), [0..7, 14..20]);
    click_spacer(cx, &o, Side::Right, 7);
    assert_eq!(hidden(cx, &o.view, Side::Right), [14..20]);
    toggle_collapse(cx, &o);
    assert_eq!(hidden(cx, &o.view, Side::Right), NO_LINES);
    assert_eq!(fold_notes(cx, &o.view, Side::Right), NO_NOTES);
    toggle_collapse(cx, &o);
    assert_eq!(hidden(cx, &o.view, Side::Right), [0..7, 14..20], "every region folds again");
}

#[gpui_kit::test]
fn a_click_on_a_fold_row_expands_its_fold_in_both_panes(cx: &mut TestAppContext) {
    let o = open_collapsed(cx, &one_change(20, 10), 3);
    click_spacer(cx, &o, Side::Left, 20);
    for side in SIDES_OF_TEST {
        assert_eq!(hidden(cx, &o.view, side), [0..7], "{side:?}");
        assert_eq!(fold_notes(cx, &o.view, side), [(7, "7 unchanged lines".to_owned())]);
    }
    // A spacer that is no fold row opens nothing.
    click_spacer(cx, &o, Side::Left, 3);
    assert_eq!(hidden(cx, &o.view, Side::Left), [0..7]);
}

#[gpui_kit::test]
fn an_opened_region_stays_open_after_an_edit_above_it(cx: &mut TestAppContext) {
    let o = open_collapsed(cx, &one_change(20, 10), 3);
    click_spacer(cx, &o, Side::Left, 20);
    // A new line at the start of the changed left line 10, which shows.
    type_at(cx, &o, Side::Left, "l00\n".len() * 10, "x\n");
    wait(cx, DIFF_DEBOUNCE);
    // Left: 0..10 unchanged, 10..12 changed, 12..21 unchanged and open.
    for side in SIDES_OF_TEST {
        assert_eq!(hidden(cx, &o.view, side), [0..7], "{side:?}");
    }
}

#[gpui_kit::test]
fn an_edit_inside_a_fold_opens_it(cx: &mut TestAppContext) {
    // 0..30 unchanged, 30 changed, 31..40 unchanged: the first fold hides 0..27.
    let o = open_collapsed(cx, &one_change(40, 30), 3);
    assert_eq!(hidden(cx, &o.view, Side::Right), [0..27, 34..40]);
    // Replace l05, a hidden line, on the right.
    act(cx, o.window, |window, cx| {
        o.view.read(cx).editor(Side::Right).clone().update(cx, |state, cx| {
            state.set_search_query("l05", false, cx);
            state.replace_all_search_matches("L05", window, cx);
        });
    });
    wait(cx, DIFF_DEBOUNCE);
    // The regions round the new change share lines with the opened fold, so neither folds.
    for side in SIDES_OF_TEST {
        assert_eq!(hidden(cx, &o.view, side), [34..40], "{side:?}");
    }
}

#[gpui_kit::test]
fn a_search_step_into_a_fold_opens_it_and_shows_the_match(cx: &mut TestAppContext) {
    // 200 lines, line 10 changed: the last fold hides 14..200.
    let o = open_collapsed(cx, &one_change(200, 10), 3);
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    search_for(cx, &o, Side::Right, "l150");
    next_match(cx, &o, Side::Right);
    settle_scroll(cx, o.window);
    for side in SIDES_OF_TEST {
        assert_eq!(hidden(cx, &o.view, side), [0..7], "{side:?}");
    }
    assert_row_shows(cx, &o, Side::Right, 150);
}

#[gpui_kit::test]
fn collapse_all_after_a_search_keeps_the_match_folded(cx: &mut TestAppContext) {
    let o = open_collapsed(cx, &one_change(200, 10), 3);
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    search_for(cx, &o, Side::Right, "l150");
    next_match(cx, &o, Side::Right);
    toggle_collapse(cx, &o);
    toggle_collapse(cx, &o);
    assert_eq!(hidden(cx, &o.view, Side::Right), [0..7, 14..200]);
}

#[gpui_kit::test]
fn an_opened_region_that_turns_into_a_change_and_back_folds_again(cx: &mut TestAppContext) {
    let o = open_collapsed(cx, &one_change(20, 10), 3);
    click_spacer(cx, &o, Side::Right, 20);
    // Right lines 11..20 become changed: the opened region is gone.
    act(cx, o.window, |window, cx| {
        o.view.read(cx).editor(Side::Right).clone().update(cx, |state, cx| {
            state.focus(window, cx);
            state.set_search_query("l1", false, cx);
            state.replace_all_search_matches("X", window, cx);
        });
    });
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(hidden(cx, &o.view, Side::Right), [0..7]);
    press(cx, &o, "secondary-z");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(hidden(cx, &o.view, Side::Right), [0..7, 14..20], "a new region folds");
}

/// Assert that `line` of `side` lies wholly inside its pane's view.
fn assert_row_shows(cx: &mut TestAppContext, o: &Opened, side: Side, line: usize) {
    let (row, top, height, line_height) = cx.read(|cx| {
        let state = o.view.read(cx).editor(side).read(cx);
        (
            state.display_map().buffer_line_to_display_row(line),
            -state.scroll_offset().y,
            state.input_bounds().size.height,
            state.line_height().expect("laid out"),
        )
    });
    let row_top = line_height * u16::try_from(row).map(f32::from).expect("a test row fits u16");
    assert!(
        row_top >= top && row_top + line_height <= top + height,
        "row {row} at {row_top:?} outside {top:?} + {height:?}"
    );
}

#[gpui_kit::test]
fn a_jump_scrolls_to_the_difference_past_folds(cx: &mut TestAppContext) {
    // Changes at 100 and 300 of 400 lines: folds above each.
    let left = numbered_lines(400);
    let mut right = left.clone();
    "x\n".clone_into(&mut right[100]);
    "y\n".clone_into(&mut right[300]);
    let o = open_collapsed(cx, &Files::new(&left.concat(), &right.concat()), 3);
    press(cx, &o, "secondary-down");
    settle_scroll(cx, o.window);
    let row = cx.read(|cx| {
        o.view.read(cx).editor(Side::Right).read(cx).display_map().buffer_line_to_display_row(300)
    });
    // A fold row, 97..100, 100, 101..104, a fold row, 297..300: line 300 is row 12.
    assert_eq!(row, 12);
    assert_row_shows(cx, &o, Side::Right, 300);
}

#[gpui_kit::test]
fn both_diff_editors_mark_unusual_characters(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    let marks = cx.read(|cx| {
        [Side::Left, Side::Right]
            .map(|side| crate::unusual::marks(o.view.read(cx).editor(side).read(cx).char_marker()))
    });
    assert_eq!(marks, [Some(crate::unusual::EDITOR_MARKS); 2]);
}

/// What the clipboard holds before a patch copy, so a copy of nothing shows.
const CLIPBOARD_BEFORE: &str = "before";

/// Lines 1 to 11 against the same with lines 2 and 10 changed: two hunks at 3 lines of
/// context, since 7 lines lie between the changes, one more than twice the context. Digits
/// start no function name.
const ELEVEN_LEFT: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n";
const ELEVEN_RIGHT: &str = "1\ntwo\n3\n4\n5\n6\n7\n8\n9\nten\n11\n";
const FIRST_HUNK: &str = "@@ -1,5 +1,5 @@\n 1\n-2\n+two\n 3\n 4\n 5\n";
const SECOND_HUNK: &str = "@@ -7,5 +7,5 @@\n 7\n 8\n 9\n-10\n+ten\n 11\n";

/// Fill the clipboard with [`CLIPBOARD_BEFORE`], run `action` from the focus, let the copy
/// land, and give the clipboard's text.
fn copy_patch(cx: &mut TestAppContext, o: &Opened, action: impl gpui_kit::Action) -> String {
    cx.update(|cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(CLIPBOARD_BEFORE.to_owned()));
    });
    act(cx, o.window, |window, cx| window.dispatch_action(Box::new(action), cx));
    cx.run_until_parked();
    cx.read_from_clipboard().and_then(|item| item.text()).expect("the clipboard holds text")
}

fn headers(files: &Files) -> String {
    patch_headers(files.path(Side::Left).as_ref(), files.path(Side::Right).as_ref())
}

#[gpui_kit::test]
fn copy_as_patch_copies_every_change_headed_by_the_pane_titles(cx: &mut TestAppContext) {
    let files = Files::new(ELEVEN_LEFT, ELEVEN_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    assert_eq!(
        copy_patch(cx, &o, merge_app::CopyAsPatch),
        format!("{}{FIRST_HUNK}{SECOND_HUNK}", headers(&files))
    );
}

#[gpui_kit::test]
fn copy_difference_as_patch_copies_the_change_at_the_caret(cx: &mut TestAppContext) {
    let files = Files::new(ELEVEN_LEFT, ELEVEN_RIGHT);
    let o = open(cx, &files);
    // Right byte 20 is the start of `ten`: 1, two and 3 to 9 take 2 + 4 + 7 × 2 bytes.
    focus_at(cx, &o, Side::Right, 20);
    assert_eq!(
        copy_patch(cx, &o, merge_app::CopyDifferenceAsPatch),
        format!("{}{SECOND_HUNK}", headers(&files))
    );
    // Left byte 2 is the start of `2`.
    focus_at(cx, &o, Side::Left, 2);
    assert_eq!(
        copy_patch(cx, &o, merge_app::CopyDifferenceAsPatch),
        format!("{}{FIRST_HUNK}", headers(&files))
    );
}

#[gpui_kit::test]
fn copy_difference_as_patch_outside_a_difference_copies_nothing(cx: &mut TestAppContext) {
    let files = Files::new(ELEVEN_LEFT, ELEVEN_RIGHT);
    let o = open(cx, &files);
    // Left byte 8 is the start of `5`, unchanged.
    focus_at(cx, &o, Side::Left, 8);
    assert_eq!(copy_patch(cx, &o, merge_app::CopyDifferenceAsPatch), CLIPBOARD_BEFORE);
}

#[gpui_kit::test]
fn copy_as_patch_of_equal_files_copies_nothing(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "a\n");
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Left, 0);
    assert_eq!(copy_patch(cx, &o, merge_app::CopyAsPatch), CLIPBOARD_BEFORE);
}

#[gpui_kit::test]
fn copy_as_patch_after_an_edit_waits_for_the_recompute_and_shows_the_edit(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 2, "x");
    assert!(title(cx, &o.view, Side::Right).ends_with(MODIFIED));
    // No clock advance: the copy does not wait out the debounce.
    assert_eq!(
        copy_patch(cx, &o, merge_app::CopyAsPatch),
        format!("{}@@ -1,3 +1,3 @@\n a\n-b\n+xb\n c\n", headers(&files))
    );
}

#[gpui_kit::test]
fn an_edit_drops_a_copy_waiting_for_the_recompute(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 2, "x");
    cx.update(|cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(CLIPBOARD_BEFORE.to_owned()));
    });
    act(cx, o.window, |window, cx| window.dispatch_action(Box::new(merge_app::CopyAsPatch), cx));
    type_at(cx, &o, Side::Right, 0, "y");
    wait(cx, DIFF_DEBOUNCE);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(CLIPBOARD_BEFORE));
}

/// The unified pane's text, or none while it is hidden.
fn unified_text(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
    cx.read(|cx| o.view.read(cx).unified_editor().map(|e| e.read(cx).text().to_string()))
}

fn unified_labels(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
    cx.read(|cx| {
        let view = o.view.read(cx).unified_view().expect("the unified pane shows");
        (0..view.line_count()).map(|line| view.label(line)).collect()
    })
}

fn unified_caret(cx: &mut TestAppContext, o: &Opened) -> usize {
    cx.read(|cx| o.view.read(cx).unified_editor().expect("shown").read(cx).cursor())
}

fn toggle_unified(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o.window, |window, cx| window.dispatch_action(Box::new(merge_app::ToggleUnified), cx));
    cx.run_until_parked();
    act(cx, o.window, TestWindowExt::render_frame);
}

#[gpui_kit::test]
fn view_unified_shows_each_change_deleted_above_inserted_with_both_numbers(
    cx: &mut TestAppContext,
) {
    let files = Files::new("a\nb\nc\n", "a\nB\nc\n");
    let o = open(cx, &files);
    // The menu bar shows the active window's ticks.
    act(cx, o.window, |window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(unified_text(cx, &o), None);
    toggle_unified(cx, &o);
    assert_eq!(unified_text(cx, &o).as_deref(), Some("a\nb\nB\nc\n"));
    assert_eq!(unified_labels(cx, &o), ["  1   1", "  2    ", "      2", "  3   3"]);
    let mut bands = cx.read(|cx| o.view.read(cx).unified_band_ranges(cx));
    bands.sort_by_key(|range| range.start);
    // `b` deleted, then `B` inserted.
    assert_eq!(bands, [2..4, 4..6]);
    let ticked = view_ticks(cx).into_iter().find(|(name, _)| name == "Unified");
    assert_eq!(ticked, Some(("Unified".to_owned(), true)));
    toggle_unified(cx, &o);
    assert_eq!(unified_text(cx, &o), None);
}

#[gpui_kit::test]
fn the_unified_panes_current_difference_takes_an_edge_bar(cx: &mut TestAppContext) {
    // Unified: 1, 2 → two, 3 4 5 6, 7 → seven; changes start at unified lines 1 and 7.
    let files = Files::new("1\n2\n3\n4\n5\n6\n7\n", "1\ntwo\n3\n4\n5\n6\nseven\n");
    let o = open(cx, &files);
    toggle_unified(cx, &o);
    let bars = |cx: &mut TestAppContext| cx.read(|cx| o.view.read(cx).unified_edge_bars(cx));
    press(cx, &o, "secondary-down");
    cx.run_until_parked();
    // 2\n then two\n: bytes 2..8.
    assert_eq!(bars(cx), [2..8]);
    press(cx, &o, "secondary-down");
    cx.run_until_parked();
    // 7\n then seven\n: from byte 16 to the end, 24.
    assert_eq!(bars(cx), [16..24]);
    // Unified line 3, unchanged: no bar.
    let editor = cx.read(|cx| o.view.read(cx).unified_editor().expect("shown").clone());
    editor.update(cx, |state, cx| state.set_selected_range(8..8, cx));
    cx.run_until_parked();
    assert_eq!(bars(cx), Vec::<Range<usize>>::new());
}

#[gpui_kit::test]
fn the_diff_layout_setting_opens_the_unified_pane(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let settings = DiffSettings { layout: DiffLayout::Unified, ..DiffSettings::default() };
    let o = open_files_with(
        cx,
        files.file(Side::Left, false),
        files.file(Side::Right, false),
        &settings,
    );
    assert_eq!(unified_text(cx, &o).as_deref(), Some("a\nb\n"));
    assert_eq!(unified_labels(cx, &o), ["  1    ", "      1"]);
}

/// The hidden side-by-side panes would take the keys, and Cancel would not close.
#[gpui_kit::test]
fn a_window_opened_unified_has_the_keys_in_the_unified_pane(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let settings = DiffSettings { layout: DiffLayout::Unified, ..DiffSettings::default() };
    let o = open_files_with(
        cx,
        files.file(Side::Left, false),
        files.file(Side::Right, false),
        &settings,
    );
    let focused = act(cx, o.window, |window, cx| {
        let editor = o.view.read(cx).unified_editor().expect("shown").read(cx);
        editor.focus_handle(cx).is_focused(window)
    });
    assert!(focused, "the unified pane has the focus");
    press(cx, &o, "secondary-w");
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
}

/// Two changes, at lines 1 and 6 of each side.
const TWO_LEFT: &str = "1\n2\n3\n4\n5\n6\n7\n";
const TWO_RIGHT: &str = "1\ntwo\n3\n4\n5\n6\nseven\n";

/// A window on [`TWO_LEFT`] and [`TWO_RIGHT`] told to open at `lines`.
fn open_at(cx: &mut TestAppContext, lines: [Range<usize>; 2], layout: DiffLayout) -> Opened {
    let files = Files::new(TWO_LEFT, TWO_RIGHT);
    let settings = DiffSettings { open_at: Some(lines), layout, ..DiffSettings::default() };
    let [left, right] = [Side::Left, Side::Right].map(|side| files.file(side, true));
    open_files_with(cx, left, right, &settings)
}

#[gpui_kit::test]
fn the_window_opens_on_the_difference_that_holds_the_lines_asked_for(cx: &mut TestAppContext) {
    let o = open_at(cx, [6..7, 6..7], DiffLayout::SideBySide);
    // The left's line 6 starts at byte 12; the right's at 2 + 4 + 4 × 2 = 14, for 6 bytes.
    assert_eq!(edge_bars(cx, &o.view), [Some(12..14), Some(14..20)]);
}

#[gpui_kit::test]
fn a_difference_far_down_is_in_view_when_the_window_opens_on_it(cx: &mut TestAppContext) {
    const LINES: usize = 400;
    const FAR: usize = 300;
    let left = numbered_lines(LINES);
    let mut right = left.clone();
    for line in [1, FAR] {
        "changed\n".clone_into(&mut right[line]);
    }
    let files = Files::new(&left.concat(), &right.concat());
    for layout in [DiffLayout::SideBySide, DiffLayout::Unified] {
        let lines = [FAR..FAR + 1, FAR..FAR + 1];
        let settings = DiffSettings { open_at: Some(lines), layout, ..DiffSettings::default() };
        let [left, right] = [Side::Left, Side::Right].map(|side| files.file(side, true));
        let o = open_files_with(cx, left, right, &settings);
        settle_scroll(cx, o.window);
        // The first change adds a unified line above this one.
        let row = if layout == DiffLayout::Unified { FAR + 1 } else { FAR };
        let scrolled = cx.read(|cx| {
            let view = o.view.read(cx);
            let editor = view.unified_editor().unwrap_or_else(|| view.editor(Side::Left));
            -editor.read(cx).scroll_offset().y
        });
        let top = row_height(row) - scrolled;
        assert!(top >= Pixels::ZERO && top < viewport_height(cx, &o), "{layout:?}: {top:?}");
    }
}

#[gpui_kit::test]
fn the_window_opens_on_the_first_difference_when_none_holds_the_lines(cx: &mut TestAppContext) {
    let o = open_at(cx, [3..4, 3..4], DiffLayout::SideBySide);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..4), Some(2..6)]);
}

#[gpui_kit::test]
fn the_unified_pane_opens_on_the_difference_that_holds_the_lines(cx: &mut TestAppContext) {
    let o = open_at(cx, [6..7, 6..7], DiffLayout::Unified);
    // Unified line 7, `7`, starts at byte 2 + 2 + 4 + 4 × 2 = 16.
    assert_eq!(unified_caret(cx, &o), 16);
}

#[gpui_kit::test]
fn next_and_previous_difference_move_the_unified_caret(cx: &mut TestAppContext) {
    // Unified: 1, 2 → two, 3 4 5 6, 7 → seven; changes start at unified lines 1 and 7.
    let files = Files::new("1\n2\n3\n4\n5\n6\n7\n", "1\ntwo\n3\n4\n5\n6\nseven\n");
    let o = open(cx, &files);
    toggle_unified(cx, &o);
    assert_eq!(unified_text(cx, &o).as_deref(), Some("1\n2\ntwo\n3\n4\n5\n6\n7\nseven\n"));
    press(cx, &o, "secondary-down");
    // Line 1 starts at byte 2.
    assert_eq!(unified_caret(cx, &o), 2);
    press(cx, &o, "secondary-down");
    // Line 7 starts at byte 2 + 2 + 4 + 4 × 2 = 16.
    assert_eq!(unified_caret(cx, &o), 16);
    press(cx, &o, "secondary-down");
    assert_eq!(unified_caret(cx, &o), 16, "no difference after the last");
    press(cx, &o, "secondary-up");
    assert_eq!(unified_caret(cx, &o), 2);
}

#[gpui_kit::test]
fn the_unified_pane_follows_a_reload_from_disk(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\n", "a\nb\n");
    let o = open(cx, &files);
    toggle_unified(cx, &o);
    assert_eq!(unified_text(cx, &o).as_deref(), Some("a\nb\n"));
    std::fs::write(files.path(Side::Right), "a\nc\n").expect("written");
    disk_changed(cx, &o, Side::Right);
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(unified_text(cx, &o).as_deref(), Some("a\nb\nc\n"));
    assert_eq!(unified_labels(cx, &o), ["  1   1", "  2    ", "      2"]);
}

#[gpui_kit::test]
fn copy_difference_as_patch_in_the_unified_pane_takes_its_caret(cx: &mut TestAppContext) {
    let files = Files::new(ELEVEN_LEFT, ELEVEN_RIGHT);
    let o = open(cx, &files);
    toggle_unified(cx, &o);
    press(cx, &o, "secondary-down");
    press(cx, &o, "secondary-down");
    assert_eq!(
        copy_patch(cx, &o, merge_app::CopyDifferenceAsPatch),
        format!("{}{SECOND_HUNK}", headers(&files))
    );
}

#[gpui_kit::test]
fn the_view_toggles_reach_the_unified_pane(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    toggle_unified(cx, &o);
    let whitespace = |cx: &mut TestAppContext| {
        cx.read(|cx| o.view.read(cx).unified_editor().expect("shown").read(cx).shows_whitespaces())
    };
    assert!(!whitespace(cx));
    act(cx, o.window, |window, cx| {
        window.dispatch_action(Box::new(merge_app::ToggleWhitespace), cx);
    });
    assert!(whitespace(cx));
}
