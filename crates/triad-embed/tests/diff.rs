//! The panes of a diff in a window of the host.

use std::time::Duration;

use gpui_kit::base::input::set_test_wrap_budget;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext as _, Context, IntoElement, ParentElement as _,
    Render, ScrollDelta, Styled as _, TestAppContext, Window, div, point, px,
};
use merge_app::diff_window::{DiffWindow, pane_id};
use merge_core::diff2::Side;
use merge_core::text::DecodeError;
use triad_embed::{
    DiffError, DiffPanes, DiffStep, FileDiff, LocalOffset, Options, diff_view, gpui_kit,
};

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
    init_with(None, cx);
}

fn init_with(diff_font_size: Option<f32>, cx: &mut TestAppContext) {
    let options = Options {
        settings_file: None,
        host_keys: &[],
        language: None,
        time_offset: LocalOffset::UTC,
        diff_font_size,
        journal_dir: None,
        watch_files: false,
        write_queue: None,
        identity: None,
    };
    cx.update(|cx| triad_embed::init(options, cx));
}

fn load(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    bytes: [Option<&[u8]>; 2],
) -> Result<DiffPanes, DiffError> {
    let diff = FileDiff {
        path: "src/a.rs".to_owned(),
        titles: ["Parent".to_owned(), "Commit".to_owned()],
        bytes: bytes.map(|side| side.map(<[u8]>::to_vec)),
    };
    let loading = window.update(cx, |_, window, cx| diff_view(diff, window, cx)).expect("a window");
    cx.foreground_executor().block_test(loading)
}

fn texts(cx: &mut TestAppContext, panes: &DiffPanes) -> [String; 2] {
    let view = panes.view().downcast::<DiffWindow>().expect("the panes of a diff");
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
            let panel = cx.new(|_| Panel(view.view()));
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

/// The height of a line of the panes, in a host with this text size for them.
fn line_height(diff_font_size: Option<f32>, cx: &mut TestAppContext) -> f32 {
    let host = window(cx);
    init_with(diff_font_size, cx);
    let view = load(cx, host, [Some(b"a\n"), Some(b"b\n")]).expect("the panes").view();
    let diff = view.clone().downcast::<DiffWindow>().expect("the panes of a diff");
    host.update(cx, |_, window, cx| {
        let panel = cx.new(|_| Panel(view));
        window.replace_root(cx, |window, cx| Root::new(panel, window, cx));
        window.render_frame(cx);
        let editor = diff.read(cx).editor(Side::Left).read(cx);
        editor.line_height().expect("the pane is laid out").into()
    })
    .expect("a window")
}

/// The settings file has no `font-size`, so its value is 10.
#[gpui_kit::test]
fn the_host_sets_the_text_size_of_the_panes(cx: &mut TestAppContext) {
    let default = line_height(None, cx);
    let double = line_height(Some(20.), cx);
    assert!((double - 2. * default).abs() < f32::EPSILON, "{default} and {double}");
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

/// The line of the caret in each pane, from 0.
fn carets(cx: &mut TestAppContext, panes: &DiffPanes) -> [u32; 2] {
    let view = panes.view().downcast::<DiffWindow>().expect("the panes of a diff");
    cx.read(|cx| {
        [Side::Left, Side::Right]
            .map(|side| view.read(cx).editor(side).read(cx).cursor_position().line)
    })
}

fn go(
    cx: &mut TestAppContext,
    host: AnyWindowHandle,
    panes: &DiffPanes,
    step: DiffStep,
) -> (bool, [u32; 2]) {
    let is_there = host.update(cx, |_, window, cx| panes.go(step, window, cx)).expect("a window");
    cx.run_until_parked();
    (is_there, carets(cx, panes))
}

/// The lines 1, 3 and 5 are different, and the second difference adds a line at the right.
#[gpui_kit::test]
fn the_host_goes_through_the_differences(cx: &mut TestAppContext) {
    let host = window(cx);
    init(cx);
    let list = cx.update(|cx| cx.focus_handle());
    host.update(cx, |_, window, cx| list.focus(window, cx)).expect("a window");
    let sides = [Some(&b"a\n1\nb\n2\nc\n3\n"[..]), Some(&b"a\nx\nb\ny\ny\nc\nz\n"[..])];
    let panes = load(cx, host, sides).expect("the panes");
    assert_eq!(carets(cx, &panes), [1, 1]);
    assert_eq!(go(cx, host, &panes, DiffStep::Previous), (false, [1, 1]));
    assert_eq!(go(cx, host, &panes, DiffStep::Next), (true, [3, 3]));
    assert_eq!(go(cx, host, &panes, DiffStep::Next), (true, [5, 6]));
    assert_eq!(go(cx, host, &panes, DiffStep::Next), (false, [5, 6]));
    assert_eq!(go(cx, host, &panes, DiffStep::Previous), (true, [3, 3]));
    assert_eq!(go(cx, host, &panes, DiffStep::Last), (true, [5, 6]));
    assert_eq!(go(cx, host, &panes, DiffStep::First), (true, [1, 1]));
    let is_focused = host.update(cx, |_, window, _| list.is_focused(window)).expect("a window");
    assert!(is_focused);
}

/// Only the mode of the file is different.
#[gpui_kit::test]
fn a_file_with_equal_text_has_no_difference_to_go_to(cx: &mut TestAppContext) {
    let host = window(cx);
    init(cx);
    let panes = load(cx, host, [Some(b"a\nb\n"), Some(b"a\nb\n")]).expect("the panes");
    for step in [DiffStep::First, DiffStep::Previous, DiffStep::Next, DiffStep::Last] {
        assert_eq!(go(cx, host, &panes, step), (false, [0, 0]), "{step:?}");
    }
}

#[gpui_kit::test]
fn the_host_starts_and_stops_the_wrap(cx: &mut TestAppContext) {
    const LONG: usize = 2_000;
    let host = window(cx);
    init(cx);
    let long = "word ".repeat(LONG);
    let panes = load(cx, host, [Some(long.as_bytes()), Some(b"b\n")]).expect("the panes");
    let view = panes.view().downcast::<DiffWindow>().expect("the panes of a diff");
    let rows = |cx: &mut TestAppContext, wrap: Option<bool>| {
        host.update(cx, |_, window, cx| {
            if let Some(wrap) = wrap {
                panes.set_wrap(wrap, window, cx);
            }
            let host = cx.new(|_| Panel(panes.view()));
            window.replace_root(cx, |window, cx| Root::new(host, window, cx));
            window.render_frame(cx);
        })
        .expect("a window");
        cx.run_until_parked();
        cx.read(|cx| {
            let editor = view.read(cx).editor(Side::Left).read(cx);
            let rows = editor.display_map().buffer_line_to_display_row_range(0);
            (panes.wraps(cx), rows.expect("the line shows").len() > 1)
        })
    };
    assert_eq!(rows(cx, None), (Some(false), false));
    assert_eq!(rows(cx, Some(true)), (Some(true), true));
    // The same request again changes nothing.
    assert_eq!(rows(cx, Some(true)), (Some(true), true));
    assert_eq!(rows(cx, Some(false)), (Some(false), false));
}

/// Show `panes`, do `step` with the frame that shows the difference first, and draw frames until
/// no line waits for its wrap and the last scroll landed.
fn show_at_rest(
    cx: &mut TestAppContext,
    host: AnyWindowHandle,
    panes: &DiffPanes,
    step: impl Fn(&mut Window, &mut App),
) {
    /// The panes know the height of a row after the first frame, and scroll in the second one.
    const FRAMES_TO_SHOW: usize = 3;
    /// The frames that the spacers and the scroll take after the last line has its wrap.
    const LAST_FRAMES: usize = 5;
    let view = panes.view().downcast::<DiffWindow>().expect("the panes of a diff");
    host.update(cx, |_, window, cx| {
        let host = cx.new(|_| Panel(panes.view()));
        window.replace_root(cx, |window, cx| Root::new(host, window, cx));
        for _ in 0..FRAMES_TO_SHOW {
            window.render_frame(cx);
        }
        step(window, cx);
    })
    .expect("a window");
    let waits = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            [Side::Left, Side::Right]
                .iter()
                .any(|side| view.read(cx).editor(*side).read(cx).display_map().has_stale_lines())
        })
    };
    assert!(waits(cx), "the text is too short to wrap over more than one frame");
    let mut left = LAST_FRAMES;
    while left > 0 {
        left = if waits(cx) { LAST_FRAMES } else { left - 1 };
        host.update(cx, |_, window, cx| window.render_frame(cx)).expect("a window");
        cx.run_until_parked();
    }
}

/// Whether the start of `line`, from 0, is in view in each pane.
fn shows_line(cx: &mut TestAppContext, panes: &DiffPanes, line: usize) -> [bool; 2] {
    let view = panes.view().downcast::<DiffWindow>().expect("the panes of a diff");
    cx.read(|cx| {
        [Side::Left, Side::Right].map(|side| {
            let editor = view.read(cx).editor(side).read(cx);
            let row = editor.display_map().buffer_line_to_display_row(line);
            let row_height = f32::from(editor.line_height().expect("the pane is laid out"));
            #[expect(clippy::cast_precision_loss, reason = "a small number of rows")]
            let top = row as f32 * row_height + f32::from(editor.scroll_offset().y);
            top >= 0. && top + row_height <= f32::from(editor.input_bounds().size.height)
        })
    })
}

/// The lines above and below the only difference of [`wrapped`].
const ABOVE: usize = 60;

/// Panes that wrap over many frames, because each frame wraps one line out of view. Each line
/// that takes more rows moves the difference down.
fn wrapped(cx: &mut TestAppContext, host: AnyWindowHandle) -> DiffPanes {
    /// The words of the lines, in turn.
    const WORDS: [usize; 4] = [0, 150, 3, 60];
    init(cx);
    let lines = |count: usize| -> String {
        WORDS.iter().cycle().take(count).map(|&words| "word ".repeat(words) + "\n").collect()
    };
    let text = |changed: &str| lines(ABOVE) + changed + "\n" + &lines(ABOVE);
    let (left, right) = (text("a"), text(&"b ".repeat(400)));
    set_test_wrap_budget(Duration::ZERO);
    let panes = load(cx, host, [Some(left.as_bytes()), Some(right.as_bytes())]);
    let panes = panes.expect("the panes");
    host.update(cx, |_, window, cx| panes.set_wrap(true, window, cx)).expect("a window");
    panes
}

#[gpui_kit::test]
fn wrapped_panes_open_on_the_first_difference(cx: &mut TestAppContext) {
    let host = window(cx);
    let panes = wrapped(cx, host);
    show_at_rest(cx, host, &panes, |_, _| {});
    assert_eq!(shows_line(cx, &panes, ABOVE), [true, true]);
}

/// The user scrolls while the lines still wrap.
#[gpui_kit::test]
fn a_scroll_during_the_wrap_leaves_the_difference(cx: &mut TestAppContext) {
    let host = window(cx);
    let panes = wrapped(cx, host);
    show_at_rest(cx, host, &panes, |window, cx| {
        let up = ScrollDelta::Pixels(point(px(0.), px(5_000.)));
        window.scroll(pane_id(Side::Right), up, cx);
    });
    assert_eq!(shows_line(cx, &panes, ABOVE), [false, false]);
}

/// The limit is 10,000 lines (`docs/SETTINGS.md`).
#[gpui_kit::test]
fn a_file_that_is_too_long_never_wraps(cx: &mut TestAppContext) {
    let host = window(cx);
    init(cx);
    let long = "a\n".repeat(10_001);
    let panes = load(cx, host, [Some(long.as_bytes()), Some(b"b\n")]).expect("the panes");
    host.update(cx, |_, window, cx| panes.set_wrap(true, window, cx)).expect("a window");
    assert_eq!(cx.read(|cx| panes.wraps(cx)), None);
}
