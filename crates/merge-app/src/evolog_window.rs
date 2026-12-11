//! The evolog window (spec §7.5.4): a jj change's versions across its evolog, newest first.
//! A version opens `diff --since COMMIT -r REV` in the directory window: the files the change
//! edited since that version, with a rebase taken out. A version that differs in nothing
//! opens no window and says so. The top row, the current version, carries jj's `@` when the
//! change is the working copy's, else `current`. After each listing, a background check
//! finds the versions that differ from it in no file; their rows go muted, `(no changes)`. One directory window at a time. Closing the evolog window,
//! or Escape or Cancel, ends the run with 0.

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ClickEvent, Context, ElementId, Entity, IntoElement,
    ParentElement as _, Pixels, Render, Window, px,
};
use merge_core::diff::DiffOptions;
use merge_session::jj_native::Evolog;
use merge_session::native::{InterdiffListing, NativeError};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;

use crate::decorations::Fit;
use crate::dir_window::{self, DirStart, DirWindow, Source};
use crate::pick_list::{self, State};
use crate::strings::Standing;
use crate::tool_window::{self, Note};
use crate::window::{OpenError, Opening, WindowSettings};
use crate::{ExitCode, ignore_closed_view, strings};
use gpui_kit::SharedString;

/// The element ids tests look up.
pub const REFRESH_ID: &str = "evolog-refresh";
pub const NOTE_ID: &str = "evolog-note";
pub const EMPTY_ID: &str = "evolog-empty";
pub const SUMMARY_ID: &str = "evolog-summary";
const LIST_ID: &str = "evolog-list";

/// The id of the row of version `version`, counted from 0, newest first.
#[must_use]
pub fn version_id(version: usize) -> ElementId {
    ElementId::Name(format!("evolog-version-{version}").into())
}

/// The window's size: a list beside the directory window, not over it.
const WINDOW_WIDTH: Pixels = px(520.);
const WINDOW_HEIGHT: Pixels = px(560.);

/// What the evolog window opens with: the revision and limit as the command line gave them,
/// the versions listed before it opened, and what its directory windows take.
pub struct EvologStart {
    pub cwd: PathBuf,
    /// The commit whose change to list; none for `@`.
    pub rev: Option<String>,
    pub limit: Option<usize>,
    /// The versions listed before the window opened, shown first; none to list them.
    pub listed: Option<Evolog>,
    /// The comparison options each diff window takes.
    pub diff: DiffOptions,
    pub settings: WindowSettings,
    pub discovery: Discovery,
    /// The diff windows watch their files on disk; tests turn it off.
    pub watch: bool,
}

pub struct EvologWindow {
    start: EvologStart,
    close: tool_window::Close,
    fit: Fit,
    /// The versions listed; none before the first list lands.
    evolog: Option<Evolog>,
    listing: bool,
    /// The directory window open on a version.
    open: Option<AnyWindowHandle>,
    /// A version's files are being listed.
    loading: bool,
    note: Option<Note>,
    selection: pick_list::Selection,
    unchanged: Unchanged,
}

/// The versions that differ in no file from the current version `against`.
#[derive(Default)]
struct Unchanged {
    against: Option<vcs::CommitId>,
    commits: HashSet<vcs::CommitId>,
}

/// Open the evolog window on `start` and list the versions. `exit` ends the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: EvologStart,
    exit: impl Fn(ExitCode, &mut App) + 'static,
    cx: &mut App,
) -> Opening<EvologWindow> {
    let opening = tool_window::open(
        start.settings.theme,
        start.settings.colours,
        gpui_kit::size(WINDOW_WIDTH, WINDOW_HEIGHT),
        None,
        EvologWindow::close_requested,
        cx,
        move |focus, _| EvologWindow {
            start,
            close: tool_window::Close::new(exit),
            fit: Fit::default(),
            evolog: None,
            listing: false,
            open: None,
            loading: false,
            note: None,
            selection: pick_list::Selection::new(focus),
            unchanged: Unchanged::default(),
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
        view.update(cx, |this, cx| match this.start.listed.take() {
            Some(listed) => this.listed(Ok(listed), cx),
            None => this.refresh(cx),
        });
    })
}

impl EvologWindow {
    /// The versions listed, newest first.
    #[must_use]
    pub fn versions(&self) -> &[merge_session::jj_native::ChangeVersion] {
        self.evolog.as_ref().map_or(&[], |evolog| evolog.versions.as_slice())
    }

    /// The directory window open on a version, if any.
    #[must_use]
    pub fn dir_window(&self) -> Option<AnyWindowHandle> {
        self.open
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// List the versions again, off the UI thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.listing {
            return;
        }
        self.listing = true;
        let EvologStart { cwd, rev, limit, discovery, .. } = &self.start;
        let (cwd, rev, limit, discovery) = (cwd.clone(), rev.clone(), *limit, discovery.clone());
        let listed = cx.background_spawn(async move {
            merge_session::jj_native::evolog(&cwd, rev.as_deref(), limit, &discovery)
        });
        tool_window::receive(listed, Self::listed, cx);
        cx.notify();
    }

    fn listed(&mut self, listed: Result<Evolog, ResolveError>, cx: &mut Context<Self>) {
        self.listing = false;
        if self.end_if_closing(cx) {
            if let Err(error) = &listed {
                tracing::warn!(%error, "listing failed as the window closed; the run ends anyway");
            }
            return;
        }
        match listed {
            Ok(evolog) => {
                let len = evolog.versions.len();
                self.selection.keep_within(len);
                self.evolog = Some(evolog);
                self.check_unchanged(cx);
            }
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Whether `version` differs from the current version in no file, as far as the check
    /// has found.
    #[must_use]
    pub fn unchanged(&self, version: usize) -> bool {
        self.versions().get(version).is_some_and(|v| self.unchanged.commits.contains(&v.commit))
    }

    /// Find the versions that differ in no file from the current one, off the UI thread,
    /// unless the current version is the one last checked against.
    fn check_unchanged(&mut self, cx: &mut Context<Self>) {
        let Some((current, earlier)) = self.versions().split_first() else {
            return;
        };
        if self.unchanged.against.as_ref() == Some(&current.commit) {
            return;
        }
        let current = current.commit.clone();
        let earlier: Vec<_> = earlier.iter().map(|v| v.commit.clone()).collect();
        self.unchanged = Unchanged { against: Some(current.clone()), commits: HashSet::new() };
        let (cwd, discovery) = (self.start.cwd.clone(), self.start.discovery.clone());
        let checked = cx.background_spawn(async move {
            let same = merge_session::native::unchanged_since(&cwd, &earlier, &current, &discovery);
            (current, same.map(|same| earlier.into_iter().zip(same)))
        });
        tool_window::receive(checked, Self::checked, cx);
    }

    fn checked(
        &mut self,
        (against, same): (
            vcs::CommitId,
            Result<impl Iterator<Item = (vcs::CommitId, bool)>, NativeError>,
        ),
        cx: &mut Context<Self>,
    ) {
        if self.unchanged.against.as_ref() != Some(&against) {
            return;
        }
        match same {
            Ok(same) => {
                self.unchanged.commits = same.filter_map(|(c, same)| same.then_some(c)).collect();
            }
            // The rows stay as listed; Enter on one still says when it differs in nothing.
            Err(error) => tracing::warn!(%error, "the versions could not be compared"),
        }
        cx.notify();
    }

    /// List the files version `version` differs in, off the UI thread, then open them in the
    /// directory window. While a directory window is open, bring it forward instead.
    fn open_version(&mut self, version: usize, cx: &mut Context<Self>) {
        if tool_window::raise(self.open, cx) {
            return;
        }
        let Some(since) = self.versions().get(version).map(|v| v.commit.as_str().to_owned()) else {
            return;
        };
        if self.loading {
            return;
        }
        self.loading = true;
        let EvologStart { cwd, rev, discovery, .. } = &self.start;
        let (cwd, rev, discovery) = (cwd.clone(), rev.clone(), discovery.clone());
        let loaded = cx.background_spawn(async move {
            merge_session::native::interdiff(&cwd, &since, rev.as_deref(), &discovery)
                .map(|listing| (since, listing))
        });
        tool_window::receive(loaded, Self::arrived, cx);
        cx.notify();
    }

    fn arrived(
        &mut self,
        loaded: Result<(String, InterdiffListing), NativeError>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        if self.end_if_closing(cx) {
            if let Err(error) = &loaded {
                tracing::warn!(%error, "a version failed to list as the window closed");
            }
            return;
        }
        let (since, listing) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.note = Some(Note::failed(&error));
                return cx.notify();
            }
        };
        if listing.files.is_empty() {
            self.note = Some(Note::Outcome(strings::evolog_no_difference()));
            return cx.notify();
        }
        let title = dir_window::interdiff_title(&listing.interdiff);
        let start = DirStart {
            cwd: self.start.cwd.clone(),
            source: Source::Interdiff { since, rev: self.start.rev.clone() },
            discovery: self.start.discovery.clone(),
            title: Some(title),
            diff: self.start.diff.clone(),
            listed: Some(listing),
            settings: self.start.settings.clone(),
            watch: self.start.watch,
        };
        let this = cx.entity().downgrade();
        let closed = move |_: ExitCode, cx: &mut App| {
            ignore_closed_view(this.update(cx, EvologWindow::dir_closed));
        };
        self.loading = true;
        let opening = dir_window::start(start, closed, cx);
        tool_window::receive(opening, Self::opened, cx);
        cx.notify();
    }

    /// The directory window opened, or did not. While this window closes, the directory
    /// window closes with it.
    fn opened(
        &mut self,
        opened: Result<(AnyWindowHandle, Entity<DirWindow>), OpenError>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        let Some(opened) = self.close.settle_child(opened, self.busy(), ExitCode::Resolved, cx)
        else {
            return;
        };
        match opened {
            Ok((window, _)) => {
                self.open = Some(window);
                self.note = None;
            }
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// The directory window closed.
    fn dir_closed(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    /// Whether the window may close: not while a directory window is open, which comes
    /// forward instead. Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(self.open, self.busy(), ExitCode::Resolved, cx)
    }

    /// A listing or a load runs off the UI thread.
    fn busy(&self) -> bool {
        self.listing || self.loading
    }

    /// End the run when a close waits and no job runs: a listed version opens no window.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), ExitCode::Resolved, cx)
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let len = self.versions().len();
        self.selection.step(step, len, Some);
        cx.notify();
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        if let Some(version) = self.selection.selected() {
            self.open_version(version, cx);
        }
    }

    fn render_versions(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        let working_copy = self.evolog.as_ref().is_some_and(|evolog| evolog.working_copy);
        self.versions().iter().enumerate().map(move |(v, version)| {
            let state = State { selected: self.selection.is_selected(v), ..State::default() };
            let standing = if v == 0 {
                Standing::Current { working_copy }
            } else if self.unchanged(v) {
                Standing::Unchanged
            } else {
                Standing::Other
            };
            let row = strings::evolog_version(version, standing);
            pick_list::row(version_id(v), &row, state, cx).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.selection.select(v);
                    this.open_version(v, cx);
                },
            ))
        })
    }
}

impl Render for EvologWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The title names the change, which the first listing gives.
        let title: SharedString =
            self.evolog.as_ref().map_or_else(SharedString::default, |evolog| {
                strings::evolog_title(&evolog.short_change_id).into()
            });
        if !title.is_empty() {
            window.set_window_title(&title);
        }
        let muted = cx.theme().muted_foreground;
        let listed = self.evolog.is_some() && !self.listing;
        let summary = listed.then(|| strings::history_summary(self.versions().len()).into());
        let empty = (self.versions().is_empty() && listed)
            .then(|| pick_list::note(EMPTY_ID, strings::history_empty(), muted));
        let refresh = tool_window::refresh_button(REFRESH_ID, self.listing, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)));
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, title, window, cx, move |_, cx| {
            this.update(cx, EvologWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(SUMMARY_ID, summary, [refresh], cx))
        .children(tool_window::status(NOTE_ID, self.note.as_ref(), cx))
        .child(
            tool_window::body().child(
                self.selection
                    .render(LIST_ID, Self::step, Self::activate, cx)
                    .children(self.render_versions(cx))
                    .children(empty),
            ),
        )
    }
}
