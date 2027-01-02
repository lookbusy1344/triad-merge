use merge_content::ByteLimit;

use super::*;

const RELOAD: &str = "Reload";

const KEEP_MINE: &str = "Keep Mine";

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

/// The watcher can report a change after the save, or fail to start.
#[gpui_kit::test]
fn a_save_over_a_change_not_yet_reported_asks_first(cx: &mut TestAppContext) {
    for key in ["secondary-s", "secondary-q"] {
        let files = Files::new("a\n", "b\n");
        let o = open(cx, &files);
        type_at(cx, &o, Side::Left, 0, "x");
        std::fs::write(files.path(Side::Left), "new\n").expect("left");
        press(cx, &o, key);
        cx.run_until_parked();
        let (question, _) = cx.pending_prompt().expect("a question");
        assert_eq!(question, format!("{} changed on disk.", files.path(Side::Left).display()));
        assert_eq!(files.read(Side::Left), "new\n");
        cx.simulate_prompt_answer(KEEP_MINE);
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(o.finished.codes(), []);
        assert_eq!(texts(cx, &o.view, Side::Left).0, "xa\n");
        save(cx, &o);
        assert!(!cx.has_pending_prompt());
        assert_eq!(files.read(Side::Left), "xa\n");
    }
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
        window.try_find(Lasting::Read(side).item_id()).map(|banner| {
            assert_eq!(banner.role(), Some(Role::Button));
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
         the file holds 1048577 bytes or more, past the 1 MiB limit (max-file-size-mib)"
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

/// The start of the watch reads each file again, and most files did not change.
#[gpui_kit::test]
fn a_read_of_the_same_text_keeps_the_edits_and_asks_nothing(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt());
    assert_eq!(texts(cx, &o.view, Side::Left).0, "xa\n");
}

/// The file goes back to the text that the window opened while the question is open.
#[gpui_kit::test]
fn reload_takes_the_disk_when_it_holds_the_opened_text_again(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "x");
    std::fs::write(files.path(Side::Left), "new\n").expect("left");
    disk_changed(cx, &o, Side::Left);
    std::fs::write(files.path(Side::Left), "a\n").expect("left");
    cx.simulate_prompt_answer(RELOAD);
    cx.run_until_parked();
    assert_eq!(texts(cx, &o.view, Side::Left), ("a\n".to_owned(), "a\n".to_owned()));
}
