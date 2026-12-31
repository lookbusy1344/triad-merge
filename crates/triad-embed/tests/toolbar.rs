//! The title bar and the toolbar of triad in a window of the host.

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::AppMenuBar;
use gpui_kit::component::{ActiveTheme as _, Root, TITLE_BAR_HEIGHT};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Pixels, Render, Styled as _, TestAppContext,
    Window, actions, div, px,
};
use triad_embed::{LocalOffset, Options, ToolButton, gpui_kit, mark_button, toolbar, window_top};

actions!(toolbar_host, [Reload, Send]);

const CONTEXT: &str = "Host";
const TEXT_SIZE: Pixels = px(8.4);
const MARK: &str = "host-mark";
const MENU_MARK: &str = "menu-mark";
const RELOAD: &str = "reload";
const RELOAD_LABEL: &str = "reload-label";
const SEND: &str = "send";

/// A window of the host, which counts what its controls do.
struct Host {
    focus: FocusHandle,
    menus: Option<Entity<AppMenuBar>>,
    reloads: usize,
    sends: usize,
}

/// How many times the mark ran.
#[derive(Default)]
struct Marks(usize);

impl gpui_kit::Global for Marks {}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mark = |id| {
            mark_button(id, div().size_4(), "About host".into(), |cx| {
                cx.default_global::<Marks>().0 += 1;
            })
        };
        let reload = ToolButton {
            id: RELOAD.into(),
            icon: IconName::Undo2,
            name: "Reload the host".into(),
            label: Some((RELOAD_LABEL.into(), "Reload".into())),
            action: Box::new(Reload),
            is_disabled: false,
            is_on: Some(self.reloads % 2 == 1),
        };
        let send = ToolButton {
            id: SEND.into(),
            icon: IconName::Save,
            name: "Send".into(),
            label: None,
            action: Box::new(Send),
            is_disabled: true,
            is_on: None,
        };
        let groups = [reload, send]
            .map(|tool| vec![tool.render(CONTEXT, TEXT_SIZE).into_any_element()])
            .into();
        let own_mark = self.menus.is_none().then(|| mark(MARK));
        let tools = toolbar("Tools".into(), own_mark, groups, cx.theme());
        let menus = self.menus.clone().map(|bar| (mark(MENU_MARK), bar));
        div()
            .size_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Reload, _, _| this.reloads += 1))
            .on_action(cx.listener(|this, _: &Send, _, _| this.sends += 1))
            .child(window_top(menus, tools, window, cx))
    }
}

fn open(cx: &mut TestAppContext, has_menus: bool) -> (AnyWindowHandle, Entity<Host>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        let options = Options {
            settings_file: None,
            host_keys: &[],
            language: None,
            time_offset: LocalOffset::UTC,
            diff_font_size: None,
            journal_dir: None,
            watch_files: false,
            write_queue: None,
            identity: None,
        };
        triad_embed::init(options, cx);
        cx.bind_keys([KeyBinding::new("f5", Reload, None)]);
        cx.set_global(Marks::default());
    });
    let mut host = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let menus = has_menus.then(|| AppMenuBar::new(cx));
            Host { focus, menus, reloads: 0, sends: 0 }
        });
        host = Some(view.clone());
        Root::new(view, window, cx)
    });
    (window.into(), host.expect("the host"))
}

/// Click the elements, one after the other.
fn click(cx: &mut TestAppContext, window: AnyWindowHandle, ids: &[&'static str]) {
    for id in ids {
        window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click(*id, cx);
            })
            .expect("a window");
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_tool_button_runs_its_action_unless_it_is_disabled(cx: &mut TestAppContext) {
    let (window, host) = open(cx, false);
    click(cx, window, &[RELOAD, SEND]);
    assert_eq!(host.read_with(cx, |host, _| (host.reloads, host.sends)), (1, 0));
    window
        .update(cx, |_, window, _| {
            assert_eq!(window.find(RELOAD).label(), Some("Reload the host"));
            assert_eq!(window.find(SEND).disabled(), Some(true));
        })
        .expect("a window");
}

/// The state of `RELOAD` changes with each click.
#[gpui_kit::test]
fn a_tool_button_tells_if_its_toggle_is_on(cx: &mut TestAppContext) {
    let (window, _) = open(cx, false);
    let states = |cx: &mut TestAppContext| {
        window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                [RELOAD, SEND].map(|id| window.find(id).checked())
            })
            .expect("a window")
    };
    assert_eq!(states(cx), [Some(false), None]);
    click(cx, window, &[RELOAD]);
    assert_eq!(states(cx), [Some(true), None]);
}

#[gpui_kit::test]
fn the_mark_of_the_host_runs_what_the_host_gives(cx: &mut TestAppContext) {
    let (window, _) = open(cx, false);
    click(cx, window, &[MARK]);
    assert_eq!(cx.update(|cx| cx.global::<Marks>().0), 1);
}

/// `docs/STYLE.md` § Title bar and § Space: the groups are 16 px apart, and all controls are in
/// the title bar.
#[gpui_kit::test]
fn the_title_bar_holds_the_toolbar(cx: &mut TestAppContext) {
    let (window, _) = open(cx, false);
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            let [mark, reload, label, send] =
                [MARK, RELOAD, RELOAD_LABEL, SEND].map(|id| window.find(id).bounds());
            assert_eq!(reload.left() - mark.right(), px(16.));
            assert_eq!(send.left() - reload.right(), px(16.));
            assert!(reload.contains(&label.center()));
            assert!(send.bottom() < TITLE_BAR_HEIGHT, "{send:?}");
        })
        .expect("a window");
}

#[gpui_kit::test]
fn the_toolbar_is_below_the_title_bar_with_menus(cx: &mut TestAppContext) {
    let (window, _) = open(cx, true);
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find(MENU_MARK).bounds().bottom() < TITLE_BAR_HEIGHT);
            assert!(window.find(RELOAD).bounds().top() >= TITLE_BAR_HEIGHT);
        })
        .expect("a window");
}
