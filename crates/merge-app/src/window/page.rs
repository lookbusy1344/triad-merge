//! The merge window as a page of the window that chooses changes across two trees (spec §6.1):
//! it draws one file beside the list of them all. The host saves, closes and steps from file
//! to file, so a page registers none of those commands.

use gpui_kit::{
    AnyElement, AnyView, ClickEvent, Context, ElementId, IntoElement, ParentElement as _,
    SharedString, Window,
};
use merge_core::document::{Command, Kept, MergeDocument, PickScope};
use merge_core::merge3::{LEFT, RIGHT, Source};
use merge_session::edit::Version;
use merge_session::recovery::{Off, Recovery};
use merge_session::session::PendingOutput;
use merge_view::nav::{self, Target};
use merge_view::rows::{PaneError, PaneSet, RowMap};
use merge_view::status::Role;

use crate::decorations::Fit;
use crate::pick_list::{self, State};
use crate::strings;

use super::{MergeWindow, WindowSettings};
use crate::Finish;

/// The versions' roles, by side.
const ROLES: [Role; 2] = [Role::Parent, Role::Change];
const VERSIONS_ID: &str = "page-versions";

/// The id of the row of a whole path's version on `side`, 0 before the change and 1 after it.
#[must_use]
pub fn page_version_id(side: usize) -> ElementId {
    ElementId::Name(format!("page-version-{side}").into())
}

/// A file's selection and its rows, built off the UI thread.
pub(crate) struct PageContent {
    document: MergeDocument,
    rows: RowMap,
    /// How many commands the document took from a restored journal.
    restored: u64,
}

impl PageContent {
    pub(crate) fn new(document: MergeDocument) -> Result<Self, PaneError> {
        let rows = RowMap::new(&document, PaneSet::LeftRight)?;
        Ok(Self { document, rows, restored: 0 })
    }

    /// The content after `restored` commands of a journal, which count as the page's own.
    pub(crate) fn restored(self, restored: u64) -> Self {
        Self { restored, ..self }
    }

    pub(crate) fn document(&self) -> &MergeDocument {
        &self.document
    }
}

/// What the host gives each page.
pub(crate) struct PageFrame {
    /// The list of files, left of the page's panes.
    pub sidebar: AnyView,
    /// The one window's size, which every page keeps.
    pub fit: Fit,
    pub finish: Finish,
    /// The path's two versions, when it has no lines to choose from.
    pub versions: Option<[Version; 2]>,
}

/// What makes a merge window a page.
pub(super) struct Page {
    pub(super) sidebar: AnyView,
    whole: Option<Whole>,
    restored: u64,
    /// Why the host keeps no recovery journal.
    journal_off: Option<Off>,
}

/// A path kept or dropped whole: its versions stand where the panes would.
struct Whole {
    versions: [Version; 2],
    selection: pick_list::Selection,
}

/// Where the caret goes when the host shows a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrive {
    /// Where the user left it.
    Resume,
    /// On the first change, as Next Difference comes from the file before.
    First,
    /// On the last change, as Previous Difference comes from the file after.
    Last,
}

impl MergeWindow {
    pub(crate) fn page(
        content: PageContent,
        settings: &WindowSettings,
        frame: PageFrame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let PageContent { document, rows, restored } = content;
        let mut this =
            Self::new(document, PaneSet::LeftRight, rows, settings, frame.finish, window, cx);
        this.fit = frame.fit;
        let whole = frame.versions.map(|versions| Whole {
            versions,
            selection: pick_list::Selection::new(cx.focus_handle()),
        });
        this.page = Some(Page { sidebar: frame.sidebar, whole, restored, journal_off: None });
        this.session.collect_commands();
        this.refresh(cx);
        this
    }

    /// Whether the window is a page on a path kept or dropped whole.
    pub(super) fn is_whole(&self) -> bool {
        self.whole().is_some()
    }

    fn whole(&self) -> Option<&Whole> {
        self.page.as_ref().and_then(|page| page.whole.as_ref())
    }

    /// Send the editor's last edits to the core, and say how many commands the page has run.
    pub(crate) fn changes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        self.send_edits(window, cx);
        self.session.changes() + self.page.as_ref().map_or(0, |page| page.restored)
    }

    /// The commands run since the last call, for the host's recovery journal.
    pub(crate) fn take_commands(&mut self) -> Vec<Command> {
        self.session.take_commands()
    }

    /// Say in the status bar why the host keeps no journal; nothing for none.
    pub(crate) fn set_journal_off(&mut self, off: Option<Off>, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.page {
            page.journal_off = off;
            cx.notify();
        }
    }

    pub(super) fn journal_off(&self) -> Option<Off> {
        match &self.page {
            Some(page) => page.journal_off,
            None => self.session.recovery().and_then(Recovery::off),
        }
    }

    pub(crate) fn kept_whole(&self) -> Kept {
        self.session.document().kept_whole()
    }

    /// Keep the file's change whole, `side` right, or drop it, `side` left, in one undo step.
    pub(crate) fn take_side(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.take_all(PickScope::All, Source::Side(side), window, cx);
    }

    /// The selection after the page's commands; none without any, when the file is as the host
    /// handed it over.
    pub(crate) fn edited(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PendingOutput> {
        if self.changes(window, cx) == 0 {
            return None;
        }
        match self.session.copy() {
            Ok((pending, _)) => Some(pending),
            // Only an ended session refuses, and the host ends the run, never a page.
            Err(refused) => {
                tracing::error!(?refused, "a page refused its selection");
                None
            }
        }
    }

    /// Refuse changes while the host writes every page, or take them again.
    pub(crate) fn set_held(&mut self, held: bool, cx: &mut Context<Self>) {
        self.session.set_held(held);
        self.lock_result(cx);
        cx.notify();
    }

    /// Show `note` in the status bar until the next change.
    pub(crate) fn show_note(&mut self, note: SharedString, cx: &mut Context<Self>) {
        self.save_note = Some(note);
        cx.notify();
    }

    /// Put the keyboard in the result, or in the list of a whole path's versions.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.whole() {
            Some(whole) => whole.selection.focus(window, cx),
            None => self.result.update(cx, |state, cx| state.focus(window, cx)),
        }
    }

    pub(crate) fn arrive(&mut self, at: Arrive, window: &mut Window, cx: &mut Context<Self>) {
        let find = match at {
            Arrive::Resume => return,
            Arrive::First => nav::first,
            Arrive::Last => nav::last,
        };
        if let Some(region) = find(self.session.document(), Target::Difference) {
            self.jump(region, window, cx);
        }
    }

    /// Choose a whole path's version on `side`, unless the window has lines to choose from.
    pub(super) fn pick_whole(
        &mut self,
        side: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let whole = self.is_whole();
        if whole {
            self.run(Command::PickFile { source: Source::Side(side) }, window, cx);
        }
        whole
    }

    /// The chosen version's side.
    fn chosen(&self) -> usize {
        if self.session.document().file_kept() == Some(false) { LEFT } else { RIGHT }
    }

    /// A whole path's two versions, the chosen one selected; none for a file with lines.
    pub(super) fn render_whole(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let whole = self.whole()?;
        let chosen = self.chosen();
        let labels = self.session.document().labels();
        let rows = whole.versions.iter().zip(ROLES).enumerate().map(|(side, (version, role))| {
            let state = State { selected: side == chosen, ..State::default() };
            let name = labels.side(side).map(|label| label.to_owned().into());
            let row = strings::whole_row(name.unwrap_or_else(|| strings::role(role)), version);
            pick_list::row(page_version_id(side), &row, state, cx).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    this.focus(window, cx);
                    this.pick_whole(side, window, cx);
                },
            ))
        });
        let rows: Vec<_> = rows.collect();
        let list = whole.selection.render_in(
            VERSIONS_ID,
            |this: &mut Self, step, window, cx| {
                let side = step(Some(this.chosen()), ROLES.len()).unwrap_or(RIGHT);
                this.pick_whole(side, window, cx);
            },
            cx,
        );
        Some(list.children(rows).into_any_element())
    }
}
