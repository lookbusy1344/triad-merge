//! `TRIAD_MEASURE=diff-recompute` in the diff window (DESIGN.md §A6.7): one character typed
//! for each recompute, each landing timed, then exit 2 without writing.

#![expect(clippy::panic, reason = "test helpers outside `#[test]` panic on a failed check")]

use super::*;

use std::time::Instant;

use merge_app::measure::{Measure, Mode};

const RECOMPUTES: usize = 3;
/// Draws enough for a run of [`RECOMPUTES`] recomputes.
const MAX_DRAWS: usize = 20 * RECOMPUTES;

/// Ten lines; lines 2, 5 and 8 differ, so regions 1, 3 and 5 are the changes.
const LEFT: &str = "l0\nl1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\n";
const RIGHT: &str = "l0\nl1\nL2\nl3\nl4\nL5\nl6\nl7\nL8\nl9\n";

fn measured(cx: &mut TestAppContext, files: &Files, read_only: [bool; 2]) -> Opened {
    let settings = DiffSettings {
        measure: Some(Measure {
            mode: Mode::DiffRecompute,
            frames: RECOMPUTES,
            started: Instant::now(),
        }),
        ..DiffSettings::default()
    };
    open_files_with(
        cx,
        files.file(Side::Left, read_only[0]),
        files.file(Side::Right, read_only[1]),
        &settings,
    )
}

/// Draw, then let a recompute wait out its debounce and land, until the run finishes.
fn run_to_end(cx: &mut TestAppContext, o: &Opened) {
    for _ in 0..MAX_DRAWS {
        if !o.finished.codes().is_empty() {
            return;
        }
        act(cx, o.window, TestWindowExt::render_frame);
        wait(cx, DIFF_DEBOUNCE);
    }
    panic!("the run did not finish in {MAX_DRAWS} draws");
}

#[gpui_kit::test]
fn diff_recompute_types_at_the_middle_change_and_times_each_landing(cx: &mut TestAppContext) {
    let files = Files::new(LEFT, RIGHT);
    let o = measured(cx, &files, [false, false]);
    run_to_end(cx, &o);
    assert_eq!(o.finished.codes(), [ExitCode::Cancelled]);
    let expected = LEFT.replace("l5\n", "xxxl5\n");
    assert_eq!(texts(cx, &o.view, Side::Left), (expected.clone(), expected));
    assert_eq!(texts(cx, &o.view, Side::Right).0, RIGHT);
    let report = cx.read(|cx| o.view.read(cx).measured().cloned()).expect("the run reported");
    assert_eq!(report.mode, Mode::DiffRecompute);
    assert_eq!(report.work.count, RECOMPUTES, "one landing timed for each keystroke");
    assert!(
        cx.read(|cx| o.view.read(cx).document().regions_current()),
        "the last keystroke's recompute landed before the report"
    );
    assert_eq!(files.read(Side::Left), LEFT, "a measured run writes nothing");
}

#[gpui_kit::test]
fn diff_recompute_with_both_sides_read_only_types_nothing_and_ends(cx: &mut TestAppContext) {
    let files = Files::new(LEFT, RIGHT);
    let o = measured(cx, &files, [true, true]);
    run_to_end(cx, &o);
    assert_eq!(o.finished.codes(), [ExitCode::Cancelled]);
    assert_eq!(texts(cx, &o.view, Side::Left).0, LEFT);
    assert_eq!(texts(cx, &o.view, Side::Right).0, RIGHT);
    assert!(cx.read(|cx| o.view.read(cx).measured().is_none()));
}

#[gpui_kit::test]
fn diff_recompute_types_into_the_right_when_the_left_is_read_only(cx: &mut TestAppContext) {
    let files = Files::new(LEFT, RIGHT);
    let o = measured(cx, &files, [true, false]);
    run_to_end(cx, &o);
    assert_eq!(o.finished.codes(), [ExitCode::Cancelled]);
    assert_eq!(texts(cx, &o.view, Side::Left).0, LEFT);
    let expected = RIGHT.replace("L5\n", "xxxL5\n");
    assert_eq!(texts(cx, &o.view, Side::Right), (expected.clone(), expected));
}
