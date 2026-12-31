use std::cell::RefCell;
use std::rc::Rc;

use super::*;

const SAVE: &str = "Save";

const DISCARD: &str = "Discard";

const KEEP_EDITING: &str = "Keep Editing";

const CANNOT_SAVE: &str = "Cannot save the file";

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
    cx.simulate_prompt_answer("Keep Editing");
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
    cx.simulate_prompt_answer("Keep Editing");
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
    // Left's file as it is when the window finishes.
    let on_finish = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&on_finish);
    let left = files.path(Side::Left);
    let o = open_observed(cx, &files, move |code| {
        let text = std::fs::read_to_string(&left).expect("left reads");
        record.borrow_mut().push((code, text));
    });
    type_at(cx, &o, Side::Left, 0, "x");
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
    cx.simulate_prompt_answer("Keep Editing");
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
    cx.simulate_prompt_answer("Keep Editing");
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
    // Right's file as it is when the window finishes.
    let on_finish = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&on_finish);
    let right = files.path(Side::Right);
    let o = open_observed(cx, &files, move |code| {
        let text = std::fs::read_to_string(&right).expect("right reads");
        record.borrow_mut().push((code, text));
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
    // What the file holds when the window exits.
    let at_exit = Rc::new(RefCell::new(None));
    let seen = Rc::clone(&at_exit);
    let path = files.path(Side::Left);
    let o = open_observed(cx, &files, move |_| {
        *seen.borrow_mut() = Some(std::fs::read_to_string(&path).expect("left"));
    });
    type_at(cx, &o, Side::Left, 0, "x");
    press(cx, &o, "secondary-w");
    cx.simulate_prompt_answer(SAVE);
    cx.run_until_parked();
    assert_eq!(at_exit.borrow().as_deref(), Some("xa\n"));
}

#[gpui_kit::test]
fn two_sides_that_cannot_be_saved_ask_one_time_and_try_again_saves_both(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    for side in [Side::Left, Side::Right] {
        type_at(cx, &o, side, 0, "x");
        // A directory where the file was: the write's rename cannot replace it.
        std::fs::remove_file(files.path(side)).expect("removed");
        std::fs::create_dir(files.path(side)).expect("a directory");
    }
    press(cx, &o, "secondary-q");
    cx.run_until_parked();
    let (message, detail) = cx.pending_prompt().expect("a question");
    assert_eq!(message, CANNOT_SAVE);
    let lines: Vec<_> = detail.lines().collect();
    assert_eq!(lines.len(), 2, "{detail}");
    for (line, side) in lines.iter().zip([Side::Left, Side::Right]) {
        let start = format!("cannot write {}: ", files.path(side).display());
        assert!(line.starts_with(&start), "{line}");
        std::fs::remove_dir(files.path(side)).expect("the directory goes");
    }
    cx.simulate_prompt_answer("Try Again");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "one question for the two sides");
    assert_eq!((files.read(Side::Left), files.read(Side::Right)), ("xa\n".into(), "xb\n".into()));
    // Try Again goes on to exit, as Save & Exit asked.
    assert_eq!(o.finished.codes(), [ExitCode::Resolved]);
}

#[gpui_kit::test]
fn copy_message_copies_the_reason_and_asks_again(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Right, 0, "x");
    std::fs::remove_file(files.path(Side::Right)).expect("removed");
    std::fs::create_dir(files.path(Side::Right)).expect("a directory");
    press(cx, &o, "secondary-s");
    cx.run_until_parked();
    let asked = cx.pending_prompt().expect("a question");
    cx.simulate_prompt_answer("Copy Message");
    cx.run_until_parked();
    let copied = cx.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text());
    assert_eq!(copied.as_ref(), Some(&asked.1));
    assert_eq!(cx.pending_prompt(), Some(asked), "the question stays");
    std::fs::remove_dir(files.path(Side::Right)).expect("the directory goes");
    cx.simulate_prompt_answer("Try Again");
    cx.run_until_parked();
    assert_eq!(files.read(Side::Right), "xb\n");
}
