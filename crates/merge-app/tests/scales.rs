//! Each window at several base sizes (`docs/STYLE.md` § Scale). These tests are too slow for
//! each commit: `script/test-scales` runs them, before a release and after a change of a size.
//!
//! Each test opens a window at the default base size and at each of [`BASE_SIZES`], the second
//! time in a window as many times larger. Each element must then be as many times larger, so a
//! size that does not follow the base shows here by the name of its element.

use std::collections::BTreeMap;

use gpui_kit::base::test_support::{snapshots, texts};
use gpui_kit::{AnyWindowHandle, Bounds, ElementId, Pixels, Role, Size, TestAppContext, px};
use merge_app::diff_window::{DiffFile, DiffSettings, Origin};
use merge_app::{WindowSettings, scale};
use merge_config::settings::{DEFAULT_FONT_SIZE, DiffLayout, FONT_SIZES};

use crate::common::{self, act, doc, settle_scroll};

/// Both ends of the sizes that the setting takes, and sizes between them.
const BASE_SIZES: [f32; 6] = [*FONT_SIZES.start(), 8., 12., 16., 20., *FONT_SIZES.end()];
/// The content of a window on the smallest laptop display that triad supports.
const LAPTOP: Size<Pixels> = Size { width: px(1280.), height: px(740.) };
/// What a side of an element can differ by in pixels: two borders of 1 px and two roundings.
const LEAST_TOLERANCE: f32 = 4.;
/// What it can differ by as a part of its length, where roundings add up over rows.
const TOLERANCE: f32 = 0.06;

/// The title bar. The traffic lights of macOS and the window buttons of Windows at its ends have
/// one size, so the parts between them do not move in proportion.
const TITLE_BAR: &str = "title-bar › ";

/// The search panel of the result editor, which is a part of gpui-component.
const SEARCH_PANEL: &str = "search-panel › ";

/// The size of each element and each text of a window, by its path.
type Sizes = BTreeMap<String, Bounds<Pixels>>;

/// The path of an element without its views, whose ids are different in each window, and without
/// the frame that each window has.
fn name(path: &[ElementId]) -> String {
    const FRAME: [&str; 3] = ["WindowBorder", "window-backdrop", "root"];
    let parts = path.iter().filter(|part| !matches!(part, ElementId::View(_)));
    let parts = parts.map(|part| {
        let part = part.to_string();
        // An editor puts the ID of its entity in its name.
        if part.strip_prefix("input-").is_some_and(|id| id.parse::<u64>().is_ok()) {
            "editor".to_owned()
        } else {
            part
        }
    });
    parts.filter(|part| !FRAME.iter().any(|f| part.ends_with(f))).collect::<Vec<_>>().join(" › ")
}

fn sizes(cx: &mut TestAppContext, window: AnyWindowHandle) -> Sizes {
    act(cx, window, |window, _| {
        let elements = snapshots(window)
            .into_iter()
            .filter(gpui_kit::test::ElementSnapshot::visible)
            .map(|element| (name(element.path()), element.bounds()));
        let texts = texts(window)
            .into_iter()
            .filter(gpui_kit::base::test_support::TextSnapshot::visible)
            .map(|text| (format!("{} {:?}", name(text.path()), text.text()), text.bounds()));
        elements.chain(texts).collect()
    })
}

fn resize(cx: &mut TestAppContext, window: AnyWindowHandle, size: Size<Pixels>) {
    cx.simulate_window_resize(window, size);
    settle_scroll(cx, window);
    cx.run_until_parked();
    settle_scroll(cx, window);
}

/// Open a window with `open` at `points`.
fn open_at<G>(
    cx: &mut TestAppContext,
    points: f32,
    open: &impl Fn(&mut TestAppContext) -> (G, AnyWindowHandle),
) -> (G, AnyWindowHandle) {
    common::set_base_size(points);
    let (guard, window) = open(cx);
    cx.update(|cx| scale::install(px(points), cx));
    (guard, window)
}

/// Close each window, so that the next one opens as the first.
fn close_all(cx: &mut TestAppContext) {
    for window in cx.update(|cx| cx.windows()) {
        act(cx, window, |window, _| window.remove_window());
    }
    cx.run_until_parked();
}

/// Each element of the window of `open` follows the base size, in a window of `width` by
/// `height` at the default base size.
#[track_caller]
fn assert_scales<G>(
    cx: &mut TestAppContext,
    (width, height): (f32, f32),
    open: impl Fn(&mut TestAppContext) -> (G, AnyWindowHandle),
) {
    let (guard, window) = open_at(cx, DEFAULT_FONT_SIZE, &open);
    resize(cx, window, gpui_kit::size(px(width), px(height)));
    let base = sizes(cx, window);
    assert!(!base.is_empty(), "the window has elements");
    close_all(cx);
    drop(guard);
    let mut wrong = Vec::new();
    for points in BASE_SIZES {
        let factor = points / DEFAULT_FONT_SIZE;
        let (guard, window) = open_at(cx, points, &open);
        resize(cx, window, gpui_kit::size(px(width * factor), px(height * factor)));
        let scaled = sizes(cx, window);
        for (path, at_base) in &base {
            let in_title_bar = path.contains(TITLE_BAR);
            let Some(shown) = scaled.get(path) else {
                wrong.push(format!("{points}: {path} does not show"));
                continue;
            };
            let sides = [
                ("width", at_base.size.width, shown.size.width),
                ("height", at_base.size.height, shown.size.height),
                ("left", at_base.left(), shown.left()),
                ("top", at_base.top(), shown.top()),
            ];
            for (side, at_base, shown) in sides {
                // gpui-component gives the field of the editor's search panel a padding in pixels.
                if side == "left" && path.contains(SEARCH_PANEL) {
                    continue;
                }
                if in_title_bar && (side == "left" || (side == "width" && path.ends_with(" › bar")))
                {
                    continue;
                }
                let expected = f32::from(at_base) * factor;
                let tolerance = (expected.abs() * TOLERANCE).max(LEAST_TOLERANCE * factor.max(1.));
                if (f32::from(shown) - expected).abs() > tolerance {
                    wrong.push(format!("{points}: {side} of {path}: {shown:?}, not {expected} px"));
                }
            }
        }
        close_all(cx);
        drop(guard);
    }
    assert!(
        wrong.is_empty(),
        "{} sizes do not follow the base:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Each button and field of the window of `open` is in a window of the size of a laptop.
#[track_caller]
fn assert_fits<G>(
    cx: &mut TestAppContext,
    open: impl Fn(&mut TestAppContext) -> (G, AnyWindowHandle),
) {
    let mut wrong = Vec::new();
    for points in BASE_SIZES {
        let (guard, window) = open_at(cx, points, &open);
        let opened = act(cx, window, |window, _| window.viewport_size());
        resize(cx, window, opened.min(&LAPTOP));
        let controls = act(cx, window, |window, _| {
            let view = window.viewport_size();
            snapshots(window)
                .into_iter()
                .filter(|control| {
                    matches!(
                        control.role(),
                        Some(Role::Button | Role::TextInput | Role::MultilineTextInput | Role::Tab)
                    )
                })
                .filter(|control| {
                    let at = control.bounds();
                    !control.visible()
                        || at.left() < px(0.)
                        || at.right() > view.width
                        || at.top() < px(0.)
                        || at.bottom() > view.height
                })
                .map(|control| {
                    format!("{points}: {} at {:?}", name(control.path()), control.bounds())
                })
                .collect::<Vec<_>>()
        });
        wrong.extend(controls);
        close_all(cx);
        drop(guard);
    }
    assert!(wrong.is_empty(), "controls out of the window:\n{}", wrong.join("\n"));
}

/// A test of the scale and a test of the fit of one window.
macro_rules! scales {
    ($name:ident, $size:expr, $open:expr $(,)?) => {
        mod $name {
            use super::*;

            #[gpui_kit::test]
            fn each_element_follows_the_base_size(cx: &mut TestAppContext) {
                assert_scales(cx, $size, $open);
            }

            #[gpui_kit::test]
            fn each_control_is_in_a_laptop_window(cx: &mut TestAppContext) {
                assert_fits(cx, $open);
            }
        }
    };
}

fn merge(cx: &mut TestAppContext, settings: WindowSettings) -> ((), AnyWindowHandle) {
    let doc = doc("a\nb\nc\nd\n", "a\nl\nc\nd\n", "a\nr\nc\ne\n");
    let (window, _) =
        common::open_rendered(cx, |cx| merge_app::open(doc, settings, common::unrecorded(), cx));
    cx.run_until_parked();
    ((), window)
}

fn diff(cx: &mut TestAppContext, layout: DiffLayout) -> ((), AnyWindowHandle) {
    let file = |name: &str, text: &str| DiffFile {
        origin: Origin::Revision { title: name.to_owned() },
        text: merge_core::text::Text::decode(text.as_bytes().to_vec()).expect("decodes"),
        read_only: false,
    };
    let settings = DiffSettings {
        typography: common::settings().typography,
        layout,
        ..DiffSettings::default()
    };
    let (left, right) = (file("old", "a\nb\nc\n"), file("new", "a\nB\nc\n"));
    let (window, _) = common::open_rendered(cx, |cx| {
        merge_app::diff_window::open(left, right, settings, common::unrecorded(), cx)
    });
    cx.run_until_parked();
    ((), window)
}

scales!(merge_window, (1400., 900.), |cx| merge(cx, common::settings()));
scales!(merge_with_its_base, (1400., 900.), |cx| {
    merge(cx, WindowSettings { base_pane: true, ..common::settings() })
});
scales!(merge_with_the_more_menu, (1400., 900.), |cx| {
    let ((), window) = merge(cx, common::settings());
    common::click_and_wait(cx, window, merge_app::toolbar::MORE_ID);
    ((), window)
});
scales!(merge_with_go_to_line, (1400., 900.), |cx| {
    let ((), window) = merge(cx, common::settings());
    act(cx, window, |window, cx| window.dispatch_action(Box::new(merge_app::GoToLine), cx));
    ((), window)
});
scales!(merge_with_find, (1400., 900.), |cx| {
    let ((), window) = merge(cx, common::settings());
    act(cx, window, |window, cx| window.dispatch_action(Box::new(merge_app::Find), cx));
    ((), window)
});
scales!(about, (360., 300.), |cx| {
    let (_, about) = crate::about::shown(cx);
    ((), about)
});
scales!(diff_side_by_side, (1400., 900.), |cx| diff(cx, DiffLayout::SideBySide));
scales!(diff_unified, (1400., 900.), |cx| diff(cx, DiffLayout::Unified));
scales!(open_dialog, (760., 480.), |cx| {
    let (window, _) = crate::open_dialog::opened(cx);
    ((), window)
});
scales!(directories, (900., 600.), |cx| {
    let dirs = crate::dirs::mixed();
    let start = dirs.start();
    let window = crate::dirs::open(cx, start).window;
    (dirs, window)
});
scales!(images, (1200., 800.), |cx| {
    let side = |title, size| crate::images::side(title, Some(crate::images::png(size, size)));
    // Images that fill their panes at each size.
    let window = crate::images::open(cx, side("old", 2000), side("new", 2000)).window;
    ((), window)
});

mod jj_repo {
    use super::*;

    scales!(split, (1400., 900.), |cx| {
        let (fixture, _) = crate::split::jj_repo::working_copy();
        let window = crate::split::jj_repo::start(cx, &fixture).0.window;
        (fixture, window)
    });
    scales!(absorb, (1400., 900.), |cx| {
        let (fixture, ..) = crate::absorb::jj_repo::stack();
        let window = crate::absorb::jj_repo::start(cx, &fixture).window;
        (fixture, window)
    });
    scales!(history, (900., 600.), |cx| {
        let (fixture, _) = crate::history::jj_repo::edited();
        let window = crate::history::jj_repo::start(cx, &fixture, None).window;
        (fixture, window)
    });
    scales!(evolog, (900., 600.), |cx| {
        let fixture = vcs_jj::testing::Fixture::new();
        let [.., edited] = crate::evolog::jj_repo::edited_after_a_rebase(&fixture);
        let window = crate::evolog::jj_repo::start(cx, &fixture, &edited.change_id).window;
        (fixture, window)
    });
    scales!(stack, (900., 600.), |cx| {
        let (fixture, ..) = common::stacked();
        let window = crate::stack::jj_repo::start(cx, &fixture).window;
        (fixture, window)
    });
    scales!(converge, (1100., 760.), |cx| {
        let (fixture, _) = crate::converge::jj_repo::three_conflicting();
        let window = crate::converge::jj_repo::start(cx, &fixture).window;
        (fixture, window)
    });
}
