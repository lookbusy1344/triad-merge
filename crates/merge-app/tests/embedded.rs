//! triad's windows in an application of another program, which keeps its own menus, theme,
//! keys and app-wide actions (`merge_app::init_embedded`).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, GlobalState, Theme, ThemeMode};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, Entity, KeyContext, Menu, MenuItem, TestAppContext};
use merge_app::{ExitCode, MergeWindow, WindowSettings};
use merge_config::keybind::{KeyBindings, Keybind, Platform};
use merge_config::settings::Theme as ThemeSetting;

use crate::common::{self, Finished, press_and_wait};

/// The key contexts of a host: an editor in a window of its own, and a list.
const HOST_CONTEXTS: [&[&str]; 3] =
    [&["Workspace", "Input"], &["Workspace", "PickList"], &["DiffWindow", "Input"]];
const HOST_MENU: &str = "Host";
const SECONDARY: &str = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };

/// The default keys, less the chord of the secondary modifier and `key`.
fn unbinding(key: &str) -> KeyBindings {
    let mut bindings = KeyBindings::default();
    let line = format!("{SECONDARY}+{key}=unbind");
    bindings.apply(Keybind::parse(&line, Platform::CURRENT).expect("the line reads"));
    bindings
}

/// A host with its own menu, a handler of `About` that counts, and the light theme.
fn host(cx: &mut App) -> Rc<Cell<usize>> {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Light, None, cx);
    let menu = Menu::new(HOST_MENU).items([MenuItem::separator()]);
    GlobalState::global_mut(cx).set_app_menus(vec![menu.owned()]);
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    cx.on_action(move |_: &merge_app::About, _| count.set(count.get() + 1));
    asked
}

/// A host that opens triad's windows with `bindings`.
fn embedding(bindings: &KeyBindings, cx: &mut App) {
    host(cx);
    merge_app::init_embedded(bindings, cx);
}

fn host_menus(cx: &App) -> Vec<String> {
    GlobalState::global(cx).app_menus().iter().map(|menu| menu.name.to_string()).collect()
}

/// A merge window of `settings` in the host.
fn open(
    cx: &mut TestAppContext,
    settings: WindowSettings,
) -> (AnyWindowHandle, Entity<MergeWindow>, Finished) {
    let finished = Finished::default();
    let finish = finished.finish();
    let doc = common::conflict_merge();
    let opening = cx.update(|cx| merge_app::open(doc, settings, finish, cx));
    let (window, view) = common::opened(cx, opening);
    common::act(cx, window, TestWindowExt::render_frame);
    (window, view, finished)
}

/// What triad's own application changes in the theme.
fn look(cx: &App) -> impl PartialEq + use<> {
    let theme = cx.theme();
    let configs = [&theme.light_theme, &theme.dark_theme].map(Rc::as_ptr);
    (theme.mode, theme.radius, theme.cursor_blink, configs)
}

#[gpui_kit::test]
fn a_window_keeps_the_theme_and_the_menus_of_the_host(cx: &mut TestAppContext) {
    let before = cx.update(|cx| {
        host(cx);
        look(cx)
    });
    cx.update(|cx| merge_app::init_embedded(&KeyBindings::default(), cx));
    let settings = WindowSettings { theme: ThemeSetting::Dark, ..WindowSettings::default() };
    open(cx, settings);
    assert!(cx.read(look) == before, "the theme of the host stays");
    assert_eq!(cx.read(host_menus), [HOST_MENU]);
}

#[gpui_kit::test]
fn about_stays_an_action_of_the_host(cx: &mut TestAppContext) {
    let asked = cx.update(|cx| {
        let asked = host(cx);
        merge_app::init_embedded(&KeyBindings::default(), cx);
        asked
    });
    cx.update(|cx| cx.dispatch_action(&merge_app::About));
    cx.run_until_parked();
    assert_eq!(asked.get(), 1);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn no_key_of_triad_acts_in_a_window_of_the_host(cx: &mut TestAppContext) {
    let bindings = unbinding("j");
    let before = cx.update(|cx| {
        gpui_kit::init(cx);
        cx.key_bindings().borrow().bindings().len()
    });
    cx.update(|cx| merge_app::init_embedded(&bindings, cx));
    let keymap = cx.update(|cx| cx.key_bindings());
    let keymap = keymap.borrow();
    let added: Vec<_> = keymap.bindings().skip(before).collect();
    assert!(added.len() > KeyBindings::default().effective().count(), "triad binds its keys");
    for binding in added {
        let predicate = binding.predicate();
        for contexts in HOST_CONTEXTS {
            let contexts: Vec<_> =
                contexts.iter().map(|name| KeyContext::parse(name).expect("a context")).collect();
            assert!(
                predicate.as_ref().is_some_and(|predicate| !predicate.eval(&contexts)),
                "{binding:?} acts in {contexts:?}"
            );
        }
    }
}

/// The editor has its own binding for the chord, which moves the caret to the start.
#[gpui_kit::test]
fn an_unbound_key_does_nothing_in_a_window_of_triad(cx: &mut TestAppContext) {
    let bindings = unbinding("up");
    cx.update(|cx| embedding(&bindings, cx));
    let (window, view, _) = open(cx, WindowSettings::default());
    common::set_caret(cx, &view, 2);
    press_and_wait(cx, window, "secondary-up");
    assert_eq!(common::caret(cx, &view), 2);
}

#[gpui_kit::test]
fn a_key_of_triad_acts_in_a_window_of_triad(cx: &mut TestAppContext) {
    cx.update(|cx| embedding(&KeyBindings::default(), cx));
    let (window, _, finished) = open(cx, WindowSettings::default());
    press_and_wait(cx, window, "secondary-w");
    assert_eq!(finished.codes(), [ExitCode::Cancelled]);
}
