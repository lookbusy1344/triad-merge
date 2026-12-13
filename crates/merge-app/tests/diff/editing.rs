use super::*;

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
