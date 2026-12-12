//! A window one window opens over itself and waits on: the diff window's merge window
//! (Resolve, spec §6.1).
//!
//! While the child is open, it holds the app's [`Finish`], so its end comes back to the
//! parent, which then gives the outer [`Finish`] back and closes the child.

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
    Open {
        window: AnyWindowHandle,
        /// What finishes the parent, put back once the child ends.
        outer: Option<Finish>,
    },
}

impl Child {
    /// Bring the child forward; true while there is one, or one is on its way.
    pub(crate) fn raise(&self, cx: &mut App) -> bool {
        match self {
            Self::Idle => false,
            Self::Opening => true,
            Self::Open { window, .. } => tool_window::raise(Some(*window), cx),
        }
    }

    /// The child opened as `child`, over the parent's `window`: take over the app's
    /// [`Finish`], so that the child's end runs `back` on the parent.
    pub(crate) fn opened<V: 'static>(
        &mut self,
        child: AnyWindowHandle,
        window: &Window,
        cx: &mut Context<V>,
        back: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) {
        let outer = cx.try_global::<Finish>().cloned();
        *self = Self::Open { window: child, outer };
        let (this, here, back) = (cx.weak_entity(), window.window_handle(), Rc::new(back));
        cx.set_global(Finish::new(move |_, cx| {
            let (this, back) = (this.clone(), Rc::clone(&back));
            // The finishing window is still borrowed; come back once that ends.
            cx.defer(move |cx| {
                ignore_closed_view(here.update(cx, |_, window, cx| {
                    ignore_closed_view(this.update(cx, |this, cx| back(this, window, cx)));
                }));
            });
        }));
    }

    /// The child ended, or the parent ends first: give the app's [`Finish`] back and close
    /// the child. False when none was open.
    pub(crate) fn ended(&mut self, cx: &mut App) -> bool {
        let Self::Open { window, outer } = std::mem::take(self) else {
            return false;
        };
        if let Some(outer) = outer {
            cx.set_global(outer);
        }
        tool_window::remove(window, cx);
        true
    }
}
