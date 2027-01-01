//! The in-window menu bar of Linux and Windows (spec §2.2). macOS shows the same menus in
//! the global bar.

use std::sync::Arc;

use gpui_kit::component::menu::AppMenuBar;
use gpui_kit::component::{ActiveTheme as _, GlobalState, TitleBar, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, Global, Hsla, IntoElement, Menu, ParentElement as _,
    Pixels, Rems, Stateful, Styled as _, TitlebarOptions, Window, WindowOptions, point,
    prelude::FluentBuilder as _, px,
};
use image::RgbaImage;

use crate::scale::{self, at_base};
use crate::{Cancel, ViewTicks, logo, pick_list, strings, toolbar};

pub(crate) const IN_WINDOW: bool = !cfg!(target_os = "macos");

/// The height of a title bar that a window draws: that of Zed, 34 px at the default base size.
pub const TITLE_BAR_HEIGHT: Rems = at_base(34.);
/// The height of the traffic lights of macOS, which have one size.
const TRAFFIC_LIGHTS: Pixels = px(16.);
/// The room at the left of the traffic lights, as in Zed.
const TRAFFIC_LIGHTS_LEFT: Pixels = px(9.);

/// The title bar of a window that draws its own, at the base size. The traffic lights of macOS
/// are in its middle.
#[must_use]
pub fn titlebar_options(cx: &App) -> TitlebarOptions {
    let top = (scale::pixels(TITLE_BAR_HEIGHT, cx) - TRAFFIC_LIGHTS) / 2.;
    TitlebarOptions {
        traffic_light_position: Some(point(TRAFFIC_LIGHTS_LEFT, top)),
        ..TitleBar::title_bar_options()
    }
}

/// An empty title bar at the base size.
pub(crate) fn sized_bar() -> TitleBar {
    TitleBar::new().h(TITLE_BAR_HEIGHT)
}

/// The window options of a window that draws its own title bar: a merge, diff or tool window.
pub(crate) fn window_options(cx: &App) -> WindowOptions {
    let titlebar = Some(titlebar_options(cx));
    named(WindowOptions { titlebar, ..TitleBar::window_options() }, cx)
}

/// The window options of a window with the title bar of the system: a dialog.
pub(crate) fn plain_options(cx: &App) -> WindowOptions {
    named(WindowOptions::default(), cx)
}

/// The application that a Linux desktop puts the windows under.
#[derive(Debug, Clone)]
pub struct Identity {
    /// The name of its desktop entry, without `.desktop`.
    pub app_id: String,
    /// The icon of the windows on X11.
    pub icon: Arc<RgbaImage>,
}

impl Global for Identity {}

/// `options` with the name and icon that a Linux desktop shows for the window: those of the host,
/// if it gives them.
fn named(options: WindowOptions, cx: &App) -> WindowOptions {
    let Identity { app_id, icon } = cx
        .try_global::<Identity>()
        .cloned()
        .unwrap_or_else(|| Identity { app_id: strings::PROGRAM.to_owned(), icon: logo::icon() });
    WindowOptions { app_id: Some(app_id), icon: Some(icon), ..options }
}

/// Give the in-window bars their menus. A bar reads them when it is built.
pub(crate) fn publish(menus: Vec<Menu>, cx: &mut App) {
    GlobalState::global_mut(cx).set_app_menus(menus.into_iter().map(Menu::owned).collect());
}

/// A window's menus: its own bar, on the platforms that draw one, and the View menu ticks it
/// last showed.
#[derive(Debug)]
pub(crate) struct WindowMenu {
    bar: Option<Entity<AppMenuBar>>,
    shown: Option<ViewTicks>,
}

impl WindowMenu {
    pub(crate) fn new(cx: &mut App) -> Self {
        let own = IN_WINDOW && !crate::is_embedded(cx);
        Self { bar: own.then(|| AppMenuBar::new(cx)), shown: None }
    }

    /// The window's own bar; none on macOS or in the application of another program.
    pub(crate) fn bar(&self) -> Option<&Entity<AppMenuBar>> {
        self.bar.as_ref()
    }

    /// Put `ticks` in the menu bars while the window is active and they changed: the global
    /// bar, and the window's own bar where there is one. The menus of another program stay.
    pub(crate) fn show(&mut self, ticks: ViewTicks, window: &Window, cx: &mut App) {
        if crate::is_embedded(cx) || !window.is_window_active() || self.shown == Some(ticks) {
            return;
        }
        self.shown = Some(ticks);
        cx.set_menus(crate::menus(ticks));
        publish(crate::menus(ticks), cx);
        if let Some(bar) = &self.bar {
            bar.update(cx, AppMenuBar::reload);
        }
    }

    /// Forget what was shown, so the next [`WindowMenu::show`] shows it again: another window
    /// may have changed the bars since.
    pub(crate) fn forget(&mut self) {
        self.shown = None;
    }
}

/// The title bar's left padding in full screen, where macOS hides the traffic lights:
/// gpui-component's full-screen inset, 0.75 rem. A padding triad sets replaces the inset.
const FULL_SCREEN_INSET: Rems = at_base(12.);

/// An empty title bar on `fill`, the chrome tone, which gives up the room of the traffic
/// lights in full screen on macOS.
pub(crate) fn title_bar(full_screen: bool, fill: Hsla) -> TitleBar {
    sized_bar().bg(fill).when(full_screen && !IN_WINDOW, |bar| bar.pl(FULL_SCREEN_INSET))
}

/// The close button of a title bar: it cancels.
fn cancel(_: &ClickEvent, window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(Cancel), cx);
}

/// The top of a window with a toolbar: the title bar, then `tools`. On Linux and Windows the
/// title bar holds the mark and the menus `bar`. Without `bar`, it holds `tools`: on macOS
/// beside the traffic lights, whose room it gives up in full screen, which hides them. Its
/// close button cancels, as the key does, so that unsaved work is asked about. `fill` is the
/// chrome tone.
pub(crate) fn render(
    bar: Option<&Entity<AppMenuBar>>,
    tools: impl IntoElement,
    dark: bool,
    full_screen: bool,
    fill: Hsla,
) -> AnyElement {
    let menus = bar.map(|bar| (toolbar::mark(dark), bar.clone()));
    top(menus, tools, full_screen, fill, cancel)
}

/// The top of a window: [`render`] with the mark and the bar of `menus`, and with `close` for
/// the close button that the title bar draws on Linux.
fn top(
    menus: Option<(Stateful<Div>, Entity<AppMenuBar>)>,
    tools: impl IntoElement,
    full_screen: bool,
    fill: Hsla,
    close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    match menus {
        Some((mark, bar)) => v_flex()
            .w_full()
            .flex_none()
            .child(
                sized_bar()
                    .bg(fill)
                    .on_close_window(close)
                    .child(h_flex().gap_2().child(mark).child(bar)),
            )
            .child(tools)
            .into_any_element(),
        None => title_bar(full_screen, fill).on_close_window(close).child(tools).into_any_element(),
    }
}

/// The top of a window of another program: the title bar with `tools`, or with the mark and
/// the bar of `menus` over `tools`. Its close button removes the window.
pub fn window_top(
    menus: Option<(Stateful<Div>, Entity<AppMenuBar>)>,
    tools: impl IntoElement,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let fill = pick_list::shade(cx.theme());
    top(menus, tools, window.is_fullscreen(), fill, |_, window, _| window.remove_window())
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use gpui_kit::TestAppContext;

    use super::*;

    /// The name of `packaging/linux/triad-merge.desktop`, which a desktop matches to the window.
    const DESKTOP_ENTRY: &str = "triad-merge";
    /// The fill of the stem in `images/triad-icon.svg`, opaque.
    const STEM_GREEN: [u8; 4] = [0x00, 0xB1, 0x40, 0xFF];

    fn options(cx: &mut TestAppContext) -> [WindowOptions; 2] {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init(cx);
            [window_options(cx), plain_options(cx)]
        })
    }

    #[gpui_kit::test]
    fn every_window_names_the_desktop_entry(cx: &mut TestAppContext) {
        for options in options(cx) {
            assert_eq!(options.app_id.as_deref(), Some(DESKTOP_ENTRY));
        }
    }

    #[gpui_kit::test]
    fn every_window_in_a_host_has_the_identity_of_the_host(cx: &mut TestAppContext) {
        let icon = Arc::new(RgbaImage::new(1, 1));
        let identity = Identity { app_id: "host".to_owned(), icon: Arc::clone(&icon) };
        cx.update(|cx| cx.set_global(identity));
        for options in options(cx) {
            assert_eq!(options.app_id.as_deref(), Some("host"));
            assert!(options.icon.is_some_and(|shown| Arc::ptr_eq(&shown, &icon)));
        }
    }

    /// X11 takes the icon from the window. The stem of the mark is at the centre of the icon.
    #[gpui_kit::test]
    fn every_window_carries_the_app_icon(cx: &mut TestAppContext) {
        for options in options(cx) {
            let icon = options.icon.expect("an icon");
            assert_eq!(icon.dimensions(), (128, 128));
            assert_eq!(icon.get_pixel(64, 80).0, STEM_GREEN);
        }
    }

    /// Zed's title bar: the system's is hidden, the traffic lights sit 9 px in from the top
    /// left, and the app moves the window.
    #[gpui_kit::test]
    fn a_window_with_a_toolbar_draws_its_own_title_bar(cx: &mut TestAppContext) {
        let [options, _] = options(cx);
        let titlebar = options.titlebar.expect("title bar options");
        assert!(titlebar.appears_transparent);
        assert_eq!(titlebar.traffic_light_position, Some(gpui_kit::point(px(9.), px(9.))));
        assert!(options.app_owns_titlebar_drag);
    }

    /// The lights are 16 px high: at 24 points the bar is 34 × 2.4 = 81.6 px, which leaves
    /// 32.8 px on each side of them.
    #[gpui_kit::test]
    fn the_traffic_lights_are_in_the_middle_of_a_larger_title_bar(cx: &mut TestAppContext) {
        let options = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init(cx);
            scale::install(px(24.), cx);
            titlebar_options(cx)
        });
        let at = options.traffic_light_position.expect("a position");
        assert_eq!(at.x, px(9.));
        assert!((at.y - px(32.8)).abs() < px(0.01), "{at:?}");
    }
}
