use gpui_kit::Size;
use vcs::RepoKind;

use super::*;

/// The size the window opened at.
fn window_size(cx: &mut TestAppContext, o: &Opened) -> Size<Pixels> {
    act(cx, o.window, |window, _| window.bounds().size)
}

#[gpui_kit::test]
fn the_window_opens_at_1400_by_900_by_default(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\n", "b\n"));
    assert_eq!(window_size(cx, &o), size(px(1400.), px(900.)));
}

#[gpui_kit::test]
fn the_window_opens_at_the_settings_size_and_no_taller_than_its_display(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let open_at = |cx: &mut TestAppContext, window_size| {
        let settings = DiffSettings { window_size, ..DiffSettings::default() };
        open_files_with(
            cx,
            files.file(Side::Left, false),
            files.file(Side::Right, false),
            &settings,
        )
    };
    let o = open_at(cx, size(px(1024.), px(768.)));
    assert_eq!(window_size(cx, &o), size(px(1024.), px(768.)));
    // GPUI's test display is 1920 × 1080.
    let o = open_at(cx, size(px(1000.), px(2000.)));
    assert_eq!(window_size(cx, &o), size(px(1000.), px(1080.)));
}

#[gpui_kit::test]
fn the_panes_show_both_files_and_their_names(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\n", "a\nc\n");
    let o = open(cx, &files);
    assert_eq!(texts(cx, &o.view, Side::Left).1, "a\nb\n");
    assert_eq!(texts(cx, &o.view, Side::Right).1, "a\nc\n");
    assert_eq!(title(cx, &o.view, Side::Left), files.path(Side::Left).display().to_string());
    assert_eq!(status(cx, &o.view), "no repo · 1 difference · whitespace significant");
}

#[gpui_kit::test]
fn the_status_names_the_repository_before_and_after_a_recompute(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "a\nc\n");
    let settings = DiffSettings { repo: Some(RepoKind::Git), ..DiffSettings::default() };
    let o = open_files_with(
        cx,
        files.file(Side::Left, false),
        files.file(Side::Right, false),
        &settings,
    );
    assert_eq!(status(cx, &o.view), "git repo · 1 difference · whitespace significant");
    type_at(cx, &o, Side::Left, "a\n".len(), "c\n");
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(
        status(cx, &o.view),
        "git repo · 0 differences · whitespace significant",
        "the recompute keeps the repository"
    );
}

/// `diff PATH`: the left side is a revision, the right the working-copy file (spec §6.1).
fn open_revision(cx: &mut TestAppContext, files: &Files, left: &str, title: &str) -> Opened {
    let revision = DiffFile::revision(Text::decode(left.as_bytes()).expect("decodes"), title);
    open_files(cx, revision, files.file(Side::Right, false))
}

#[gpui_kit::test]
fn a_revision_side_shows_its_title_and_refuses_typing(cx: &mut TestAppContext) {
    let files = Files::new("unused\n", "a\nc\n");
    let o = open_revision(cx, &files, "a\nb\n", "main");
    assert_eq!(texts(cx, &o.view, Side::Left).1, "a\nb\n");
    assert_eq!(title(cx, &o.view, Side::Left), "main");
    type_at(cx, &o, Side::Left, 0, "x");
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\nb\n");
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "nothing copies into a revision");
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Right));
    let editor = cx.read(|cx| o.view.read(cx).editor(Side::Left).entity_id());
    assert_eq!(named(cx, o.window, ("input", editor)).1.as_deref(), Some("Left: main"));
}

#[gpui_kit::test]
fn a_revision_side_ignores_disk_changes_and_saves_only_the_file(cx: &mut TestAppContext) {
    let files = Files::new("on disk\n", "a\n");
    // Titled with a real file's path, which the side must never read or write.
    let named_like_a_file = files.path(Side::Left).display().to_string();
    let o = open_revision(cx, &files, "a\n", &named_like_a_file);
    disk_changed(cx, &o, Side::Left);
    assert!(!cx.has_pending_prompt());
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\n");
    type_at(cx, &o, Side::Right, 0, "z");
    save(cx, &o);
    assert_eq!(files.read(Side::Right), "za\n");
    assert_eq!(files.read(Side::Left), "on disk\n");
}

#[gpui_kit::test]
fn a_temporary_copy_shows_a_banner_naming_its_tool(cx: &mut TestAppContext) {
    for (tool, expected) in [(DiffTool::Jj, JJ_BANNER), (DiffTool::Git, GIT_BANNER)] {
        let dir = tempfile::tempdir().expect("tempdir");
        let [left, right] = files_in(dir.path(), ["a\n", "b\n"], [true, true]);
        let settings = DiffSettings { temporary: Some(tool), ..DiffSettings::default() };
        let view = open_files_with(cx, left, right, &settings).view;
        assert_eq!(banner(cx, &view).as_deref(), Some(expected), "{tool:?}");
    }
}

#[gpui_kit::test]
fn files_the_caller_opened_show_no_banner(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let [left, right] = files_in(dir.path(), ["a\n", "b\n"], [true, false]);
    let view = open_files(cx, left, right).view;
    assert_eq!(banner(cx, &view), None);
}

#[gpui_kit::test]
fn other_files_show_no_banner(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    assert_eq!(banner(cx, &o.view), None);
}

#[gpui_kit::test]
fn the_panes_use_the_default_text_size(cx: &mut TestAppContext) {
    // 10 pt text at 1.5 lines (spec §6.4).
    const DEFAULT_ROW: gpui_kit::Pixels = gpui_kit::px(15.);
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    for side in SIDES_OF_TEST {
        let line = cx.read(|cx| o.view.read(cx).editor(side).read(cx).line_height());
        assert_eq!(line, Some(DEFAULT_ROW), "{side:?}");
    }
}

#[gpui_kit::test]
fn a_larger_text_size_makes_taller_lines(cx: &mut TestAppContext) {
    // 13 pt at 1.5 lines is 19.5, which GPUI rounds to 20.
    let settings = DiffSettings {
        typography: merge_app::Typography {
            size: gpui_kit::px(13.),
            ..merge_app::Typography::default()
        },
        ..DiffSettings::default()
    };
    let o = open_set(cx, &Files::new("a\n", "b\n"), &settings);
    for side in SIDES_OF_TEST {
        let line = cx.read(|cx| o.view.read(cx).editor(side).read(cx).line_height());
        assert_eq!(line, Some(gpui_kit::px(20.)), "{side:?}");
    }
}

#[gpui_kit::test]
fn a_line_height_of_2_makes_lines_twice_the_text_size(cx: &mut TestAppContext) {
    let settings = DiffSettings {
        typography: merge_app::Typography { spacing: 2., ..merge_app::Typography::default() },
        ..DiffSettings::default()
    };
    let o = open_set(cx, &Files::new("a\n", "b\n"), &settings);
    for side in SIDES_OF_TEST {
        let line = cx.read(|cx| o.view.read(cx).editor(side).read(cx).line_height());
        assert_eq!(line, Some(gpui_kit::px(20.)), "{side:?}");
    }
}

#[gpui_kit::test]
fn a_dark_theme_setting_opens_the_diff_window_dark(cx: &mut TestAppContext) {
    use gpui_kit::component::ActiveTheme as _;
    let settings =
        DiffSettings { theme: merge_config::settings::Theme::Dark, ..DiffSettings::default() };
    let _o = open_set(cx, &Files::new("a\n", "b\n"), &settings);
    assert!(cx.read(|cx| cx.theme().is_dark()));
}

#[gpui_kit::test]
fn the_temporary_copy_banner_is_an_alert(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let [left, right] = files_in(dir.path(), ["left", "right"], [true, true]);
    let settings = DiffSettings { temporary: Some(DiffTool::Jj), ..DiffSettings::default() };
    let o = open_files_with(cx, left, right, &settings);
    assert_eq!(
        named(cx, o.window, merge_app::diff_window::BANNER_ID),
        (Some(gpui_kit::Role::Alert), Some(JJ_BANNER.to_owned()))
    );
}

#[gpui_kit::test]
fn the_window_opens_on_the_first_difference(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (6, 6), "the next is the second");
}

#[gpui_kit::test]
fn the_window_opens_with_the_focus_in_the_left_pane(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    act(cx, o.window, |window, cx| window.input("z", cx));
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\nzb\nc\nd\ne\n");
    assert_eq!(texts(cx, &o.view, Side::Right).0, SHRINK_RIGHT);
}

#[gpui_kit::test]
fn a_change_on_the_first_line_is_the_first_difference(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("x\nb\nc\n", "y\nb\nC\n"));
    assert_eq!(carets(cx, &o.view), (0, 0));
    press(cx, &o, "secondary-down");
    assert_eq!(carets(cx, &o.view), (4, 4), "region 0 is current");
}

#[gpui_kit::test]
fn an_insertion_opens_with_the_caret_where_it_goes_on_the_other_side(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nc\n", "a\nb\nc\n"));
    assert_eq!(carets(cx, &o.view), (2, 2));
    press(cx, &o, "secondary-up");
    assert_eq!(carets(cx, &o.view), (2, 2), "nothing changes before it");
}

#[gpui_kit::test]
fn identical_files_open_at_the_start(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\nb\n", "a\nb\n"));
    assert_eq!(carets(cx, &o.view), (0, 0));
}

/// `numbered`'s text with line `line` replaced.
fn numbered_with_change(line: u16) -> String {
    numbered(0).replace(&format!("l{line}\n"), "changed\n")
}

/// Line 150 lies well below the first window of lines.
const FAR_LINE: u16 = 150;

#[gpui_kit::test]
fn a_far_first_difference_is_scrolled_into_view_in_both_panes(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(&numbered(0), &numbered_with_change(FAR_LINE)));
    settle_scroll(cx, o.window);
    let (left, right, line) = scroll_tops(cx, &o.view);
    assert_eq!(left, right, "the panes show the same rows");
    let height = cx.read(|cx| {
        let view = o.view.read(cx);
        view.editor(Side::Left).read(cx).input_bounds().size.height
    });
    let row = line * f32::from(FAR_LINE);
    assert!(left <= row && row + line <= left + height, "row at {row:?} in {left:?} + {height:?}");
}

#[gpui_kit::test]
fn settings_errors_show_in_the_diff_window_and_close(cx: &mut TestAppContext) {
    use merge_app::settings_banner::{BANNER_ID, CLOSE_ID};
    let o = open(cx, &Files::new("a\n", "b\n"));
    let errors = vec!["/c/config.triad:1: expected `key = value`".to_owned()];
    o.view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
    act(cx, o.window, TestWindowExt::render_frame);
    assert_eq!(
        named(cx, o.window, BANNER_ID),
        (Some(gpui_kit::Role::Alert), Some(format!("The config file has errors: {}", errors[0])))
    );
    assert_eq!(
        cx.read(|cx| o.view.read(cx).settings_banner().map(ToString::to_string)),
        Some(errors[0].clone())
    );
    act(cx, o.window, |window, cx| window.click(CLOSE_ID, cx));
    assert_eq!(cx.read(|cx| o.view.read(cx).settings_banner().cloned()), None);
    o.view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
    o.view.update(cx, |view, cx| view.set_settings_errors(&[], cx));
    assert_eq!(cx.read(|cx| o.view.read(cx).settings_banner().cloned()), None);
}

#[gpui_kit::test]
fn both_diff_editors_mark_unusual_characters(cx: &mut TestAppContext) {
    let files = Files::new("a\n", "b\n");
    let o = open(cx, &files);
    let marks = cx.read(|cx| {
        [Side::Left, Side::Right]
            .map(|side| crate::unusual::marks(o.view.read(cx).editor(side).read(cx).char_marker()))
    });
    assert_eq!(marks, [Some(crate::unusual::EDITOR_MARKS); 2]);
}

/// Two changes, at lines 1 and 6 of each side.
const TWO_LEFT: &str = "1\n2\n3\n4\n5\n6\n7\n";

const TWO_RIGHT: &str = "1\ntwo\n3\n4\n5\n6\nseven\n";

/// A window on [`TWO_LEFT`] and [`TWO_RIGHT`] told to open at `lines`.
fn open_at(cx: &mut TestAppContext, lines: [Range<usize>; 2], layout: DiffLayout) -> Opened {
    let files = Files::new(TWO_LEFT, TWO_RIGHT);
    let settings = DiffSettings { open_at: Some(lines), layout, ..DiffSettings::default() };
    let [left, right] = [Side::Left, Side::Right].map(|side| files.file(side, true));
    open_files_with(cx, left, right, &settings)
}

#[gpui_kit::test]
fn the_window_opens_on_the_difference_that_holds_the_lines_asked_for(cx: &mut TestAppContext) {
    let o = open_at(cx, [6..7, 6..7], DiffLayout::SideBySide);
    // The left's line 6 starts at byte 12; the right's at 2 + 4 + 4 × 2 = 14, for 6 bytes.
    assert_eq!(edge_bars(cx, &o.view), [Some(12..14), Some(14..20)]);
}

#[gpui_kit::test]
fn a_difference_far_down_is_in_view_when_the_window_opens_on_it(cx: &mut TestAppContext) {
    const LINES: usize = 400;
    const FAR: usize = 300;
    let left = numbered_lines(LINES);
    let mut right = left.clone();
    for line in [1, FAR] {
        "changed\n".clone_into(&mut right[line]);
    }
    let files = Files::new(&left.concat(), &right.concat());
    for layout in [DiffLayout::SideBySide, DiffLayout::Unified] {
        let lines = [FAR..FAR + 1, FAR..FAR + 1];
        let settings = DiffSettings { open_at: Some(lines), layout, ..DiffSettings::default() };
        let [left, right] = [Side::Left, Side::Right].map(|side| files.file(side, true));
        let o = open_files_with(cx, left, right, &settings);
        settle_scroll(cx, o.window);
        // The first change adds a unified line above this one.
        let row = if layout == DiffLayout::Unified { FAR + 1 } else { FAR };
        let scrolled = cx.read(|cx| {
            let view = o.view.read(cx);
            let editor = view.unified_editor().unwrap_or_else(|| view.editor(Side::Left));
            -editor.read(cx).scroll_offset().y
        });
        let top = row_height(row) - scrolled;
        assert!(top >= Pixels::ZERO && top < viewport_height(cx, &o), "{layout:?}: {top:?}");
    }
}

#[gpui_kit::test]
fn the_window_opens_on_the_first_difference_when_none_holds_the_lines(cx: &mut TestAppContext) {
    let o = open_at(cx, [3..4, 3..4], DiffLayout::SideBySide);
    assert_eq!(edge_bars(cx, &o.view), [Some(2..4), Some(2..6)]);
}

#[gpui_kit::test]
fn the_unified_pane_opens_on_the_difference_that_holds_the_lines(cx: &mut TestAppContext) {
    let o = open_at(cx, [6..7, 6..7], DiffLayout::Unified);
    // Unified line 7, `7`, starts at byte 2 + 2 + 4 + 4 × 2 = 16.
    assert_eq!(unified_caret(cx, &o), 16);
}

#[gpui_kit::test]
fn each_of_two_open_windows_reports_its_own_end(cx: &mut TestAppContext) {
    let files = [Files::new("a\n", "b\n"), Files::new("c\n", "d\n")];
    let [first, second] = files.each_ref().map(|files| open(cx, files));
    press(cx, &first, "secondary-w");
    cx.run_until_parked();
    assert_eq!(first.finished.codes(), [ExitCode::Resolved]);
    assert_eq!(second.finished.codes(), []);
    press(cx, &second, "secondary-w");
    cx.run_until_parked();
    assert_eq!(first.finished.codes(), [ExitCode::Resolved]);
    assert_eq!(second.finished.codes(), [ExitCode::Resolved]);
}

/// The request ends while the files are compared, so its window does not open.
#[gpui_kit::test(iterations = 5)]
fn a_diff_whose_request_ends_first_changes_no_theme(cx: &mut TestAppContext) {
    use gpui_kit::component::ActiveTheme as _;
    let files = Files::new("a\n", "b\n");
    let mut refused = 0;
    for steps in 0..STEPS_OF_AN_OPEN {
        let [left, right] = [Side::Left, Side::Right].map(|side| files.file(side, false));
        let settings =
            DiffSettings { theme: merge_config::settings::Theme::Dark, ..DiffSettings::default() };
        let (opening, claim) = cx.update(|cx| {
            common::init(cx);
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Light, None, cx);
            let finish = merge_app::Finish::new(|_, _| {});
            let claim = finish.close_unless_claimed(cx);
            (merge_app::conflict_view::open(left, right, settings, finish, cx), claim)
        });
        for _ in 0..steps {
            cx.executor().tick();
        }
        drop(claim);
        let opened = cx.foreground_executor().block_test(opening);
        if matches!(opened, Err(merge_app::OpenError::ParentClosed)) {
            refused += 1;
            assert!(!cx.update(|cx| cx.theme().is_dark()), "after {steps} steps");
        }
        cx.run_until_parked();
    }
    assert!(refused > 0, "the request ends before a window opens");
}

/// More steps of the executor than an open takes before its window.
const STEPS_OF_AN_OPEN: usize = 6;
