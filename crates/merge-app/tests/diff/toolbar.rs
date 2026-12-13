use merge_app::window::TOOLBAR_ID;

use super::*;

/// The tools the diff window has, with their accessible labels.
const DIFF_TOOLS: [(Tool, &str); 8] = [
    (Tool::PreviousDifference, "Previous difference"),
    (Tool::NextDifference, "Next difference"),
    (Tool::Undo, "Undo"),
    (Tool::Redo, "Redo"),
    (Tool::Find, "Find"),
    (Tool::Syntax, "Turn syntax colours on or off"),
    (Tool::SoftWrap, "Turn soft wrap on or off"),
    (Tool::Whitespace, "Show or hide whitespace"),
];

#[gpui_kit::test]
fn the_toolbar_names_its_tools(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    assert_eq!(
        named(cx, o.window, TOOLBAR_ID),
        (Some(Role::Toolbar), Some("Diff tools".to_owned()))
    );
    for (tool, label) in DIFF_TOOLS {
        assert_eq!(named(cx, o.window, tool.id()), (Some(Role::Button), Some(label.to_owned())));
    }
}

#[gpui_kit::test]
fn the_view_toggles_show_pressed_while_their_view_is_on(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    let pressed = |cx: &mut TestAppContext| {
        let mut state = None;
        act(cx, o.window, |window, _| {
            state = Some(
                [Tool::Syntax, Tool::SoftWrap, Tool::Whitespace, Tool::Undo]
                    .map(|tool| window.find(tool.id()).checked()),
            );
        });
        state.expect("the window ran")
    };
    let click = |cx: &mut TestAppContext, tool: Tool| {
        act(cx, o.window, |window, cx| window.click(tool.id(), cx));
    };
    // The defaults: syntax colours on, soft wrap and whitespace off (spec §6.4). Undo is no
    // toggle.
    assert_eq!(pressed(cx), [Some(true), Some(false), Some(false), None]);
    click(cx, Tool::Syntax);
    assert_eq!(pressed(cx), [Some(false), Some(false), Some(false), None]);
    click(cx, Tool::SoftWrap);
    assert_eq!(pressed(cx), [Some(false), Some(true), Some(false), None]);
    click(cx, Tool::Whitespace);
    assert_eq!(pressed(cx), [Some(false), Some(true), Some(true), None]);
    click(cx, Tool::Syntax);
    assert_eq!(pressed(cx), [Some(true), Some(true), Some(true), None]);
    click(cx, Tool::Whitespace);
    assert_eq!(pressed(cx), [Some(true), Some(true), Some(false), None]);
}

#[gpui_kit::test]
fn the_toolbar_labels_only_the_navigation_pair(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(FIVE_LEFT, FIVE_RIGHT));
    let shown = |cx: &mut TestAppContext, tool: Tool| {
        let mut shown = false;
        act(cx, o.window, |window, _| {
            shown = window.try_find(tool.label_id()).is_some();
        });
        shown
    };
    assert!(shown(cx, Tool::PreviousDifference));
    for tool in [
        Tool::NextDifference,
        Tool::Undo,
        Tool::Redo,
        Tool::Find,
        Tool::Syntax,
        Tool::SoftWrap,
        Tool::Whitespace,
    ] {
        assert!(!shown(cx, tool), "{tool:?}");
    }
}

#[gpui_kit::test]
fn toolbar_navigation_moves_the_carets_and_keeps_the_focus(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    focus_at(cx, &o, Side::Right, 2);
    let click = |cx: &mut TestAppContext, tool: Tool| {
        act(cx, o.window, |window, cx| window.click(tool.id(), cx));
    };
    click(cx, Tool::NextDifference);
    assert_eq!(carets(cx, &o.view), (6, 6));
    click(cx, Tool::PreviousDifference);
    assert_eq!(carets(cx, &o.view), (2, 2));
    click(cx, Tool::NextDifference);
    act(cx, o.window, |window, cx| window.input("z", cx));
    assert_eq!(texts(cx, &o.view, Side::Right).0, "a\nB\nc\nzD\ne\n");
    assert_eq!(texts(cx, &o.view, Side::Left).0, SHRINK_LEFT);
}

#[gpui_kit::test]
fn toolbar_undo_and_redo_act_on_the_focused_pane(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new(SHRINK_LEFT, SHRINK_RIGHT));
    type_at(cx, &o, Side::Right, 0, "z");
    act(cx, o.window, |window, cx| {
        window.click(Tool::Undo.id(), cx);
    });
    assert_eq!(texts(cx, &o.view, Side::Right).0, SHRINK_RIGHT);
    act(cx, o.window, |window, cx| {
        window.click(Tool::Redo.id(), cx);
    });
    assert_eq!(texts(cx, &o.view, Side::Right).0, "za\nB\nc\nD\ne\n");
    assert_eq!(texts(cx, &o.view, Side::Left).0, SHRINK_LEFT);
}

#[gpui_kit::test]
fn the_view_menu_ticks_what_the_diff_window_shows(cx: &mut TestAppContext) {
    let o = open(cx, &Files::new("a\n", "b\n"));
    act(cx, o.window, |window, _| window.activate_window());
    cx.run_until_parked();
    act(cx, o.window, TestWindowExt::render_frame);
    let ticks = |syntax, wrap, whitespace| {
        // The diff window has no base pane and no result, and these files have no origins,
        // so no Blame item.
        [
            ("Base Pane", false),
            ("Syntax Highlighting", syntax),
            ("Soft Wrap", wrap),
            ("Show Whitespace", whitespace),
            ("Collapse Unchanged", false),
            ("Unified", false),
            ("Sync Result Scrolling", false),
        ]
        .map(|(name, ticked)| (name.to_owned(), ticked))
        .to_vec()
    };
    assert_eq!(view_ticks(cx), ticks(true, false, false));
    let toggle = |cx: &mut TestAppContext, action: &dyn gpui_kit::Action| {
        act(cx, o.window, |window, cx| {
            window.dispatch_action(action.boxed_clone(), cx);
        });
        act(cx, o.window, TestWindowExt::render_frame);
    };
    toggle(cx, &merge_app::ToggleOriginColumn);
    assert_eq!(view_ticks(cx), ticks(true, false, false));
    toggle(cx, &merge_app::ToggleSyntax);
    assert_eq!(view_ticks(cx), ticks(false, false, false));
    toggle(cx, &merge_app::ToggleSoftWrap);
    assert_eq!(view_ticks(cx), ticks(false, true, false));
    toggle(cx, &merge_app::ToggleWhitespace);
    assert_eq!(view_ticks(cx), ticks(false, true, true));
    let shown = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            SIDES_OF_TEST.map(|side| o.view.read(cx).editor(side).read(cx).shows_whitespaces())
        })
    };
    assert_eq!(shown(cx), [true, true]);
    toggle(cx, &merge_app::ToggleWhitespace);
    assert_eq!(shown(cx), [false, false]);
}
