//! Headless tests of the window that keeps or drops a path's change whole, as
//! `triad-merge edit` opens it for a path with no lines (spec §6.1).

use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use merge_app::ExitCode;
use merge_app::decorations::TITLE_BAR_ID;
use merge_app::notice::FAILURE_ID;
use merge_app::whole_window::{self, SAVE_ID, WholeStart, WholeWindow, version_id};
use merge_config::settings::{DEFAULT_COLOURS, Theme};
use merge_content::ByteLimit;
use merge_core::merge3::{LEFT, RIGHT};
use merge_session::edit;
use merge_session::invocation::Edit;
use tempfile::TempDir;

use crate::common::tool_window::{Kind, assert_frame};
use crate::common::{act, click_and_wait as click, is_selected, label, press_and_wait as press};

const BEFORE: &[u8] = b"a\0b";
const AFTER: &[u8] = b"a\0bcd";

struct Opened {
    dir: TempDir,
    started: crate::common::Started<WholeWindow>,
}

impl Opened {
    fn output(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    fn written(&self) -> Vec<u8> {
        std::fs::read(self.output()).expect("OUTPUT")
    }
}

/// The window on a path that held `left`, none when the change adds it, and now `right`.
/// OUTPUT holds `right`, as jj leaves it.
fn opened(cx: &mut TestAppContext, left: Option<&[u8]>, right: &[u8]) -> Opened {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = |name: &str| dir.path().join(name);
    if let Some(left) = left {
        std::fs::write(path("left"), left).expect("written");
    }
    for name in ["right", "out"] {
        std::fs::write(path(name), right).expect("written");
    }
    let edit = Edit { left: path("left"), right: path("right"), output: path("out"), title: None };
    let (_, target) =
        edit::load(&edit, dir.path(), ByteLimit::default()).expect("loads").expect("an entry");
    assert!(target.whole());
    let start = WholeStart {
        title: "img/a.png".to_owned(),
        target,
        theme: Theme::Dark,
        colours: DEFAULT_COLOURS,
        text: gpui_kit::px(10.),
    };
    let started = crate::common::start_tool(cx, start, whole_window::start);
    Opened { dir, started }
}

#[gpui_kit::test]
fn the_window_names_the_path_and_its_two_versions_with_the_change_kept(cx: &mut TestAppContext) {
    let opened = opened(cx, Some(BEFORE), AFTER);
    let window = opened.started.window;
    assert_frame(cx, window, None, (SAVE_ID, Kind::Text), version_id(LEFT));
    let shown = ["img", "a.png"].join(std::path::MAIN_SEPARATOR_STR);
    assert_eq!(label(cx, window, TITLE_BAR_ID), shown);
    assert_eq!(label(cx, window, version_id(LEFT)), "Parent Binary file 3 bytes");
    assert_eq!(label(cx, window, version_id(RIGHT)), "Change Binary file 5 bytes");
    let selected = [LEFT, RIGHT].map(|side| is_selected(cx, window, version_id(side)));
    assert_eq!(selected, [false, true]);
    assert!(cx.read(|cx| cx.theme().is_dark()), "the theme setting holds");
}

#[gpui_kit::test]
fn save_and_exit_keeps_the_change(cx: &mut TestAppContext) {
    let opened = opened(cx, Some(BEFORE), AFTER);
    press(cx, opened.started.window, "secondary-q");
    assert_eq!(opened.written(), AFTER);
    assert_eq!(opened.started.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn the_parents_row_drops_it(cx: &mut TestAppContext) {
    let opened = opened(cx, Some(BEFORE), AFTER);
    let window = opened.started.window;
    click(cx, window, version_id(LEFT));
    assert_eq!(opened.written(), AFTER, "a click alone writes nothing");
    click(cx, window, SAVE_ID);
    assert_eq!(opened.written(), BEFORE);
    assert_eq!(opened.started.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn the_keys_choose_and_write(cx: &mut TestAppContext) {
    let opened = opened(cx, None, b"");
    let window = opened.started.window;
    assert_eq!(label(cx, window, version_id(LEFT)), "Parent No file");
    assert_eq!(label(cx, window, version_id(RIGHT)), "Change Empty file 0 bytes");
    press(cx, window, "up");
    press(cx, window, "enter");
    assert!(!opened.output().exists(), "a dropped addition is absent");
    assert_eq!(opened.started.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn leaving_writes_nothing_and_exits_with_2(cx: &mut TestAppContext) {
    for key in ["escape", "secondary-w"] {
        let opened = opened(cx, Some(BEFORE), AFTER);
        press(cx, opened.started.window, "up");
        press(cx, opened.started.window, key);
        assert_eq!(opened.written(), AFTER, "{key}");
        assert_eq!(opened.started.finished.codes(), [ExitCode::Cancelled], "{key}");
    }
}

/// The run goes on, so another choice or a cancel is still open.
#[gpui_kit::test]
fn a_failed_write_shows_why_and_stays_open(cx: &mut TestAppContext) {
    let opened = opened(cx, Some(BEFORE), AFTER);
    let window = opened.started.window;
    std::fs::remove_file(opened.dir.path().join("left")).expect("removed");
    press(cx, window, "up");
    press(cx, window, "enter");
    let shown = label(cx, window, FAILURE_ID);
    let start = format!("Cannot write {}", opened.output().display());
    assert!(shown.to_lowercase().starts_with(&start.to_lowercase()), "{shown}");
    assert_eq!(opened.written(), AFTER);
    assert_eq!(opened.started.finished.codes(), []);
    press(cx, window, "down");
    press(cx, window, "enter");
    assert_eq!(opened.started.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn a_write_that_fails_while_a_close_waits_keeps_the_window(cx: &mut TestAppContext) {
    let opened = opened(cx, Some(BEFORE), AFTER);
    let window = opened.started.window;
    std::fs::remove_file(opened.dir.path().join("left")).expect("removed");
    press(cx, window, "up");
    act(cx, window, |window, cx| window.click(SAVE_ID, cx));
    assert!(!VisualTestContext::from_window(window, cx).simulate_close());
    cx.run_until_parked();
    assert_eq!(opened.started.finished.codes(), []);
    let shown = label(cx, window, FAILURE_ID).to_lowercase();
    let start = format!("Cannot write {}", opened.output().display()).to_lowercase();
    assert!(shown.starts_with(&start), "{shown}");
}
