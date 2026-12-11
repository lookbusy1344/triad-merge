//! The history window (spec §7.5.2): a file's versions in the working-copy commit across
//! jj's operation log, newest first. A version opens in the diff window as
//! `diff PATH --op OP` opens it: the version on the left, the working-copy file on the
//! right, where lines copied back save. One diff window at a time; closing it lists the
//! versions again. Closing the history window, or Escape or Cancel, ends the run with 0.

use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ClickEvent, Context, ElementId, Entity, IntoElement,
    ParentElement as _, Pixels, Render, Window, px,
};
use merge_session::jj_native::{FileHistory, FileVersion};
use merge_session::repository::Discovery;
use merge_session::repository::{Handoff, RunRepository};
use merge_session::resolve::ResolveError;
use vcs::RepoKind;

use crate::decorations::Fit;
use crate::diff_window::{self, DiffFile, DiffLookup, DiffSettings, DiffWindow};
use crate::load_error::LoadError;
use crate::pick_list::{self, State};
use crate::tool_window::{self, Note};
use crate::window::{OpenError, Opening, WindowSettings};
use crate::{ExitCode, ignore_closed_view, strings};
use gpui_kit::SharedString;

/// The element ids tests look up.
pub const REFRESH_ID: &str = "history-refresh";
pub const NOTE_ID: &str = "history-note";
pub const EMPTY_ID: &str = "history-empty";
pub const SUMMARY_ID: &str = "history-summary";
const LIST_ID: &str = "history-list";

/// The id of the button that opens version `version`, counted from 0, newest first.
#[must_use]
pub fn version_id(version: usize) -> ElementId {
    ElementId::Name(format!("history-version-{version}").into())
}

/// The window's size: a list beside the diff window, not over it.
const WINDOW_WIDTH: Pixels = px(520.);
const WINDOW_HEIGHT: Pixels = px(560.);

/// What the history window opens with: the file, as the command line gave it, the limit,
/// the settings its diff windows take, and the user's jj config.
pub struct HistoryStart {
    pub cwd: PathBuf,
    pub path: PathBuf,
    pub limit: Option<usize>,
    /// The versions listed before the window opened, shown first; none to list them.
    pub listed: Option<FileHistory>,
    pub settings: WindowSettings,
    pub discovery: Discovery,
    /// The diff windows watch their files on disk; tests turn it off.
    pub watch: bool,
}

/// A diff window's sides and the repository its line origins read, loaded off the UI
/// thread.
struct Loaded {
    left: DiffFile,
    right: DiffFile,
    /// The working-copy file's absolute path.
    file: PathBuf,
    commit: String,
    repo: RunRepository,
}

pub struct HistoryWindow {
    start: HistoryStart,
    close: tool_window::Close,
    fit: Fit,
    title: SharedString,
    /// The file's absolute path; none before the first list lands.
    file: Option<PathBuf>,
    versions: Vec<FileVersion>,
    /// The list is loading.
    listing: bool,
    /// The diff window open on a version.
    open: Option<AnyWindowHandle>,
    /// A version is loading for its diff window.
    loading: bool,
    /// The last error.
    note: Option<Note>,
    selection: pick_list::Selection,
}

/// Open the history window on `start`, take over the app's [`crate::Finish`] so each diff window it
/// opens comes back to it, and list the versions. `exit` ends the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: HistoryStart,
    exit: impl Fn(ExitCode, &mut App) + 'static,
    cx: &mut App,
) -> Opening<HistoryWindow> {
    let title = SharedString::from(strings::history_title(&start.path.to_string_lossy()));
    let opening = tool_window::open(
        start.settings.theme,
        start.settings.colours,
        gpui_kit::size(WINDOW_WIDTH, WINDOW_HEIGHT),
        Some(title.clone()),
        HistoryWindow::close_requested,
        cx,
        move |focus, _| HistoryWindow {
            start,
            close: tool_window::Close::new(exit),
            fit: Fit::default(),
            title,
            file: None,
            versions: Vec::new(),
            listing: false,
            open: None,
            loading: false,
            note: None,
            selection: pick_list::Selection::new(focus),
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
        tool_window::on_finish(view, |view, _, cx| HistoryWindow::compared(view, cx), cx);
        view.update(cx, |this, cx| match this.start.listed.take() {
            Some(listed) => this.listed(Ok(listed), cx),
            None => this.refresh(cx),
        });
    })
}

impl HistoryWindow {
    /// The versions listed, newest first.
    #[must_use]
    pub fn versions(&self) -> &[FileVersion] {
        &self.versions
    }

    /// The diff window open on a version, if any.
    #[must_use]
    pub fn diff_window(&self) -> Option<AnyWindowHandle> {
        self.open
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// List the versions again, off the UI thread. The listing snapshots the working copy,
    /// so a save shows as a new version.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.listing {
            return;
        }
        self.listing = true;
        let HistoryStart { cwd, path, limit, discovery, .. } = &self.start;
        let (cwd, path, limit, discovery) = (cwd.clone(), path.clone(), *limit, discovery.clone());
        let listed = cx.background_spawn(async move {
            merge_session::jj_native::file_history(&cwd, &path, limit, &discovery)
        });
        tool_window::receive(listed, Self::listed, cx);
        cx.notify();
    }

    fn listed(&mut self, listed: Result<FileHistory, ResolveError>, cx: &mut Context<Self>) {
        self.listing = false;
        if self.end_if_closing(cx) {
            if let Err(error) = &listed {
                tracing::warn!(%error, "listing failed as the window closed; the run ends anyway");
            }
            return;
        }
        match listed {
            Ok(FileHistory { root, path, versions }) => {
                self.file = Some(root.join(path).into_std_path_buf());
                self.versions = versions;
                let len = self.versions.len();
                self.selection.keep_within(len);
            }
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Open version `version` in the diff window, loaded off the UI thread. While a diff
    /// window is open, bring it forward instead.
    fn open_version(&mut self, version: usize, cx: &mut Context<Self>) {
        if tool_window::raise(self.open, cx) {
            return;
        }
        let (Some(file), Some(listed)) = (self.file.clone(), self.versions.get(version)) else {
            return;
        };
        if self.loading {
            return;
        }
        self.loading = true;
        let (op, discovery) = (listed.operation.clone(), self.start.discovery.clone());
        let dir = self.start.cwd.clone();
        let loaded = cx.background_spawn(async move {
            let mut repo = discovery.find([dir.as_path()]);
            let (native, commit) = merge_session::native::load_at_operation(&mut repo, &file, &op)?;
            let (left, right) = crate::run::native_sides(native, repo.discovery().limit())?;
            let commit = commit.as_str().to_owned();
            Ok::<_, LoadError>(Loaded { left, right, file, commit, repo })
        });
        tool_window::receive(loaded, Self::arrived, cx);
        cx.notify();
    }

    fn arrived(&mut self, loaded: Result<Loaded, LoadError>, cx: &mut Context<Self>) {
        self.loading = false;
        if self.end_if_closing(cx) {
            if let Err(error) = &loaded {
                tracing::warn!(%error, "a version failed to load as the window closed");
            }
            return;
        }
        let Loaded { left, right, file, commit, repo } = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.note = Some(Note::failed(&error));
                return cx.notify();
            }
        };
        let origins =
            DiffLookup::Native { path: file, rev: Some(commit), repo: Handoff::new(repo) };
        let base = self.start.settings.clone();
        let options = base.diff_options.clone();
        let settings = DiffSettings {
            watch: self.start.watch,
            ..crate::run::diff_settings(None, options, base, Some(origins), Some(RepoKind::Jj))
        };
        self.loading = true;
        let opening = diff_window::open(left, right, settings, cx);
        tool_window::receive(opening, Self::opened, cx);
        cx.notify();
    }

    /// The diff window opened, or did not. While this window closes, the diff window closes
    /// with it.
    fn opened(
        &mut self,
        opened: Result<(AnyWindowHandle, Entity<DiffWindow>), OpenError>,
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

    /// The open diff window finished: close it and list the versions again.
    fn compared(&mut self, cx: &mut Context<Self>) {
        let Some(window) = self.open.take() else {
            return;
        };
        // A window already closing has nothing left to close.
        ignore_closed_view(window.update(cx, |_, window, _| window.remove_window()));
        self.refresh(cx);
    }

    /// Whether the window may close: not while a diff window is open, which comes forward
    /// instead. Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(self.open, self.busy(), ExitCode::Resolved, cx)
    }

    /// A listing or a load runs off the UI thread.
    fn busy(&self) -> bool {
        self.listing || self.loading
    }

    /// End the run when a close waits and no job runs: a loaded version opens no window.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), ExitCode::Resolved, cx)
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let len = self.versions.len();
        self.selection.step(step, len, Some);
        cx.notify();
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        if let Some(version) = self.selection.selected() {
            self.open_version(version, cx);
        }
    }

    fn render_versions(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        self.versions.iter().enumerate().map(|(v, version)| {
            let state = State { selected: self.selection.is_selected(v), ..State::default() };
            pick_list::row(version_id(v), &strings::history_version(version), state, cx).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selection.select(v);
                    this.open_version(v, cx);
                }),
            )
        })
    }
}

impl Render for HistoryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let listed = self.file.is_some() && !self.listing;
        let summary = listed.then(|| strings::history_summary(self.versions.len()).into());
        let empty = (self.versions.is_empty() && listed)
            .then(|| pick_list::note(EMPTY_ID, strings::history_empty(), muted));
        let refresh = tool_window::refresh_button(REFRESH_ID, self.listing, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)));
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, self.title.clone(), window, cx, move |_, cx| {
            this.update(cx, HistoryWindow::close_requested).unwrap_or(true)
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
