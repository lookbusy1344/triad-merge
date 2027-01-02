//! The segmented control of triad in a window of the host.

use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, IntoElement, ParentElement as _, Pixels, Render,
    Styled as _, TestAppContext, Window, div, px,
};
use triad_embed::{gpui_kit, segment, segments};

const LABELS: [&str; 3] = ["All files", "No files", "As here"];
/// STYLE.md § Controls, Segmented control.
const HEIGHT: Pixels = px(22.);
const SHARED_EDGE: Pixels = px(1.);

/// A window of the host with the choice at `chosen` selected.
struct Host {
    chosen: usize,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = LABELS.iter().enumerate().map(|(place, label)| {
            segment(place, *label, place == self.chosen, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.chosen = place;
                    cx.notify();
                },
            ))
        });
        div().size_full().flex().child(segments(choices, cx))
    }
}

#[gpui_kit::test]
fn a_choice_in_words_is_one_control_that_does_not_move(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let window: AnyWindowHandle = cx
        .add_window(|window, cx| {
            let host = cx.new(|_| Host { chosen: 0 });
            Root::new(host, window, cx)
        })
        .into();
    window
        .update(cx, |_, window, cx| {
            window.render_frame(cx);
            let bounds = |window: &Window| [0_usize, 1, 2].map(|at| window.find(at).bounds());
            let before = bounds(window);
            assert_eq!(before.map(|one| one.size.height), [HEIGHT; 3]);
            assert_eq!(before[1].left(), before[0].right() - SHARED_EDGE);
            assert_eq!(before[2].left(), before[1].right() - SHARED_EDGE);
            let names = [0_usize, 1, 2].map(|at| window.find(at).label().map(str::to_owned));
            assert_eq!(names, LABELS.map(|label| Some(label.to_owned())));
            window.click(2_usize, cx);
            window.render_frame(cx);
            assert_eq!(bounds(window), before);
        })
        .expect("the window is open");
}
