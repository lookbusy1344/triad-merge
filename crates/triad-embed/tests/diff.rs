//! The panes of a diff in a window of the host.

use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyView, AnyWindowHandle, AppContext as _, Context, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window, div,
};
use merge_app::diff_window::{DiffWindow, pane_id};
use merge_core::diff2::Side;
use merge_core::text::DecodeError;
use triad_embed::{DiffError, FileDiff, LocalOffset, Options, diff_view, gpui_kit};

/// A window of the host with one panel.
struct Panel(AnyView);

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn window(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(gpui_kit::init);
    cx.add_window(|window, cx| Root::new(cx.new(|_| Empty), window, cx)).into()
}

fn init(cx: &mut TestAppContext) {
    let options = Options {
        settings_file: None,
        host_keys: &[],
        language: None,
        time_offset: LocalOffset::UTC,
        journal_dir: None,
        watch_files: false,
    };
    cx.update(|cx| triad_embed::init(options, cx));
}

fn load(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    bytes: [Option<&[u8]>; 2],
) -> Result<AnyView, DiffError> {
    let diff = FileDiff {
        path: "src/a.rs".to_owned(),
        titles: ["Parent".to_owned(), "Commit".to_owned()],
        bytes: bytes.map(|side| side.map(<[u8]>::to_vec)),
    };
    let loading = window.update(cx, |_, window, cx| diff_view(diff, window, cx)).expect("a window");
    cx.foreground_executor().block_test(loading)
}

fn texts(cx: &mut TestAppContext, view: &AnyView) -> [String; 2] {
    let view = view.clone().downcast::<DiffWindow>().expect("the panes of a diff");
    cx.read(|cx| {
        [Side::Left, Side::Right].map(|side| view.read(cx).editor(side).read(cx).text().to_string())
    })
}

#[gpui_kit::test]
fn the_panes_of_a_file_show_in_a_panel_of_the_host(cx: &mut TestAppContext) {
    let host = window(cx);
    init(cx);
    let view = load(cx, host, [Some(b"a\nb\n"), Some(b"a\nc\n")]).expect("the panes");
    assert_eq!(texts(cx, &view), ["a\nb\n", "a\nc\n"]);
    let shown = host
        .update(cx, |_, window, cx| {
            let panel = cx.new(|_| Panel(view));
            window.replace_root(cx, |window, cx| Root::new(panel, window, cx));
            window.render_frame(cx);
            [Side::Left, Side::Right].map(|side| window.find(pane_id(side)).bounds())
        })
        .expect("a window");
    // Side by side.
    assert!(shown[0].right() <= shown[1].left(), "{shown:?}");
    assert_eq!(shown[0].top(), shown[1].top());
    assert_eq!(cx.windows().len(), 1);
}

/// The user moves through a list of the host with the keys while the diffs load.
#[gpui_kit::test]
fn the_panes_leave_the_focus_in_the_host(cx: &mut TestAppContext) {
    let host = window(cx);
    init(cx);
    let list = cx.update(|cx| cx.focus_handle());
    host.update(cx, |_, window, cx| list.focus(window, cx)).expect("a window");
    load(cx, host, [Some(b"a\n"), Some(b"b\n")]).expect("the panes");
    let is_focused = host.update(cx, |_, window, _| list.is_focused(window)).expect("a window");
    assert!(is_focused);
}

/// The commit adds the file.
#[gpui_kit::test]
fn a_side_without_the_file_is_empty(cx: &mut TestAppContext) {
    let host = window(cx);
    init(cx);
    let view = load(cx, host, [None, Some(b"a\n")]).expect("the panes");
    assert_eq!(texts(cx, &view), ["", "a\n"]);
}

#[gpui_kit::test]
fn a_binary_file_is_an_error(cx: &mut TestAppContext) {
    let host = window(cx);
    init(cx);
    let error = load(cx, host, [Some(b"a\n"), Some(b"\0")]).expect_err("no panes");
    assert!(matches!(error, DiffError::Decode(DecodeError::Binary)), "{error:?}");
}

#[gpui_kit::test]
fn a_diff_before_init_is_an_error(cx: &mut TestAppContext) {
    let host = window(cx);
    let error = load(cx, host, [None, None]).expect_err("no panes");
    assert!(matches!(error, DiffError::NotInitialised), "{error:?}");
}
