use super::*;

#[gpui_kit::test]
fn copy_to_the_left_takes_the_rights_lines(cx: &mut TestAppContext) {
    // Region 1: b against x y.
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    copy(cx, &o, RegionIx::new(1), Side::Left);
    let left = texts(cx, &o.view, Side::Left);
    assert_eq!(left, ("a\nx\ny\nc\n".to_owned(), "a\nx\ny\nc\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Right).0, "a\nx\ny\nc\n");
    let left_title = files.path(Side::Left).display().to_string() + MODIFIED;
    assert_eq!(title(cx, &o.view, Side::Left), left_title);
    let right_title = files.path(Side::Right).display().to_string();
    assert_eq!(title(cx, &o.view, Side::Right), right_title);
    wait(cx, DIFF_DEBOUNCE);
    assert_eq!(status(cx, &o.view), "no repo · 0 differences · whitespace significant");
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "no change left to copy");
}

#[gpui_kit::test]
fn copy_to_the_right_takes_the_lefts_lines(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    copy(cx, &o, RegionIx::new(1), Side::Right);
    let right = texts(cx, &o.view, Side::Right);
    assert_eq!(right, ("a\nb\nc\n".to_owned(), "a\nb\nc\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Left).0, "a\nb\nc\n");
}

#[gpui_kit::test]
fn undo_reverses_a_copy(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    copy(cx, &o, RegionIx::new(1), Side::Left);
    focus_at(cx, &o, Side::Left, 0);
    press(cx, &o, "secondary-z");
    let left = texts(cx, &o.view, Side::Left);
    assert_eq!(left, ("a\nb\nc\n".to_owned(), "a\nb\nc\n".to_owned()));
}

#[gpui_kit::test]
fn only_changes_have_copy_buttons_and_never_into_a_read_only_side(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open_with(cx, &files, [true, false]);
    assert!(!has_copy(cx, &o, RegionIx::new(0), Side::Right), "region 0 is unchanged");
    assert!(!has_copy(cx, &o, RegionIx::new(2), Side::Right), "region 2 is unchanged");
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Right));
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "the left is read-only");
}

#[gpui_kit::test]
fn copy_buttons_sit_on_their_regions_first_row(cx: &mut TestAppContext) {
    // Rows: 0 a, 1 b|x (region 1), 2 spacer|y, 3 c, 4 d|D (region 3), 5 e.
    let files = Files::new("a\nb\nc\nd\ne\n", "a\nx\ny\nc\nD\ne\n");
    let o = open(cx, &files);
    let first = copy_top(cx, &o, RegionIx::new(1), Side::Left);
    assert_eq!(first, rows_top(cx, &o.view, Side::Left) + LINE);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Right), first);
    assert_eq!(copy_top(cx, &o, RegionIx::new(3), Side::Left) - first, LINE * 3.);
}

#[gpui_kit::test]
fn copy_buttons_follow_the_scroll(cx: &mut TestAppContext) {
    // A change at line 50: the button moves up by what the panes scroll.
    let mut right = numbered(0);
    right.replace_range(
        right.find("l50\n").expect("line 50")..right.find("l51\n").expect("line 51"),
        "X\n",
    );
    let files = Files::new(&numbered(0), &right);
    let o = open(cx, &files);
    let before = copy_top(cx, &o, RegionIx::new(1), Side::Left);
    wheel(cx, &o, Side::Left, LINE * 10.);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Left), before - LINE * 10.);
}

/// The top of `side`'s first row, unscrolled.
fn rows_top(cx: &mut TestAppContext, view: &Entity<DiffWindow>, side: Side) -> gpui_kit::Pixels {
    cx.read(|cx| view.read(cx).editor(side).read(cx).input_bounds().top())
}

#[gpui_kit::test]
fn an_insertions_button_sits_on_its_first_line_not_the_spacer(cx: &mut TestAppContext) {
    // Region 1 is b, on the right only. The left's spacer sits above its line 1, c.
    let files = Files::new("a\nc\n", "a\nb\nc\n");
    let o = open(cx, &files);
    let first = rows_top(cx, &o.view, Side::Left);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Left), first + LINE);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Right), first + LINE);
}

#[gpui_kit::test]
fn copy_buttons_wait_for_the_recompute_after_an_edit(cx: &mut TestAppContext) {
    let files = Files::new("a\nb\nc\n", "a\nx\ny\nc\n");
    let o = open(cx, &files);
    type_at(cx, &o, Side::Left, 0, "z");
    act(cx, o.window, TestWindowExt::render_frame);
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left), "regions lag the text");
    wait(cx, DIFF_DEBOUNCE);
    act(cx, o.window, TestWindowExt::render_frame);
    // za against a is a change now: a b against x y joins it as region 0.
    assert!(has_copy(cx, &o, RegionIx::new(0), Side::Left));
}

#[gpui_kit::test]
fn copy_buttons_off_screen_are_not_built(cx: &mut TestAppContext) {
    const FAR: usize = 150;
    const FAR_LINES: f32 = 150.;
    let mut right = numbered(0);
    let at = right.find(&format!("l{FAR}\n")).expect("line");
    right.insert_str(at, "X\n");
    let files = Files::new(&numbered(0), &right);
    let o = open(cx, &files);
    // The window opens on the far change, so go back to the top first.
    wheel(cx, &o, Side::Left, -LINE * FAR_LINES);
    assert!(!has_copy(cx, &o, RegionIx::new(1), Side::Left));
    wheel(cx, &o, Side::Left, LINE * FAR_LINES);
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Left));
}

#[gpui_kit::test]
fn copy_buttons_are_built_for_each_change_in_view_and_no_other(cx: &mut TestAppContext) {
    // Every even line differs: region 2k is the change on line 2k, region 2k + 1 the line after.
    const TOP: usize = 10;
    let right: String = (0..SCROLL_LINES)
        .map(|n| if n % 2 == 0 { format!("x{n}\n") } else { format!("l{n}\n") })
        .collect();
    let files = Files::new(&numbered(0), &right);
    let o = open(cx, &files);
    let (mut gutter, mut viewport) = (gpui_kit::Bounds::default(), Pixels::ZERO);
    act(cx, o.window, |window, _| {
        gutter = window.find(DIFF_GUTTER_ID).bounds();
        viewport = window.viewport_size().height;
    });
    // Scroll region TOP's row half above the gutter's top.
    let first = copy_top(cx, &o, RegionIx::new(0), Side::Left);
    let rows = |n: usize| LINE * f32::from(u16::try_from(n).expect("a few hundred rows"));
    wheel(cx, &o, Side::Left, first + rows(TOP) - gutter.top() + LINE / 2.);
    let built: Vec<usize> = (0..SCROLL_LINES)
        .filter(|&region| has_copy(cx, &o, RegionIx::new(region), Side::Left))
        .collect();
    let top = copy_top(cx, &o, RegionIx::new(TOP), Side::Left);
    let scrolled = |region: usize| top + rows(region - TOP);
    // The gutter clips its buttons; it builds those whose row starts within a window's
    // height of its top.
    let last = (TOP..SCROLL_LINES)
        .step_by(2)
        .take_while(|&region| scrolled(region) - gutter.top() < viewport)
        .last()
        .expect("changes in view");
    assert_eq!(built, (TOP..=last).step_by(2).collect::<Vec<_>>());
    assert!(last + 2 < SCROLL_LINES, "a change lies below the window: {built:?}");
}

/// Scroll both panes to `top` pixels from the start; the panes' scroll top after it.
fn scroll_to(cx: &mut TestAppContext, o: &Opened, top: Pixels) -> Pixels {
    let (now, _, _) = scroll_tops(cx, &o.view);
    wheel(cx, o, Side::Left, top - now);
    scroll_tops(cx, &o.view).0
}

/// Each region of `regions` with a copy button built, and its top below the gutter's top.
fn built_buttons(cx: &mut TestAppContext, o: &Opened, regions: usize) -> Vec<(usize, Pixels)> {
    let mut built = Vec::new();
    act(cx, o.window, |window, _| {
        let gutter = window.find(DIFF_GUTTER_ID).bounds().top();
        built = (0..regions)
            .filter_map(|region| {
                let button = window.try_find(copy_id(RegionIx::new(region), Side::Left))?;
                Some((region, button.bounds().top() - gutter))
            })
            .collect();
    });
    built
}

fn gutter_top(cx: &mut TestAppContext, o: &Opened) -> Pixels {
    let mut top = Pixels::ZERO;
    act(cx, o.window, |window, _| top = window.find(DIFF_GUTTER_ID).bounds().top());
    top
}

/// The buttons the gutter builds with the panes scrolled to `scrolled`, for changes on
/// `change_rows`, given as (region, display row): those whose row shows any part below the
/// gutter's top and starts above a window's height below it, each on its row.
fn expected_buttons(
    change_rows: &[(usize, usize)],
    first_row: Pixels,
    scrolled: Pixels,
    viewport: Pixels,
) -> Vec<(usize, Pixels)> {
    change_rows
        .iter()
        .map(|&(region, row)| (region, first_row + row_height(row) - scrolled))
        .filter(|&(_, top)| top + LINE > Pixels::ZERO && top < viewport)
        .collect()
}

/// Line `CHANGE_OFFSET` of every block of `CHANGE_EVERY` changes; with three lines of context
/// each change shows as a fold row, three lines, the change and three lines.
const CHANGE_EVERY: usize = 100;

const CHANGE_OFFSET: usize = 50;

const FOLDED_CHANGES: usize = 20;

const FOLD_CONTEXT: usize = 3;

/// A fold row and the context on each side of a change: one block of display rows.
const FOLDED_BLOCK: usize = 1 + FOLD_CONTEXT + 1 + FOLD_CONTEXT;

#[gpui_kit::test]
fn copy_buttons_past_folds_are_built_from_the_first_row_in_view(cx: &mut TestAppContext) {
    let left = numbered_lines(CHANGE_EVERY * FOLDED_CHANGES);
    let mut right = left.clone();
    for k in 0..FOLDED_CHANGES {
        "changed\n".clone_into(&mut right[CHANGE_EVERY * k + CHANGE_OFFSET]);
    }
    let o = open_collapsed(cx, &Files::new(&left.concat(), &right.concat()), FOLD_CONTEXT);
    // Regions alternate: unchanged, then change k as region 2k + 1 on row 4 + 8k.
    let change_rows: Vec<(usize, usize)> =
        (0..FOLDED_CHANGES).map(|k| (2 * k + 1, 1 + FOLD_CONTEXT + FOLDED_BLOCK * k)).collect();
    let regions = 2 * FOLDED_CHANGES + 1;
    let first_row = rows_top(cx, &o.view, Side::Left) - gutter_top(cx, &o);
    let viewport = viewport_height(cx, &o);
    let fifth = change_rows[5].1;
    // The first change that starts below the window unscrolled.
    let (_, low) = *change_rows
        .iter()
        .find(|&&(_, row)| first_row + row_height(row) > viewport)
        .expect("changes below the window");
    // Half of change 5's row above the gutter's top; then all of it, ending at the top; then
    // that low change starting a window's height below the top, and a pixel above that.
    for wanted in [
        first_row + row_height(fifth) + LINE / 2.,
        first_row + row_height(fifth + 1),
        first_row + row_height(low) - viewport,
        first_row + row_height(low) - viewport + px(1.),
    ] {
        let scrolled = scroll_to(cx, &o, wanted);
        assert_eq!(scrolled, wanted, "the panes scroll that far");
        assert_eq!(
            built_buttons(cx, &o, regions),
            expected_buttons(&change_rows, first_row, scrolled, viewport),
            "scrolled to {scrolled:?}"
        );
    }
}

#[gpui_kit::test]
fn copy_buttons_sit_on_their_rows_past_uneven_changes_and_at_the_end(cx: &mut TestAppContext) {
    // Left: l00..l199. The right turns line 20 into three lines, drops lines 40..43 and
    // adds five lines at the end.
    let left = numbered_lines(SCROLL_LINES);
    let mut right = left.clone();
    right.splice(40..43, []);
    right.splice(20..21, ["x\n".to_owned(), "y\n".to_owned(), "z\n".to_owned()]);
    right.extend((0..5).map(|n| format!("e{n}\n")));
    let o = open(cx, &Files::new(&left.concat(), &right.concat()));
    // Rows: 0..20 lines 0..20; region 1 rows 20..23, two of them fillers on the left; left
    // lines 21..40 rows 23..42; region 3, the deletion, rows 42..45; left lines 43..200 rows
    // 45..202; region 5, the insertion at the end, rows 202..207.
    let change_rows = [(1, 20), (3, 42), (5, 202)];
    let first_row = rows_top(cx, &o.view, Side::Left) - gutter_top(cx, &o);
    let viewport = viewport_height(cx, &o);
    for wanted in [
        Pixels::ZERO,
        first_row + row_height(42) + LINE / 2.,
        first_row + row_height(43),
        first_row + row_height(202) - viewport,
        first_row + row_height(202) - viewport + px(1.),
    ] {
        let scrolled = scroll_to(cx, &o, wanted);
        assert_eq!(scrolled, wanted, "the panes scroll that far");
        assert_eq!(
            built_buttons(cx, &o, change_rows.len() * 2),
            expected_buttons(&change_rows, first_row, scrolled, viewport),
            "scrolled to {scrolled:?}"
        );
    }
}

#[gpui_kit::test]
fn a_deletion_at_the_end_gets_a_copy_button_on_its_first_row(cx: &mut TestAppContext) {
    // The right lacks the left's last three lines: region 1, rows 197..200.
    let left = numbered_lines(SCROLL_LINES);
    let right = &left[..SCROLL_LINES - 3];
    let o = open(cx, &Files::new(&left.concat(), &right.concat()));
    let first_row = rows_top(cx, &o.view, Side::Left) - gutter_top(cx, &o);
    let viewport = viewport_height(cx, &o);
    let scrolled = scroll_to(cx, &o, first_row + row_height(SCROLL_LINES) - viewport / 2.);
    assert_eq!(
        built_buttons(cx, &o, 2),
        expected_buttons(&[(1, SCROLL_LINES - 3)], first_row, scrolled, viewport)
    );
    assert!(has_copy(cx, &o, RegionIx::new(1), Side::Left), "the deletion's button is built");
}

#[gpui_kit::test]
fn copy_buttons_sit_on_their_rows_below_a_banner(cx: &mut TestAppContext) {
    // The banner pushes the panes down.
    let dir = tempfile::tempdir().expect("tempdir");
    let [left, right] = files_in(dir.path(), ["same\nleft\n", "same\nright\n"], [false, false]);
    let settings = DiffSettings { temporary: Some(DiffTool::Jj), ..DiffSettings::default() };
    let o = open_files_with(cx, left, right, &settings);
    assert_eq!(banner(cx, &o.view).as_deref(), Some(JJ_BANNER));
    act(cx, o.window, TestWindowExt::render_frame);
    let first = rows_top(cx, &o.view, Side::Left);
    assert_eq!(copy_top(cx, &o, RegionIx::new(1), Side::Left), first + LINE);
}

#[gpui_kit::test]
fn the_panes_copy_buttons_and_status_are_named(cx: &mut TestAppContext) {
    use merge_app::diff_window::STATUS_ID;

    let files = Files::new("a\nb\n", "a\nB\n");
    let o = open(cx, &files);
    for side in SIDES_OF_TEST {
        let editor = cx.read(|cx| o.view.read(cx).editor(side).entity_id());
        let path = files.path(side);
        assert_eq!(
            named(cx, o.window, ("input", editor)),
            (Some(Role::MultilineTextInput), Some(format!("{side:?}: {}", path.display())))
        );
    }
    assert_eq!(
        named(cx, o.window, copy_id(RegionIx::new(1), Side::Right)),
        (Some(Role::Button), Some("Copy this difference to the right".to_owned()))
    );
    assert_eq!(
        named(cx, o.window, copy_id(RegionIx::new(1), Side::Left)),
        (Some(Role::Button), Some("Copy this difference to the left".to_owned()))
    );
    assert_eq!(
        named(cx, o.window, STATUS_ID),
        (Some(Role::Status), Some("no repo · 1 difference · whitespace significant".to_owned()))
    );
}
