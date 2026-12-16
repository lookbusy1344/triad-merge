//! The evolog window (spec §7.5.4): a jj change's versions across its evolog, newest first,
//! over the files the change edited since the selected version, as `diff --since COMMIT -r
//! REV` lists them, with a rebase taken out. A file opens in the diff window, one at a time.
//! The top row, the current version, carries jj's `@` when the change is the working copy's,
//! else `current`. After each listing, a background check finds the versions that differ
//! from it in no file; their rows go muted, `(no changes)`. Closing the window, or Escape or
//! Cancel in the versions, ends the run with 0.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ClickEvent, Context, Div, ElementId, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Styled as _, Window,
    div, px,
};
use merge_core::diff::DiffOptions;
use merge_session::jj_native::{ChangeVersion, Evolog};
use merge_session::native::{InterdiffListing, NativeError};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use vcs::CommitId;

use crate::conflict_view::Opened;
use crate::decorations::Fit;
use crate::dir_window;
use crate::load_error::LoadError;
use crate::pick_list::{self, Activate, Leave, SelectNext, SelectPrevious, State};
use crate::strings::Standing;
use crate::tool_window::{self, Note};
use crate::window::{OpenError, Opening, WindowSettings};
use crate::{ExitCode, strings};
use gpui_kit::SharedString;

/// The element ids tests look up.
pub const REFRESH_ID: &str = "evolog-refresh";
pub const NOTE_ID: &str = "evolog-note";
pub const EMPTY_ID: &str = "evolog-empty";
pub const SUMMARY_ID: &str = "evolog-summary";
/// The summary over the files: how many, since which version.
pub const FILES_SUMMARY_ID: &str = "evolog-files-summary";
/// The line in the files' place: none selected, none differ, or why they did not list.
pub const FILES_NOTE_ID: &str = "evolog-files-note";
pub const FILES_ID: &str = "evolog-files";
const LIST_ID: &str = "evolog-list";

/// The id of the row of version `version`, counted from 0, newest first.
#[must_use]
pub fn version_id(version: usize) -> ElementId {
    ElementId::Name(format!("evolog-version-{version}").into())
}

/// The id of the row of file `file`, counted from 0 in the listed order.
#[must_use]
pub fn file_id(file: usize) -> ElementId {
    ElementId::Name(format!("evolog-file-{file}").into())
}

/// The window's size: the versions over the files, beside the diff window, not over it
/// (`docs/STYLE.md` § Window sizes).
const WINDOW_WIDTH: Pixels = px(520.);
const WINDOW_HEIGHT: Pixels = px(720.);

/// What the evolog window opens with: the revision and limit as the command line gave them,
/// the versions listed before it opened, and what its diff windows take.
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

/// The files of one version, as far as they have listed.
enum Files {
    Listing,
    Listed(Box<InterdiffListing>),
    Failed(SharedString),
}

pub struct EvologWindow {
    start: EvologStart,
    close: tool_window::Close,
    fit: Fit,
    /// The versions listed; none before the first list lands.
    evolog: Option<Evolog>,
    listing: bool,
    /// The diff window open on a file.
    open: Option<AnyWindowHandle>,
    /// A file is loading for its diff window.
    loading: bool,
    note: Option<Note>,
    selection: pick_list::Selection,
    /// Each version's files, by commit, from the listing of the versions on.
    files: HashMap<CommitId, Files>,
    file_selection: pick_list::Selection,
    files_focus: FocusHandle,
    unchanged: Unchanged,
}

/// The versions that differ in no file from the current version `against`.
#[derive(Default)]
struct Unchanged {
    against: Option<CommitId>,
    commits: HashSet<CommitId>,
}

/// Open the evolog window on `start`, take over the app's [`crate::Finish`] so each diff
/// window it opens comes back to it, and list the versions. `exit` ends the run.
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
        |this: &mut EvologWindow, _, cx| this.close_requested(cx),
        cx,
        move |focus, cx| {
            let files_focus = cx.focus_handle();
            EvologWindow {
                start,
                close: tool_window::Close::new(exit),
                fit: Fit::default(),
                evolog: None,
                listing: false,
                open: None,
                loading: false,
                note: None,
                selection: pick_list::Selection::new(focus),
                files: HashMap::new(),
                file_selection: pick_list::Selection::new(files_focus.clone()),
                files_focus,
                unchanged: Unchanged::default(),
            }
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
        tool_window::on_finish(view, |view, _, cx| EvologWindow::compared(view, cx), cx);
        view.update(cx, |this, cx| match this.start.listed.take() {
            Some(listed) => this.listed(Ok(listed), cx),
            None => this.refresh(cx),
        });
    })
}

impl EvologWindow {
    /// The versions listed, newest first.
    #[must_use]
    pub fn versions(&self) -> &[ChangeVersion] {
        self.evolog.as_ref().map_or(&[], |evolog| evolog.versions.as_slice())
    }

    /// The files the change edited since the selected version, once they have listed.
    #[must_use]
    pub fn files(&self) -> &[merge_session::dir_diff::ChangedFile] {
        match self.shown_files() {
            Some(Files::Listed(listing)) => &listing.files,
            Some(Files::Listing | Files::Failed(_)) | None => &[],
        }
    }

    /// The diff window open on a file, if any.
    #[must_use]
    pub fn diff_window(&self) -> Option<AnyWindowHandle> {
        self.open
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// Whether `version` differs from the current version in no file, as far as the check
    /// has found.
    #[must_use]
    pub fn unchanged(&self, version: usize) -> bool {
        self.versions().get(version).is_some_and(|v| self.unchanged.commits.contains(&v.commit))
    }

    /// The selected version's commit.
    fn shown(&self) -> Option<&CommitId> {
        self.selection.selected().and_then(|v| self.versions().get(v)).map(|v| &v.commit)
    }

    fn shown_files(&self) -> Option<&Files> {
        self.shown().and_then(|commit| self.files.get(commit))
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
                // A version's files are against the current version, which may have moved.
                self.files.clear();
                self.file_selection.clear();
                self.check_unchanged(cx);
                self.list_files(cx);
            }
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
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
        (against, same): (CommitId, Result<impl Iterator<Item = (CommitId, bool)>, NativeError>),
        cx: &mut Context<Self>,
    ) {
        if self.unchanged.against.as_ref() != Some(&against) {
            return;
        }
        match same {
            Ok(same) => {
                self.unchanged.commits = same.filter_map(|(c, same)| same.then_some(c)).collect();
            }
            // The rows stay as listed; the files below a version still say when none differ.
            Err(error) => tracing::warn!(%error, "the versions could not be compared"),
        }
        cx.notify();
    }

    /// List the selected version's files off the UI thread, unless they have listed or are
    /// listing. They are against the version listed on top, as the rows' marks are, though
    /// the change has moved on since.
    fn list_files(&mut self, cx: &mut Context<Self>) {
        let (Some(since), Some(current)) = (self.shown(), self.versions().first()) else {
            return;
        };
        if self.files.contains_key(since) {
            return;
        }
        let (since, current) = (since.clone(), current.commit.clone());
        self.files.insert(since.clone(), Files::Listing);
        let (cwd, discovery) = (self.start.cwd.clone(), self.start.discovery.clone());
        let listed = cx.background_spawn(async move {
            let listing = merge_session::native::interdiff_of(&cwd, &since, &current, &discovery);
            (since, current, listing)
        });
        tool_window::receive(listed, Self::files_listed, cx);
        cx.notify();
    }

    fn files_listed(
        &mut self,
        (since, current, listing): (CommitId, CommitId, Result<InterdiffListing, NativeError>),
        cx: &mut Context<Self>,
    ) {
        // A new listing of the versions may have moved what this version's files are against.
        if self.versions().first().map(|v| &v.commit) != Some(&current) {
            return;
        }
        let Some(files) = self.files.get_mut(&since) else {
            return;
        };
        *files = match listing {
            Ok(listing) => Files::Listed(Box::new(listing)),
            Err(error) => Files::Failed(crate::error_text::describe(&error).into()),
        };
        cx.notify();
    }

    /// Select version `version` and show its files.
    fn select_version(&mut self, version: usize, cx: &mut Context<Self>) {
        if self.selection.selected() != Some(version) {
            self.file_selection.clear();
        }
        self.selection.select(version);
        self.list_files(cx);
        cx.notify();
    }

    /// Open file `file` of the selected version in the diff window, loaded off the UI
    /// thread. While a diff window is open, bring it forward instead. A file that does not
    /// open does nothing.
    fn open_file(&mut self, file: usize, cx: &mut Context<Self>) {
        if tool_window::raise(self.open, cx) || self.loading {
            return;
        }
        let Some(Files::Listed(listing)) = self.shown_files() else {
            return;
        };
        let Some(listed) = listing.files.get(file).filter(|file| file.opens()).cloned() else {
            return;
        };
        let (root, interdiff) = (listing.root.clone(), listing.interdiff.clone());
        let discovery = self.start.discovery.clone();
        let loaded = cx.background_spawn(async move {
            dir_window::load_interdiff(&listed, &root, &interdiff, &discovery)
        });
        self.loading = true;
        tool_window::receive(loaded, Self::arrived_file, cx);
        cx.notify();
    }

    fn arrived_file(
        &mut self,
        loaded: Result<dir_window::LoadedFile, LoadError>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        if self.end_if_closing(cx) {
            if let Err(error) = &loaded {
                tracing::warn!(%error, "a file failed to load as the window closed");
            }
            return;
        }
        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.note = Some(Note::failed(&error));
                return cx.notify();
            }
        };
        let (diff, base) = (self.start.diff.clone(), self.start.settings.clone());
        self.loading = true;
        let opening = dir_window::open_loaded(loaded, diff, base, self.start.watch, cx);
        tool_window::receive(opening, Self::opened, cx);
        cx.notify();
    }

    /// The diff window opened, or did not. While this window closes, the diff window closes
    /// with it.
    fn opened(
        &mut self,
        opened: Result<(AnyWindowHandle, Opened), OpenError>,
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

    /// The open diff window finished: close it. Both of its sides are versions, which a
    /// diff window cannot change, so nothing lists again.
    fn compared(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.open.take() {
            tool_window::remove(window, cx);
        }
        cx.notify();
    }

    /// Whether the window may close: not while a diff window is open, which comes forward
    /// instead. Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(self.open, self.busy(), ExitCode::Resolved, cx)
    }

    /// A listing of the versions or a file's load runs off the UI thread.
    fn busy(&self) -> bool {
        self.listing || self.loading
    }

    /// End the run when a close waits and no job runs: a loaded file opens no window.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), ExitCode::Resolved, cx)
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let len = self.versions().len();
        self.selection.step(step, len, Some);
        self.file_selection.clear();
        self.list_files(cx);
        cx.notify();
    }

    /// Enter on a version: move to its files, on the first that opens.
    fn enter_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = self.files().iter().position(merge_session::dir_diff::ChangedFile::opens)
        else {
            return;
        };
        self.file_selection.select(first);
        self.file_selection.focus(window, cx);
        cx.notify();
    }

    fn step_file(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let len = self.files().len();
        self.file_selection.step(step, len, Some);
        cx.notify();
    }

    fn open_selected_file(&mut self, _: &Activate, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.file_selection.selected() {
            self.open_file(file, cx);
        }
    }

    /// Escape in the files: back to the versions.
    fn leave_files(&mut self, _: &Leave, window: &mut Window, cx: &mut Context<Self>) {
        self.file_selection.clear();
        self.selection.focus(window, cx);
        cx.notify();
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
            pick_list::row(version_id(v), &row, state, cx).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.select_version(v, cx)),
            )
        })
    }

    fn render_files(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        self.files().iter().enumerate().map(|(ix, file)| {
            let state = State {
                selected: self.file_selection.is_selected(ix),
                disabled: !file.opens(),
                ..State::default()
            };
            pick_list::row(file_id(ix), &strings::dir_file(file), state, cx).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    this.file_selection.select(ix);
                    this.file_selection.focus(window, cx);
                    this.open_file(ix, cx);
                },
            ))
        })
    }

    /// The files' header, once they have listed, and the line in their place.
    fn files_header(&self, cx: &mut Context<Self>) -> (Option<Div>, Option<SharedString>) {
        let summary = match self.shown_files() {
            Some(Files::Listed(listing)) => {
                let since = &listing.interdiff.old_info.commit;
                Some(strings::interdiff_summary(listing.files.len(), since).into())
            }
            Some(Files::Listing | Files::Failed(_)) | None => None,
        };
        let note = match self.shown_files() {
            None => Some(strings::evolog_select_version()),
            Some(Files::Listed(listing)) if listing.files.is_empty() => {
                Some(strings::evolog_no_difference())
            }
            Some(Files::Failed(reason)) => Some(reason.clone()),
            Some(Files::Listed(_) | Files::Listing) => None,
        };
        let header = summary.map(|summary| {
            tool_window::header(FILES_SUMMARY_ID, Some(summary), [] as [Div; 0], cx)
        });
        (header, note)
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
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let listed = self.evolog.is_some() && !self.listing;
        let summary = listed.then(|| strings::history_summary(self.versions().len()).into());
        let empty = (self.versions().is_empty() && listed)
            .then(|| pick_list::note(EMPTY_ID, strings::history_empty(), muted));
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.listing,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let (files_header, files_note) = self.files_header(cx);
        let files_note = files_note.map(|text| pick_list::note(FILES_NOTE_ID, text, muted));
        let files = pick_list::list(FILES_ID, &self.files_focus, self.file_selection.scroll())
            .flex_1()
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                this.step_file(pick_list::next, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                this.step_file(pick_list::previous, cx);
            }))
            .on_action(cx.listener(Self::open_selected_file))
            .on_action(cx.listener(Self::leave_files))
            .children(self.render_files(cx))
            .children(files_note);
        let versions = self
            .selection
            .render_in(LIST_ID, |this: &mut Self, step, _, cx| this.step(step, cx), cx)
            .on_action(cx.listener(|this, _: &Activate, window, cx| this.enter_files(window, cx)))
            .children(self.render_versions(cx))
            .children(empty);
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, title, window, cx, move |_, cx| {
            this.update(cx, EvologWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(SUMMARY_ID, summary, [refresh], cx))
        .children(tool_window::status(NOTE_ID, self.note.as_ref(), cx))
        .child(
            tool_window::body()
                .flex_col()
                .child(div().flex().flex_1().min_h_0().child(versions))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .border_t_1()
                        .border_color(border)
                        .children(files_header)
                        .child(div().flex().flex_1().min_h_0().child(files)),
                ),
        )
    }
}
