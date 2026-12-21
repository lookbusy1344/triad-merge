//! Headless tests of the merge window under `--commands` (spec §6.1): it opens with the
//! commands of the file applied, each one step of Undo.

use crate::common;
use merge_core::index::RegionIx;

use common::{open_with, press, texts};
use gpui_kit::TestAppContext;
use merge_app::WindowSettings;
use merge_core::document::Command;
use merge_core::edit::{EditBatch, TextPatch};
use merge_core::merge3::Source;
use merge_core::testing::doc;

/// Regions: `a`, the conflict of line 2, `c`, the conflict of line 4.
const BASE: &str = "a\nb\nc\nd\n";
const LEFT: &str = "a\nL\nc\nL2\n";
const RIGHT: &str = "a\nR\nc\nR2\n";

/// The text of the merge with the first `count` picks of [`picks`] applied.
fn text_after(count: usize) -> String {
    let mut merge = doc(BASE, LEFT, RIGHT);
    for pick in picks().into_iter().take(count) {
        merge.apply(pick).expect("the pick applies");
    }
    merge.text()
}

fn picks() -> Vec<Command> {
    vec![
        Command::Pick { region: RegionIx::new(1), sources: vec![Source::Side(1)] },
        Command::Pick { region: RegionIx::new(3), sources: vec![Source::Side(0)] },
    ]
}

#[gpui_kit::test]
fn proposed_commands_apply_in_the_window_each_one_step_of_undo(cx: &mut TestAppContext) {
    let settings = WindowSettings { proposed: picks(), ..WindowSettings::default() };
    let (window, view, _) = open_with(cx, doc(BASE, LEFT, RIGHT), &settings);
    let resolved = "a\nR\nc\nL2\n";
    assert_eq!(text_after(2), resolved);
    assert_eq!(texts(cx, &view), (resolved.to_owned(), resolved.to_owned()));
    for undone in [1, 0] {
        press(cx, window, "secondary-z");
        let expected = text_after(undone);
        assert_eq!(texts(cx, &view), (expected.clone(), expected), "{undone} picks left");
    }
}

/// A proposed edit changes the result pane that the user reviews, and Undo removes it there.
#[gpui_kit::test]
fn a_proposed_edit_shows_in_the_result_pane(cx: &mut TestAppContext) {
    // "a\n" ends at byte 2: the edit puts "X" in front of the conflict of line 2.
    let edit = Command::Edit(EditBatch(vec![TextPatch { range: 2..2, text: "X".to_owned() }]));
    let settings = WindowSettings { proposed: vec![edit], ..WindowSettings::default() };
    let (window, view, _) = open_with(cx, doc(BASE, LEFT, RIGHT), &settings);
    let (editor, document) = texts(cx, &view);
    // The conflict of line 2 is open: the result holds both sides, left first.
    assert_eq!(document, "a\nXL\nR\nc\nL2\nR2\n");
    assert_eq!(editor, document);
    press(cx, window, "secondary-z");
    let (editor, document) = texts(cx, &view);
    assert_eq!(document, doc(BASE, LEFT, RIGHT).text());
    assert_eq!(editor, document);
}
