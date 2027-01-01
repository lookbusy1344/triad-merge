//! The window of a diff editor's path with no lines to choose from (spec §6.1): a binary
//! file, a symbolic link, an empty file added or deleted, or a change of mode or encoding
//! alone. It lists the path's two versions, Parent and Change, and the selected one is what
//! OUTPUT becomes. Enter or Save & Exit writes it and ends the run with 0; Escape, Cancel or
//! the close button leaves OUTPUT alone and ends it with 2.

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::{
    App, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render, SharedString, Window,
};
use merge_config::settings::{Colours, Theme};
use merge_core::merge3::{LEFT, RIGHT};
use merge_session::edit::Target;
use merge_session::io::WriteError;
use merge_view::status::Role;

use crate::closing::problem_of;
use crate::decorations::Fit;
use crate::notice::{self, Notice};
use crate::pick_list::{self, State};
use crate::tool_window::{self, Note};
use crate::window::Opening;
use crate::{ExitCode, Finish, SaveAndExit, strings};

pub const SAVE_ID: &str = "whole-save";
pub const NOTE_ID: &str = "whole-note";
const LIST_ID: &str = "whole-list";

/// The versions' roles, by side.
const ROLES: [Role; 2] = [Role::Parent, Role::Change];

/// The id of the row of the path's version on `side`, 0 before the change and 1 after it.
#[must_use]
pub fn version_id(side: usize) -> ElementId {
    ElementId::Name(format!("whole-version-{side}").into())
}

/// The window's size (`docs/STYLE.md`): the title bar, two rows, and room for an error of two
/// lines.
const WINDOW_WIDTH: Rems = at_base(520.);
const WINDOW_HEIGHT: Rems = at_base(136.);

/// What the window opens with.
pub struct WholeStart {
    /// The path in the repository, else OUTPUT's name.
    pub title: String,
    pub target: Target,
    pub theme: Theme,
    pub colours: Colours,
    /// The base size: the text of the panes.
    pub text: Pixels,
}

pub struct WholeWindow {
    target: Target,
    close: tool_window::Close,
    fit: Fit,
    title: SharedString,
    /// OUTPUT is being written.
    saving: bool,
    /// Why the last save failed.
    notice: Notice,
    selection: pick_list::Selection,
}

/// Open the window on `start`, with the change kept. `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(start: WholeStart, finish: Finish, cx: &mut App) -> Opening<WholeWindow> {
    let WholeStart { title, target, theme, colours, text } = start;
    let title = strings::visible(&strings::shown_path(&title).into_owned().into());
    tool_window::open(
        tool_window::Look {
            theme,
            colours,
            text,
            size: gpui_kit::size(WINDOW_WIDTH.into(), WINDOW_HEIGHT.into()),
            title: Some(title.clone()),
        },
        |this: &mut WholeWindow, _, cx| this.close_requested(cx),
        &finish.clone(),
        cx,
        move |focus, cx| {
            let mut selection = pick_list::Selection::new(focus.clone());
            selection.select(RIGHT);
            WholeWindow {
                target,
                notice: Notice::new(finish.clone(), focus.clone(), cx),
                close: tool_window::Close::new(finish),
                fit: Fit::default(),
                title,
                saving: false,
                selection,
            }
        },
    )
}

impl WholeWindow {
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.notice.text()
    }

    /// Make OUTPUT the selected version, off the UI thread: a file of any size copies.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        let target = self.target.clone();
        let side = if self.selection.is_selected(LEFT) { LEFT } else { RIGHT };
        let finish = self.close.finish();
        let Some(saved) = finish.write_repository(cx, move || target.write_whole(side), problem_of)
        else {
            return;
        };
        tool_window::receive_written(saved, finish, Self::saved, cx);
        cx.notify();
    }

    /// The save landed. A failed one keeps the window open, also when a close waits for it.
    fn saved(&mut self, saved: Result<(), WriteError>, cx: &mut Context<Self>) {
        self.saving = false;
        match saved {
            Ok(()) => {
                self.close.request(None, self.saving, ExitCode::Resolved, cx);
            }
            Err(error) => {
                self.notice.set(Note::failed(&error));
                let _ = self.close.withdraw();
            }
        }
        cx.notify();
    }

    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(None, self.saving, ExitCode::Cancelled, cx)
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        self.selection.step(step, ROLES.len(), Some);
        cx.notify();
    }

    fn render_versions(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        self.target.versions().iter().zip(ROLES).enumerate().map(|(side, (version, role))| {
            let state = State { selected: self.selection.is_selected(side), ..State::default() };
            let row = strings::whole_row(strings::role(role), version);
            pick_list::row(version_id(side), &row, state, cx).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.selection.select(side);
                    cx.notify();
                },
            ))
        })
    }
}

impl Render for WholeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let save =
            tool_window::write_button(SAVE_ID, strings::menu::save_and_exit(), self.saving, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save(cx)));
        let this = cx.entity().downgrade();
        let bar = tool_window::Bar {
            title: self.title.clone(),
            summary: None,
            note: None,
            buttons: [save],
        };
        let frame = tool_window::frame(&self.fit, bar, window, cx, move |_, cx| {
            this.update(cx, WholeWindow::close_requested).unwrap_or(true)
        })
        .children(tool_window::status(NOTE_ID, self.notice.line(), cx))
        .child(
            // Inside the frame, which closes on Save & Exit: this window has a choice to save.
            tool_window::body()
                .on_action(cx.listener(|this, _: &SaveAndExit, _, cx| this.save(cx)))
                .child(
                    self.selection
                        .render(LIST_ID, Self::step, Self::save, cx)
                        .children(self.render_versions(cx)),
                ),
        );
        notice::over(
            frame,
            |this: &mut Self| &mut this.notice.cards,
            &self.notice.cards,
            window,
            cx,
        )
    }
}
