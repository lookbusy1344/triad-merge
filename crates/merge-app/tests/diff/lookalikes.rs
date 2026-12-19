use super::*;
use merge_app::origin_column::Visibility;
use merge_app::window::{LOOKALIKE_COUNT_ID, LOOKALIKE_UNCHECKED_ID};

/// Longer than an editor's text rests before its frames are found again.
const PAST_SETTLE: Duration = Duration::from_secs(1);

/// No frame.
const NONE: Vec<Range<usize>> = Vec::new();

/// `is_аdmin`, with Cyrillic а at bytes 3..5.
const MIXED: &str = "is_\u{0430}dmin\n";

fn frames(cx: &mut TestAppContext, o: &Opened) -> [Vec<Range<usize>>; 2] {
    cx.read(|cx| [Side::Left, Side::Right].map(|side| o.view.read(cx).lookalike_frames(side, cx)))
}

/// The status bar's count of lookalike characters, or none while it hides.
fn count(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
    act(cx, o.window, |window, cx| {
        window.render_frame(cx);
        window
            .try_find(LOOKALIKE_COUNT_ID)
            .map(|count| count.label().unwrap_or_default().to_owned())
    })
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
    wait(cx, PAST_SETTLE);
    assert_eq!(frames(cx, &o), [vec![3..5], NONE]);
    assert_eq!(count(cx, &o).as_deref(), Some("1 lookalike"));
    let named = "U\\+0430 CYRILLIC SMALL LETTER A\\, not ASCII a";
    assert_eq!(hover(cx, &o, Side::Left, 3).as_deref(), Some(named));
    assert_eq!(hover(cx, &o, Side::Right, 0), None);
}

#[gpui_kit::test]
fn the_count_adds_the_lookalikes_of_both_sides(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MIXED, MIXED));
    wait(cx, PAST_SETTLE);
    assert_eq!(count(cx, &o).as_deref(), Some("2 lookalikes"));
}

#[gpui_kit::test]
fn an_edit_frames_the_lookalike_it_types(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(MIXED, "plain\n"));
    wait(cx, PAST_SETTLE);
    // Cyrillic о before `plain`: `оplain` is a word with ASCII.
    type_at(cx, &o, Side::Right, 0, "\u{043E}");
    wait(cx, PAST_SETTLE);
    assert_eq!(frames(cx, &o), [vec![3..5], vec![0..2]]);
    assert_eq!(count(cx, &o).as_deref(), Some("2 lookalikes"));
}

#[gpui_kit::test]
fn the_setting_off_frames_nothing_in_the_diff_window(cx: &mut TestAppContext) {
    let settings = DiffSettings { lookalikes: Visibility::Hidden, ..DiffSettings::default() };
    let o = open_set(cx, &Files::new(MIXED, MIXED), &settings);
    wait(cx, PAST_SETTLE);
    assert_eq!(frames(cx, &o), [NONE, NONE]);
    assert_eq!(count(cx, &o), None);
    assert_eq!(hover(cx, &o, Side::Left, 3), None);
}

#[gpui_kit::test]
fn the_unified_pane_frames_its_lookalikes(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\n", MIXED));
    toggle_unified(cx, &o);
    wait(cx, PAST_SETTLE);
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
fn the_unified_pane_parses_each_side_alone(cx: &mut TestAppContext) {
    // The right side removes the block comment around a line with an en dash: the dash is
    // code on the right, and the unified pane shows the right side's line. The unified text
    // holds the deleted `/*` and `*/` around it.
    let line = "let a = b \u{2013} c;\n";
    let (_dir, o) = open_rust(cx, &format!("/*\n{line}*/\n"), line);
    wait(cx, PAST_SETTLE);
    assert_eq!(frames(cx, &o), [NONE, vec![10..13]]);
    toggle_unified(cx, &o);
    wait(cx, PAST_SETTLE);
    // Unified: `/*` deleted (0..3), then the unchanged line, its dash at 3 + 10..13.
    let shown = cx.read(|cx| o.view.read(cx).unified_lookalike_frames(cx));
    assert_eq!(shown, Some(vec![13..16]));
}

/// The status bar's note that punctuation is not checked, or none while it hides.
fn unchecked_note(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
    act(cx, o.window, |window, cx| {
        window.render_frame(cx);
        window
            .try_find(LOOKALIKE_UNCHECKED_ID)
            .map(|note| note.label().unwrap_or_default().to_owned())
    })
}

#[gpui_kit::test]
fn a_side_that_does_not_parse_notes_its_unchecked_punctuation(cx: &mut TestAppContext) {
    let (_dir, o) = open_rust(cx, "fn a() {}\n", &crate::lookalikes::broken_rust());
    wait(cx, PAST_SETTLE);
    assert_eq!(unchecked_note(cx, &o).as_deref(), Some("Punctuation not checked: Right"));
}

#[gpui_kit::test]
fn two_sides_that_do_not_parse_both_show_in_the_note(cx: &mut TestAppContext) {
    let broken = crate::lookalikes::broken_rust();
    let (_dir, o) = open_rust(cx, &format!("fn a() {{}}\n{broken}"), &broken);
    wait(cx, PAST_SETTLE);
    let note = unchecked_note(cx, &o);
    assert_eq!(note.as_deref(), Some("Punctuation not checked: Left, Right"));
}

#[gpui_kit::test]
fn sides_that_parse_show_no_unchecked_note(cx: &mut TestAppContext) {
    let line = "let a = b \u{2013} c;\n";
    let (_dir, o) = open_rust(cx, line, line);
    wait(cx, PAST_SETTLE);
    assert_eq!(unchecked_note(cx, &o), None);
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
    wait(cx, PAST_SETTLE);
    let [shown, _] = frames(cx, &o);
    assert!(shown.len() < DENSE_LINES / 2, "{} frames", shown.len());
    assert_eq!(shown, near_the_viewport(cx, &o));
    // Far down: the frames follow the viewport.
    let line = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).line_height());
    wheel(cx, &o, Side::Left, line.expect("laid out") * 1000.);
    wait(cx, PAST_SETTLE);
    let [shown, _] = frames(cx, &o);
    assert!(shown.first().is_some_and(|first| first.start > dense_mark(500).start));
    assert_eq!(shown, near_the_viewport(cx, &o));
    assert_eq!(count(cx, &o).as_deref(), Some("2000 lookalikes"));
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
fn an_edit_moves_the_frames_until_the_search_lands(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&DENSE_LINE.repeat(DENSE_LINES), "plain\n"));
    wait(cx, PAST_SETTLE);
    let before = frames(cx, &o)[0].clone();
    // A line put above the marks moves each of them down by its length.
    let inserted = "a\n";
    type_at(cx, &o, Side::Left, 0, inserted);
    let moved: Vec<_> = before
        .iter()
        .map(|bytes| bytes.start + inserted.len()..bytes.end + inserted.len())
        .collect();
    assert_eq!(frames(cx, &o)[0], moved);
    // A scroll before the search lands puts no frame on an old place of a mark.
    let line = cx.read(|cx| o.view.read(cx).editor(Side::Left).read(cx).line_height());
    wheel(cx, &o, Side::Left, line.expect("laid out") * 1000.);
    let shown = frames(cx, &o)[0].clone();
    assert!(on_marks(&shown, inserted.len()), "{shown:?}");
    // The search loads the frames near the new viewport.
    wait(cx, PAST_SETTLE);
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
    wait(cx, PAST_SETTLE);
    let [shown, _] = frames(cx, &o);
    for line in changed - 3..=changed + 3 {
        assert!(shown.contains(&dense_mark(line)), "line {line}: {shown:?}");
    }
    assert!(shown.len() < DENSE_LINES / 10, "{} frames", shown.len());
}
