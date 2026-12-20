use super::*;
use merge_app::origin_column::Visibility;

/// No frame.
const NONE: Vec<Range<usize>> = Vec::new();

/// `is_аdmin`, with Cyrillic а at bytes 3..5.
const MIXED: &str = "is_\u{0430}dmin\n";

fn frames(cx: &mut TestAppContext, o: &Opened) -> [Vec<Range<usize>>; 2] {
    cx.read(|cx| [Side::Left, Side::Right].map(|side| o.view.read(cx).lookalike_frames(side, cx)))
}

/// The text of `side`'s hover after it is asked about `offset`, or none.
fn hover(cx: &mut TestAppContext, o: &Opened, side: Side, offset: usize) -> Option<String> {
    let editor = cx.read(|cx| o.view.read(cx).editor(side).clone());
    act(cx, o.window, |window, cx| {
        editor.update(cx, |state, cx| {
            state.set_selected_range(offset..offset, cx);
            state.show_hover(window, cx);
        });
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let hover = editor.read(cx).hover_popover()?;
        // Another kind of hover shows as its debug text, which no assertion expects.
        Some(match &hover.hover.contents {
            lsp_types::HoverContents::Markup(markup) => markup.value.clone(),
            other => format!("{other:?}"),
        })
    })
}

#[gpui_kit::test]
fn both_panes_frame_their_lookalikes(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MIXED, "plain\n"));
    cx.run_until_parked();
    assert_eq!(frames(cx, &o), [vec![3..5], NONE]);
    let named = "U\\+0430 CYRILLIC SMALL LETTER A\\, not ASCII a";
    assert_eq!(hover(cx, &o, Side::Left, 3).as_deref(), Some(named));
    assert_eq!(hover(cx, &o, Side::Right, 0), None);
}

#[gpui_kit::test]
fn an_edit_frames_the_lookalike_it_types(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MIXED, "plain\n"));
    cx.run_until_parked();
    // Cyrillic о before `plain`: `оplain` is a word with ASCII.
    type_at(cx, &o, Side::Right, 0, "\u{043E}");
    assert_eq!(frames(cx, &o), [vec![3..5], vec![0..2]]);
}

#[gpui_kit::test]
fn the_setting_off_frames_nothing_in_the_diff_window(cx: &mut TestAppContext) {
    let settings = DiffSettings { lookalikes: Visibility::Hidden, ..DiffSettings::default() };
    let o = open_set(cx, &Files::new(MIXED, MIXED), &settings);
    cx.run_until_parked();
    assert_eq!(frames(cx, &o), [NONE, NONE]);
    assert_eq!(hover(cx, &o, Side::Left, 3), None);
}

#[gpui_kit::test]
fn the_unified_pane_frames_its_lookalikes(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\n", MIXED));
    toggle_unified(cx, &o);
    cx.run_until_parked();
    // Unified: `a` deleted (0..2), then `is_аdmin` inserted, its а at 2 + 3..5.
    let shown = cx.read(|cx| o.view.read(cx).unified_lookalike_frames(cx));
    assert_eq!(shown, Some(vec![5..7]));
}

/// The diff window over `left` and `right`, both Rust files.
fn open_rust(cx: &mut TestAppContext, left: &str, right: &str) -> (TempDir, Opened) {
    let dir = tempfile::tempdir().expect("tempdir");
    let [left, right] = [("left.rs", left), ("right.rs", right)].map(|(name, text)| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).expect("writable");
        DiffFile {
            origin: Origin::File(path),
            text: Text::decode(text.as_bytes().to_vec()).expect("decodes"),
            read_only: false,
        }
    });
    let o = open_files_with(cx, left, right, &DiffSettings::default());
    (dir, o)
}

#[gpui_kit::test]
fn code_frames_punctuation_in_comments_in_each_pane(cx: &mut TestAppContext) {
    // The right side removes the block comment around a line with an en dash. Both sides
    // mark the dash. The unified text holds the deleted `/*` and `*/` around the line.
    let line = "let a = b \u{2013} c;\n";
    let (_dir, o) = open_rust(cx, &format!("/*\n{line}*/\n"), line);
    cx.run_until_parked();
    assert_eq!(frames(cx, &o), [vec![3 + 10..3 + 13], vec![10..13]]);
    toggle_unified(cx, &o);
    cx.run_until_parked();
    // Unified: `/*` deleted (0..3), then the unchanged line, its dash at 3 + 10..13.
    let shown = cx.read(|cx| o.view.read(cx).unified_lookalike_frames(cx));
    assert_eq!(shown, Some(vec![13..16]));
}

/// Lines of `x_а`, 5 bytes each, with Cyrillic а at bytes 2..4 of each.
const DENSE_LINE: &str = "x_\u{0430}\n";

/// Lines in a dense file: many screens.
const DENSE_LINES: usize = 2000;

/// The frame on line `line` of a dense file.
fn dense_mark(line: usize) -> Range<usize> {
    let start = line * DENSE_LINE.len();
    start + 2..start + 4
}

/// The frames the left pane of a dense file must hold: the marks on its visible lines and
/// on as many lines again above and below them.
fn near_the_viewport(cx: &mut TestAppContext, o: &Opened) -> Vec<Range<usize>> {
    let lines = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).visible_row_range());
    let lines = lines.expect("the pane is laid out");
    let first = lines.start.saturating_sub(lines.len());
    let end = (lines.end + lines.len()).min(DENSE_LINES);
    (first..end).map(dense_mark).collect()
}

#[gpui_kit::test]
fn a_dense_file_frames_the_lookalikes_near_the_viewport(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&DENSE_LINE.repeat(DENSE_LINES), "plain\n"));
    cx.run_until_parked();
    let [shown, _] = frames(cx, &o);
    assert!(shown.len() < DENSE_LINES / 2, "{} frames", shown.len());
    assert_eq!(shown, near_the_viewport(cx, &o));
    // Far down: the frames follow the viewport.
    let line = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).line_height());
    wheel(cx, &o, Side::Left, line.expect("laid out") * 1000.);
    cx.run_until_parked();
    let [shown, _] = frames(cx, &o);
    assert!(shown.first().is_some_and(|first| first.start > dense_mark(500).start));
    assert_eq!(shown, near_the_viewport(cx, &o));
}

/// Whether each of `shown` frames a mark of a dense file with `inserted` bytes put before it.
fn on_marks(shown: &[Range<usize>], inserted: usize) -> bool {
    shown.iter().all(|bytes| {
        bytes.start.checked_sub(inserted).is_some_and(|start| {
            let mark = dense_mark(start / DENSE_LINE.len());
            *bytes == (mark.start + inserted..mark.end + inserted)
        })
    })
}

#[gpui_kit::test]
fn an_edit_frames_the_marks_near_the_viewport_at_once(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&DENSE_LINE.repeat(DENSE_LINES), "plain\n"));
    cx.run_until_parked();
    // A line put above the marks moves each of them down by its length.
    let inserted = "a\n";
    type_at(cx, &o, Side::Left, 0, inserted);
    let shown = frames(cx, &o)[0].clone();
    let first = dense_mark(0);
    assert_eq!(shown.first(), Some(&(first.start + inserted.len()..first.end + inserted.len())));
    assert!(on_marks(&shown, inserted.len()), "{shown:?}");
    // A scroll after the edit loads the frames near the new viewport, at their new places.
    let line = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).line_height());
    wheel(cx, &o, Side::Left, line.expect("laid out") * 1000.);
    let shown = frames(cx, &o)[0].clone();
    assert!(shown.first().is_some_and(|first| first.start > dense_mark(500).start));
    assert!(on_marks(&shown, inserted.len()), "{shown:?}");
}

#[gpui_kit::test]
fn a_collapsed_dense_file_frames_the_lookalikes_of_the_lines_it_shows(cx: &mut TestAppContext) {
    // One change at line 1000: the pane shows it and three lines around it, and hides the
    // rest of the 2000 marked lines.
    let left = DENSE_LINE.repeat(DENSE_LINES);
    let changed = DENSE_LINES / 2;
    let right = format!(
        "{}x_b\n{}",
        DENSE_LINE.repeat(changed),
        DENSE_LINE.repeat(DENSE_LINES - changed - 1)
    );
    let o = open_collapsed(cx, &Files::new(&left, &right), 3);
    cx.run_until_parked();
    let [shown, _] = frames(cx, &o);
    for line in changed - 3..=changed + 3 {
        assert!(shown.contains(&dense_mark(line)), "line {line}: {shown:?}");
    }
    assert!(shown.len() < DENSE_LINES / 10, "{} frames", shown.len());
}

/// One line of `x_а ` units, 5 bytes each, with Cyrillic а at bytes 2..4 of each: 100 000
/// bytes, far wider than the pane.
const LONG_UNITS: usize = 20_000;
const LONG_UNIT: &str = "x_\u{0430} ";

#[gpui_kit::test]
fn a_long_line_frames_the_lookalikes_near_the_part_it_shows(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&format!("{}\n", LONG_UNIT.repeat(LONG_UNITS)), "plain\n"));
    cx.run_until_parked();
    let [shown, _] = frames(cx, &o);
    let units: Vec<_> = (0..shown.len()).map(|m| 5 * m + 2..5 * m + 4).collect();
    assert_eq!(shown, units, "the marks from the start of the line, in a row");
    assert!(shown.len() < LONG_UNITS / 4, "{} frames", shown.len());
    // The hover reads only the part under the pointer, far past the frames.
    let far = 5 * (LONG_UNITS - 10) + 2;
    let named = "U\\+0430 CYRILLIC SMALL LETTER A\\, not ASCII a";
    assert_eq!(hover(cx, &o, Side::Left, far).as_deref(), Some(named));
    assert_eq!(hover(cx, &o, Side::Left, far + 2), None);
}
