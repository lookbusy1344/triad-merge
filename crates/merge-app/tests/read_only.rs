//! Headless tests of the read-only merge window (spec §7.5.4): it shows how a later version
//! of a jj change resolved a conflict, takes no pick, edit, undo or save, and closes at once.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use merge_app::conflict_view::StandIn;
use merge_app::diff_window::{DiffFile, DiffSettings};
use merge_app::toolbar::{MORE_ID, SAVE_AND_EXIT_ID, SAVE_ID, Tool};
use merge_app::window::{Editing, pick_id};
use merge_app::{ExitCode, MergeWindow, WindowSettings};
use merge_core::document::{Command, MergeDocument};
use merge_core::merge3::{Kind, Source};
use merge_view::rows::RowIx;

use crate::common::{self, Finished, act, click, press, texts, type_text};

const LEFT: usize = 0;
const RIGHT_PANE: usize = 1;
/// The conflict's row in the top panes: after the first line, `a`.
const CONFLICT_ROW: RowIx = RowIx::new(1);
/// The result as the later version resolved it: the left side's line.
const RESOLVED: &str = "a\nL\nc\n";

/// One conflict between unchanged lines, taken as the left side, as `load_resolved` takes a
/// later version's resolution before the window opens.
fn resolved() -> MergeDocument {
    let mut doc = common::doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n");
    let region =
        doc.region_ixs().find(|&ix| doc.region(ix).kind == Kind::Conflict).expect("one conflict");
    doc.apply(Command::Pick { region, sources: vec![Source::Side(LEFT)] }).expect("it picks");
    doc
}

/// A read-only merge window on [`resolved`] that would write to `output` if it saved.
fn open(
    cx: &mut TestAppContext,
    output: &std::path::Path,
) -> (AnyWindowHandle, Entity<MergeWindow>, Finished) {
    let settings = WindowSettings {
        editing: Editing::ReadOnly,
        destination: Some(merge_session::resolve::Destination::file_at(output.to_owned())),
        ..WindowSettings::default()
    };
    common::open_with(cx, resolved(), &settings)
}

#[gpui_kit::test]
fn no_pick_edit_or_undo_changes_the_result(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (window, view, _) = open(cx, &dir.path().join("out"));
    press(cx, window, "secondary-alt-down");
    press(cx, window, "secondary-2");
    click(cx, window, pick_id(RIGHT_PANE, CONFLICT_ROW));
    type_text(cx, window, "x");
    press(cx, window, "secondary-z");
    cx.run_until_parked();
    assert_eq!(texts(cx, &view), (RESOLVED.to_owned(), RESOLVED.to_owned()));
}

#[gpui_kit::test]
fn save_and_save_and_exit_write_nothing_and_finish_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let output = dir.path().join("out");
    let (window, _, finished) = open(cx, &output);
    press(cx, window, "secondary-s");
    press(cx, window, "secondary-q");
    press(cx, window, "secondary-shift-s");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "Save Copy As asks for no path");
    assert!(!output.exists());
    assert_eq!(finished.codes(), []);
}

#[gpui_kit::test]
fn cancel_closes_at_once_with_2(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (window, _, finished) = open(cx, &dir.path().join("out"));
    press(cx, window, "secondary-w");
    assert!(!cx.has_pending_prompt());
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
}

#[gpui_kit::test]
fn the_toolbar_holds_no_picks_or_undo_and_keeps_navigation(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (window, _, _) = open(cx, &dir.path().join("out"));
    let present = act(cx, window, |window, cx| {
        window.render_frame(cx);
        [Tool::Left.id(), Tool::Right.id(), MORE_ID.into(), Tool::Undo.id(), Tool::Redo.id()]
            .into_iter()
            .chain([SAVE_ID.into(), SAVE_AND_EXIT_ID.into()])
            .chain([Tool::NextConflict.id(), Tool::Find.id()])
            .map(|id| window.try_find(id).is_some())
            .collect::<Vec<_>>()
    });
    assert_eq!(present, [false, false, false, false, false, false, false, true, true]);
}

/// A stand-in for a diff of two versions, as conflicts open in place of the diff window.
fn stand_in() -> Box<StandIn> {
    let side = |text: &str, title: &str| {
        DiffFile::revision(merge_core::text::Text::from_utf8(text.to_owned()), title)
    };
    Box::new(StandIn::new(side("a\n", "before"), side("b\n", "after"), DiffSettings::default()))
}

#[gpui_kit::test]
fn a_read_only_merge_that_stands_for_a_diff_ends_as_the_diff_would(cx: &mut TestAppContext) {
    let settings = WindowSettings {
        editing: Editing::ReadOnly,
        stands_for: Some(stand_in()),
        ..WindowSettings::default()
    };
    let (window, _, finished) = common::open_with(cx, resolved(), &settings);
    press(cx, window, "secondary-w");
    assert_eq!(finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn a_merge_that_stands_for_a_diff_ends_with_0_though_cancelled(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = WindowSettings {
        destination: Some(merge_session::resolve::Destination::file_at(dir.path().join("out"))),
        stands_for: Some(stand_in()),
        ..WindowSettings::default()
    };
    let unchanged = common::doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n");
    let (window, _, finished) = common::open_with(cx, unchanged, &settings);
    press(cx, window, "secondary-w");
    assert!(!cx.has_pending_prompt(), "nothing changed since it opened");
    assert_eq!(finished.codes(), [ExitCode::Resolved]);
}

/// Spec §6.3: a read-only merge's toolbar shows its labels from 636 px, as it has no picks,
/// no undo and no write buttons.
const READ_ONLY_LABELS: gpui_kit::Pixels = gpui_kit::px(636.);

#[gpui_kit::test]
fn a_read_only_merge_shows_its_labels_from_its_own_width(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (window, _, _) = open(cx, &dir.path().join("out"));
    let badge = merge_app::window::CONFLICT_BADGE_ID;
    let at = |cx: &mut TestAppContext, width| {
        crate::tools::toolbar_at(cx, window, width, Tool::PreviousDifference, [badge, badge])
    };
    assert_eq!(at(cx, READ_ONLY_LABELS), (true, true));
    assert!(!at(cx, READ_ONLY_LABELS - gpui_kit::px(1.)).0);
}
