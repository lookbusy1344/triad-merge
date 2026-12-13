use merge_config::keybind::{KeyBindings, Keybind, Platform};

use super::*;

const SEARCH_LEFT: &str = "a\nb\nb\n";

const SEARCH_RIGHT: &str = "b\nc\nb\n";

/// Replace every match of `query` in `side`'s pane with `with`; how many it replaced.
fn replace_all(
    cx: &mut TestAppContext,
    o: &Opened,
    side: Side,
    query: &str,
    case_insensitive: bool,
    with: &str,
) -> usize {
    let editor = cx.read(|cx| o.view.read(cx).editor(side).clone());
    let mut replaced = 0;
    act(cx, o.window, |window, cx| {
        editor.update(cx, |state, cx| {
            state.set_search_query(query, case_insensitive, cx);
            replaced = state.replace_all_search_matches(with, window, cx);
        });
    });
    replaced
}

fn replaceable(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [bool; 2] {
    cx.read(|cx| {
        let view = view.read(cx);
        SIDES_OF_TEST.map(|side| view.editor(side).read(cx).is_replaceable())
    })
}

#[gpui_kit::test]
fn the_left_pane_refuses_a_replacement(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open(cx, &files);
    assert_eq!(replaceable(cx, &o.view), [false, true]);
    assert_eq!(replace_all(cx, &o, Side::Left, "b", false, "Z"), 0);
    assert_eq!(texts(cx, &o.view, Side::Left), (SEARCH_LEFT.to_owned(), SEARCH_LEFT.to_owned()));
    assert_eq!(title(cx, &o.view, Side::Left), files.path(Side::Left).display().to_string());
}

#[gpui_kit::test]
fn the_right_pane_replaces_through_the_core_and_undo_restores(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open(cx, &files);
    focus_at(cx, &o, Side::Right, 0);
    assert_eq!(replace_all(cx, &o, Side::Right, "b", false, "Z"), 2);
    assert_eq!(texts(cx, &o.view, Side::Right), ("Z\nc\nZ\n".to_owned(), "Z\nc\nZ\n".to_owned()));
    assert_eq!(texts(cx, &o.view, Side::Left).0, SEARCH_LEFT);
    press(cx, &o, "secondary-z");
    assert_eq!(texts(cx, &o.view, Side::Right), (SEARCH_RIGHT.to_owned(), SEARCH_RIGHT.to_owned()));
}

#[gpui_kit::test]
fn a_replacement_follows_the_case_setting(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open(cx, &files);
    assert_eq!(replace_all(cx, &o, Side::Right, "B", false, "Z"), 0);
    assert_eq!(texts(cx, &o.view, Side::Right).0, SEARCH_RIGHT);
    assert_eq!(replace_all(cx, &o, Side::Right, "B", true, "Z"), 2);
    assert_eq!(texts(cx, &o.view, Side::Right).0, "Z\nc\nZ\n");
}

#[gpui_kit::test]
fn a_read_only_right_pane_refuses_a_replacement(cx: &mut TestAppContext) {
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let o = open_with(cx, &files, [false, true]);
    assert_eq!(replaceable(cx, &o.view), [false, false]);
    assert_eq!(replace_all(cx, &o, Side::Right, "b", false, "Z"), 0);
    assert_eq!(texts(cx, &o.view, Side::Right).0, SEARCH_RIGHT);
}

/// Whether each pane's search is open.
fn searching(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [bool; 2] {
    cx.read(|cx| {
        let view = view.read(cx);
        SIDES_OF_TEST.map(|side| view.editor(side).read(cx).search_session().open)
    })
}

#[gpui_kit::test]
fn find_opens_the_focused_panes_search(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    assert_eq!(searching(cx, &o.view), [false, true]);
}

#[gpui_kit::test]
fn the_toolbars_find_opens_the_focused_panes_search(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    act(cx, o.window, |window, cx| window.click(Tool::Find.id(), cx));
    assert_eq!(searching(cx, &o.view), [false, true]);
    focus_at(cx, &o, Side::Left, 0);
    act(cx, o.window, |window, cx| window.click(Tool::Find.id(), cx));
    assert_eq!(searching(cx, &o.view), [true, true]);
}

#[gpui_kit::test]
fn a_chord_bound_to_find_opens_the_focused_panes_search(cx: &mut TestAppContext) {
    let mut bindings = KeyBindings::default();
    bindings.apply(Keybind::parse("ctrl+j=find", Platform::CURRENT).expect("the line reads"));
    let files = Files::new(SEARCH_LEFT, SEARCH_RIGHT);
    let (left, right) = (files.file(Side::Left, false), files.file(Side::Right, false));
    let (opening, _finished) = cx.update(|cx| {
        gpui_kit::init(cx);
        merge_app::init_with(&bindings, cx);
        let finished = Finished::install(cx);
        (merge_app::diff_window::open(left, right, DiffSettings::default(), cx), finished)
    });
    let (window, view) = common::opened(cx, opening);
    act(cx, window, TestWindowExt::render_frame);
    act(cx, window, |window, cx| {
        window.click(pane_id(Side::Right), cx);
    });
    act(cx, window, |window, cx| window.press("ctrl-j", cx));
    assert_eq!(searching(cx, &view), [false, true]);
}

#[gpui_kit::test]
fn each_key_typed_in_a_panes_search_adds_to_the_query(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    for key in ["b", "a", "s", "e"] {
        act(cx, o.window, |window, cx| window.input(key, cx));
        cx.run_until_parked();
    }
    let query =
        cx.read(|cx| o.view.read(cx).editor(Side::Right).read(cx).search_session().query.clone());
    assert_eq!(query, "base");
}

/// The match flashes of the left and right panes. A pane holds one at most.
fn find_flashes(cx: &mut TestAppContext, view: &Entity<DiffWindow>) -> [Option<Range<usize>>; 2] {
    cx.read(|cx| {
        SIDES_OF_TEST.map(|side| {
            let flashes = view.read(cx).find_flashes(side, cx);
            assert!(flashes.len() <= 1, "{side:?} has flashes {flashes:?}");
            flashes.into_iter().next()
        })
    })
}

#[gpui_kit::test]
fn a_search_step_blinks_the_match(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    search_for(cx, &o, Side::Right, "b");
    assert_eq!(find_flashes(cx, &o.view), NO_FRAMES, "typing blinks nothing");
    // `b` lies at 0..1 and 4..5 on the right; the step goes to the second.
    next_match(cx, &o, Side::Right);
    let on = [None, Some(4..5)];
    let mut seen = vec![find_flashes(cx, &o.view)];
    for _ in 1..BLINK_SAMPLES {
        wait(cx, BLINK);
        seen.push(find_flashes(cx, &o.view));
    }
    assert_eq!(seen, [on.clone(), NO_FRAMES, on.clone(), NO_FRAMES, on, NO_FRAMES]);
}

#[gpui_kit::test]
fn an_edit_that_moves_the_current_match_blinks_nothing(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SEARCH_LEFT, SEARCH_RIGHT));
    focus_at(cx, &o, Side::Right, 0);
    press(cx, &o, "secondary-f");
    search_for(cx, &o, Side::Right, "b");
    next_match(cx, &o, Side::Right);
    wait(cx, BLINK * 5);
    // Typing `b` at the start adds a match before the current one.
    type_at(cx, &o, Side::Right, 0, "b");
    cx.run_until_parked();
    assert_eq!(find_flashes(cx, &o.view), NO_FRAMES);
}
