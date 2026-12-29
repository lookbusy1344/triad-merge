//! A window one window opens over itself and waits on: the diff window's merge window
//! (Resolve, spec §6.1). The child's [`Finish`] comes back to the parent, which then closes
//! the child.

use std::rc::Rc;

use gpui_kit::{AnyWindowHandle, App, Context, Window};

use crate::{Finish, ignore_closed_view, tool_window};

/// The child window a parent opened, if any.
#[derive(Default)]
pub(crate) enum Child {
    #[default]
    Idle,
    /// Loading, or the platform is opening it.
    Opening,
    Open(AnyWindowHandle),
}

impl Child {
    /// Bring the child forward; true while there is one, or one is on its way.
    pub(crate) fn raise(&self, cx: &mut App) -> bool {
        match self {
            Self::Idle => false,
            Self::Opening => true,
            Self::Open(window) => tool_window::raise(Some(*window), cx),
        }
    }

    /// Whether the host removed the window of the child, which can still write.
    pub(crate) fn removed(&self, cx: &App) -> bool {
        matches!(self, Self::Open(window) if !cx.windows().contains(window))
    }

    /// The child ended, or the parent ends first: close the child. False when none was open.
    pub(crate) fn ended(&mut self, cx: &mut App) -> bool {
        let Self::Open(window) = std::mem::take(self) else {
            return false;
        };
        tool_window::remove(window, cx);
        true
    }
}

/// The [`Finish`] of a child that opens over the parent's `window`: run `back` on the parent.
/// The problems of the child go where those of `parent`, the end of the parent, go.
pub(crate) fn finish_back<V: 'static>(
    parent: &Finish,
    window: &Window,
    cx: &Context<V>,
    back: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Finish {
    let (this, here, back) = (cx.weak_entity(), window.window_handle(), Rc::new(back));
    parent.for_kept_child(move |_, cx| {
        let (this, back) = (this.clone(), Rc::clone(&back));
        // The finishing window is still borrowed; come back once that ends.
        cx.defer(move |cx| {
            ignore_closed_view(here.update(cx, |_, window, cx| {
                ignore_closed_view(this.update(cx, |this, cx| back(this, window, cx)));
            }));
        });
    })
}
