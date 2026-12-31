//! Headless tests of the two-way diff window (spec §6.1; DESIGN.md §A6.5).
#![expect(
    clippy::single_range_in_vec_init,
    reason = "expected values are lists of hidden line ranges, some with one range"
)]

use crate::common;
use merge_core::index::RegionIx;

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Finished, act, named, settle_scroll, wait};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, Entity, Focusable, Pixels, Role, ScrollDelta, TestAppContext, point, px, size,
};
use merge_app::ExitCode;
use merge_app::diff_window::{
    DIFF_DEBOUNCE, DIFF_GUTTER_ID, DIFF_RULER_ID, DiffFile, DiffSettings, DiffWindow, Origin,
    copy_id, move_pill_id, pane_id,
};
use merge_app::notice::Lasting;
use merge_app::toolbar::Tool;
use merge_config::settings::{Collapsing, DiffLayout};
use merge_core::diff2::{Kind2, Region2, Side};
use merge_core::testing::patch_headers;
use merge_core::text::Text;
use merge_session::diff_tool::Tool as DiffTool;
use tempfile::TempDir;

mod alignment;
mod bands;
mod collapse;
mod copy;
mod editing;
mod encoding;
mod lookalikes;
mod measure;
mod moves;
mod navigation;
mod navigation_feedback;
mod patch;
mod reload;
mod ruler;
mod save;
mod scroll;
mod search;
mod toolbar;
mod unified;
mod window;
mod wrap;

const JUST_BEFORE: Duration = Duration::from_millis(99);

const ONE_MS: Duration = Duration::from_millis(1);

const MODIFIED: &str = " ●";

const SIDES_OF_TEST: [Side; 2] = [Side::Left, Side::Right];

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
    let finished = Finished::default();
    let settings = settings.clone();
    let (window, view) = common::open_rendered(cx, |cx| {
        merge_app::diff_window::open(left, right, settings, finished.finish(), cx)
    });
    Opened { window, view, finished }
}

/// Open the window on `files`, and run `at_end` when it finishes.
fn open_observed(
    cx: &mut TestAppContext,
    files: &Files,
    at_end: impl Fn(ExitCode) + 'static,
) -> Opened {
    let [left, right] = [Side::Left, Side::Right].map(|side| files.file(side, false));
    let finish = merge_app::Finish::new(move |code, _| at_end(code));
    let (window, view) = common::open_rendered(cx, |cx| {
        merge_app::diff_window::open(left, right, DiffSettings::default(), finish, cx)
    });
    Opened { window, view, finished: Finished::default() }
}

fn open(cx: &mut TestAppContext, files: &Files) -> Opened {
    open_with(cx, files, [false, false])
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

/// Tell the window that `side`'s file changed on disk, as its watcher does.
fn disk_changed(cx: &mut TestAppContext, o: &Opened, side: Side) {
    let view = o.view.clone();
    act(cx, o.window, |window, cx| {
        view.update(cx, |view, cx| view.disk_changed(side, window, cx));
    });
    cx.run_until_parked();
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

pub(crate) const JJ_BANNER: &str = "Read-only temporary copies from jj diff --tool: to edit the working \
    copy, run triad-merge diff PATH";

pub(crate) const GIT_BANNER: &str = "Read-only temporary copies from git difftool: to edit the working \
    copy, run triad-merge diff PATH";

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

const SCROLL_LINES: usize = 200;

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

fn viewport_height(cx: &mut TestAppContext, o: &Opened) -> Pixels {
    let mut height = Pixels::ZERO;
    act(cx, o.window, |window, _| height = window.viewport_size().height);
    height
}

fn row_height(n: usize) -> Pixels {
    LINE * f32::from(u16::try_from(n).expect("a few thousand rows"))
}

fn open_set(cx: &mut TestAppContext, files: &Files, settings: &DiffSettings) -> Opened {
    open_files_with(cx, files.file(Side::Left, false), files.file(Side::Right, false), settings)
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

const SHRINK_LEFT: &str = "a\nb\nc\nd\ne\n";

const SHRINK_RIGHT: &str = "a\nB\nc\nD\ne\n";

/// `l0` to `l999`, with line 500 changed on the right.
fn thousand(changed: bool) -> String {
    (0..1000)
        .map(|n| if changed && n == 500 { "X\n".to_owned() } else { format!("l{n}\n") })
        .collect()
}

/// Across the ruler, inside its 12 px.
const ACROSS: Pixels = px(6.);

/// Click the right pane's ruler `line` lines of its 1000 down.
fn click_ruler(cx: &mut TestAppContext, o: &Opened, line: f32) {
    act(cx, o.window, |window, cx| {
        let height = f32::from(window.find(DIFF_RULER_ID).bounds().size.height);
        window.click_at(DIFF_RULER_ID, point(ACROSS, px(line / 1000. * height)), cx);
    });
    settle_scroll(cx, o.window);
}

/// After a jump the region's frame blinks for 500 ms in each pane where the region has
/// lines: shown and hidden in turn, each for `BLINK`, starting shown and ending hidden.
const BLINK: Duration = Duration::from_millis(100);

/// The blink's samples: at the jump, then after each `BLINK`.
const BLINK_SAMPLES: usize = 6;

/// No frame in either pane.
const NO_FRAMES: [Option<Range<usize>>; 2] = [None, None];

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

/// `n` lines, `l00` to `l{n-1}`, each ending in a newline.
fn numbered_lines(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("l{i:02}\n")).collect()
}

fn collapsed(context_lines: usize) -> DiffSettings {
    DiffSettings { collapsing: Collapsing { on: true, context_lines }, ..DiffSettings::default() }
}

fn open_collapsed(cx: &mut TestAppContext, files: &Files, context_lines: usize) -> Opened {
    open_set(cx, files, &collapsed(context_lines))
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

fn unified_caret(cx: &mut TestAppContext, o: &Opened) -> usize {
    cx.read(|cx| o.view.read(cx).unified_editor().expect("shown").read(cx).cursor())
}

fn toggle_unified(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o.window, |window, cx| window.dispatch_action(Box::new(merge_app::ToggleUnified), cx));
    cx.run_until_parked();
    act(cx, o.window, TestWindowExt::render_frame);
}
