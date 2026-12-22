//! The stack window (spec §7.5.1): the conflicted jj commits a revset names, children first,
//! each with its conflicted paths. A path opens in the merge window as `resolve -r` opens it;
//! one merge window at a time. A save refreshes the list. Preview shows what saving the open
//! merge window's result would do to each descendant's conflicts, and writes nothing.
//! Closing the stack window, or Escape or Cancel, ends the run: 0 when no conflicted commit
//! is left, else 1.

use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, ClickEvent, Context, ElementId, Entity,
    FocusHandle, IntoElement, ParentElement as _, Pixels, Render, SharedString, WeakEntity, Window,
    px,
};
use merge_core::document::MergeOptions;
use merge_session::jj_native::{Origin, Rewrite, StackCommit, Stacked};
use merge_session::repository::Discovery;
use merge_session::repository::RunRepository;
use merge_session::resolve::{Opened, ResolveError};
use vcs::IdKind;

use crate::decorations::Fit;
use crate::load_error::LoadError;
use crate::pick_list::{self, State};
use crate::tool_window::{self, Note};
use crate::window::{MergeWindow, OpenError, Opening, WindowSettings};
use crate::{ExitCode, ignore_closed_view, strings};

/// The element ids tests look up.
pub const PREVIEW_ID: &str = "stack-preview";
pub const REFRESH_ID: &str = "stack-refresh";
pub const NOTE_ID: &str = "stack-note";
pub const EFFECTS_ID: &str = "stack-effects";
pub const EMPTY_ID: &str = "stack-empty";
pub const SUMMARY_ID: &str = "stack-summary";
const LIST_ID: &str = "stack-list";

/// The id of commit `commit`'s heading, counted from 0.
#[must_use]
pub fn commit_id(commit: usize) -> ElementId {
    ElementId::Name(format!("stack-commit-{commit}").into())
}

/// The id of the button that opens path `path` of commit `commit`, both counted from 0.
#[must_use]
pub fn path_id(commit: usize, path: usize) -> ElementId {
    ElementId::Name(format!("stack-path-{commit}-{path}").into())
}

/// The window's size: a list beside the merge window, not over it.
const WINDOW_WIDTH: Pixels = px(420.);
const WINDOW_HEIGHT: Pixels = px(560.);

/// What the stack window opens with: the revset, the merge options its merge windows take,
/// the settings they open with, and the user's jj config.
pub struct StackStart {
    pub cwd: PathBuf,
    pub revset: Option<String>,
    pub options: MergeOptions,
    /// The commits listed before the window opened, shown first; none to list them.
    pub listed: Option<Stacked>,
    pub settings: WindowSettings,
    pub discovery: Discovery,
}

/// The merge window open on one of the list's paths.
struct OpenMerge {
    window: AnyWindowHandle,
    view: WeakEntity<MergeWindow>,
    /// The commit's change ID and the path, for the note after it closes.
    change: String,
    path: String,
}

/// The preview of the open merge window's save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preview {
    Running,
    /// The save's report.
    Done(Box<Rewrite>),
    Failed(String),
}

pub struct StackWindow {
    start: StackStart,
    close: tool_window::Close,
    fit: Fit,
    /// The repository's root, which the listed paths are relative to; none before the first
    /// list lands.
    root: Option<PathBuf>,
    commits: Vec<StackCommit>,
    /// The list is loading.
    listing: bool,
    open: Option<OpenMerge>,
    /// A path is loading for its merge window.
    loading: bool,
    preview: Option<Preview>,
    /// What happened last: a save, or an error.
    note: Option<Note>,
    /// The selected path, counted across commits.
    selection: pick_list::Selection,
}

/// Open the stack window on `start`, take over the app's [`crate::Finish`] so each merge window it
/// opens comes back to it, and list the commits. `exit` ends the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: StackStart,
    exit: impl Fn(ExitCode, &mut App) + 'static,
    cx: &mut App,
) -> Opening<StackWindow> {
    let title = strings::stack_title();
    let opening = tool_window::open(
        start.settings.theme,
        start.settings.colours,
        gpui_kit::size(WINDOW_WIDTH, WINDOW_HEIGHT),
        Some(title),
        |this: &mut StackWindow, _, cx| this.close_requested(cx),
        cx,
        move |focus, _| StackWindow::new(start, tool_window::Close::new(exit), focus),
    );
    crate::window::then_update(opening, cx, begin)
}

/// Take over the app's [`crate::Finish`] for `view`, and list the commits.
fn begin(view: &Entity<StackWindow>, cx: &mut App) {
    tool_window::on_finish(view, StackWindow::merged, cx);
    view.update(cx, |this, cx| match this.start.listed.take() {
        Some(listed) => this.listed(Ok(listed), cx),
        None => this.refresh(cx),
    });
}

/// Make the stack window on `start` the root of `window`, in place of the view there, and
/// list the commits. `close` ends the run.
pub(crate) fn take_window(
    start: StackStart,
    close: tool_window::Close,
    window: &mut Window,
    cx: &mut App,
) {
    let focus = cx.focus_handle();
    let view = cx.new(|_| StackWindow::new(start, close, focus.clone()));
    window.set_window_title(&strings::stack_title());
    crate::conflict_view::swap(&view, window, cx);
    let weak = view.downgrade();
    window.on_window_should_close(cx, move |_, cx| {
        weak.update(cx, StackWindow::close_requested).unwrap_or(true)
    });
    focus.focus(window, cx);
    begin(&view, cx);
}

impl StackWindow {
    fn new(start: StackStart, close: tool_window::Close, focus: FocusHandle) -> Self {
        Self {
            start,
            close,
            fit: Fit::default(),
            root: None,
            commits: Vec::new(),
            listing: false,
            open: None,
            loading: false,
            preview: None,
            note: None,
            selection: pick_list::Selection::new(focus),
        }
    }

    /// The commits listed, children first.
    #[must_use]
    pub fn commits(&self) -> &[StackCommit] {
        &self.commits
    }

    /// The merge window open on a listed path, if any.
    #[must_use]
    pub fn merge_window(&self) -> Option<AnyWindowHandle> {
        self.open.as_ref().map(|open| open.window)
    }

    #[must_use]
    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// The code the run ends with now: 0 when the list has no conflicted commit, else 1. A
    /// list that never loaded tells of no conflict that is gone, so it is 1 too.
    fn code(&self) -> ExitCode {
        if self.root.is_some() && self.commits.is_empty() {
            ExitCode::Resolved
        } else {
            ExitCode::Conflicts
        }
    }

    /// List the commits again, off the UI thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.listing {
            return;
        }
        self.listing = true;
        let (cwd, revset, discovery) =
            (self.start.cwd.clone(), self.start.revset.clone(), self.start.discovery.clone());
        let listed = cx.background_spawn(async move {
            merge_session::jj_native::stacked(&cwd, revset.as_deref(), &discovery)
        });
        tool_window::receive(listed, Self::listed, cx);
        cx.notify();
    }

    fn listed(&mut self, listed: Result<Stacked, ResolveError>, cx: &mut Context<Self>) {
        self.listing = false;
        match listed {
            Ok(Stacked { root, commits }) => {
                self.root = Some(root.into_std_path_buf());
                self.commits = commits;
                let len = self.path_count();
                self.selection.keep_within(len);
            }
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        if self.end_if_closing(cx) {
            if let Some(note) = self.note.as_ref().map(Note::text) {
                tracing::warn!(note, "the window closed with this note unseen");
            }
            return;
        }
        cx.notify();
    }

    /// Open path `path` of commit `commit` in the merge window, loaded off the UI thread. While
    /// a merge window is open, bring it forward instead.
    fn open_path(&mut self, commit: usize, path: usize, cx: &mut Context<Self>) {
        if tool_window::raise(self.open.as_ref().map(|child| child.window), cx) {
            return;
        }
        let (Some(root), Some(listed)) = (self.root.clone(), self.commits.get(commit)) else {
            return;
        };
        let Some(conflict) = listed.paths.get(path) else {
            return;
        };
        if self.loading {
            return;
        }
        self.loading = true;
        let rev = listed.id.as_str().to_owned();
        let change = listed.change.id(IdKind::Change).to_owned();
        let path = conflict.path.to_string();
        let notice = self.inherited_notice(&conflict.origin, &path, &change);
        let (options, discovery) = (self.start.options.clone(), self.start.discovery.clone());
        let load_path = PathBuf::from(&path);
        let loaded = cx.background_spawn(async move {
            let loaded =
                merge_session::resolve::load_at_commit(&root, &rev, &load_path, &discovery)?;
            let opened = loaded.open(options)?;
            let repo = discovery.find([root.as_path()]);
            Ok::<_, LoadError>((opened, repo, root))
        });
        tool_window::receive(
            loaded,
            move |this, loaded, cx| this.arrived(loaded, change, path, notice, cx),
            cx,
        );
        self.preview = None;
        cx.notify();
    }

    fn arrived(
        &mut self,
        loaded: Result<(Opened, RunRepository, PathBuf), LoadError>,
        change: String,
        path: String,
        notice: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        if self.end_if_closing(cx) {
            if let Err(error) = &loaded {
                tracing::warn!(%error, "a path failed to load as the window closed");
            }
            return;
        }
        let (opened, repo, root) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.note = Some(Note::failed(&error));
                return cx.notify();
            }
        };
        let (doc, settings) =
            crate::resolve_queue::window_settings(opened, &root, repo, self.start.settings.clone());
        let settings = WindowSettings { notice: notice.map(SharedString::from), ..settings };
        self.loading = true;
        let opening = crate::window::open(doc, settings, cx);
        tool_window::receive(
            opening,
            move |this, opened, cx| this.opened(opened, change, path, cx),
            cx,
        );
        cx.notify();
    }

    /// The merge window opened, or did not. While the stack window closes, the merge window
    /// closes with it.
    fn opened(
        &mut self,
        opened: Result<(AnyWindowHandle, Entity<MergeWindow>), OpenError>,
        change: String,
        path: String,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        let Some(opened) = self.close.settle_child(opened, self.busy(), self.code(), cx) else {
            return;
        };
        match opened {
            Ok((window, view)) => {
                self.open = Some(OpenMerge { window, view: view.downgrade(), change, path });
                self.note = None;
            }
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// The merge window's banner for `path` in `change`, when its conflict arises in a listed
    /// commit: resolving that commit first clears it here.
    fn inherited_notice(&self, origin: &Origin, path: &str, change: &str) -> Option<String> {
        let Origin::Listed(origin) = origin else {
            return None;
        };
        let origin = self.commits.iter().find(|commit| &commit.id == origin)?;
        Some(strings::stack_inherited(path, change, origin.change.id(IdKind::Change)))
    }

    /// The open merge window finished with `code`: close it, say what the save did, and list
    /// the commits again.
    fn merged(&mut self, code: ExitCode, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else {
            return;
        };
        // A window already closing has nothing left to close.
        ignore_closed_view(open.window.update(cx, |_, window, _| window.remove_window()));
        self.preview = None;
        let note: fn(SharedString) -> Note =
            if code == ExitCode::Error { Note::Error } else { Note::Outcome };
        self.note =
            strings::stack_note(code, &open.path, &open.change).map(|text| note(text.into()));
        self.refresh(cx);
    }

    /// Run the open merge window's save as a dry run, off the UI thread.
    fn start_preview(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.open.as_ref().and_then(|open| open.view.upgrade()) else {
            return;
        };
        let Some(job) = view.read(cx).preview_job() else {
            return;
        };
        self.preview = Some(Preview::Running);
        let previewed = cx.background_spawn(async move { job.run() });
        cx.spawn(async move |this, cx| {
            let previewed = previewed.await;
            ignore_closed_view(this.update(cx, |this, cx| {
                this.preview = Some(match previewed {
                    Ok(rewrite) => Preview::Done(Box::new(rewrite)),
                    Err(error) => Preview::Failed(crate::error_text::describe(&error)),
                });
                cx.notify();
            }));
        })
        .detach();
        cx.notify();
    }

    /// Whether the window may close: not while a merge window is open, which comes forward
    /// instead. Closing ends the run.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        let code = self.code();
        self.close.request(self.open.as_ref().map(|child| child.window), self.busy(), code, cx)
    }

    /// A listing or a load runs off the UI thread.
    fn busy(&self) -> bool {
        self.listing || self.loading
    }

    /// End the run when a close waits and no job runs, with the code of the last list: a
    /// loaded path opens no window.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), self.code(), cx)
    }

    /// Every listed path as its commit and its place there, in list order.
    fn paths(commits: &[StackCommit]) -> impl Iterator<Item = (usize, usize)> + '_ {
        commits
            .iter()
            .enumerate()
            .flat_map(|(c, commit)| (0..commit.paths.len()).map(move |p| (c, p)))
    }

    fn path_count(&self) -> usize {
        self.commits.iter().map(|commit| commit.paths.len()).sum()
    }

    /// Select the path `step` gives, and scroll its row into view: the list's children are
    /// each commit's heading, then its paths.
    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let count = self.path_count();
        let mut paths = Self::paths(&self.commits);
        self.selection.step(step, count, |ix| {
            // Each commit's heading comes before its paths.
            paths.nth(ix).map(|(commit, _)| ix + commit + 1)
        });
        cx.notify();
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        if let Some((c, p)) =
            self.selection.selected().and_then(|ix| Self::paths(&self.commits).nth(ix))
        {
            self.open_path(c, p, cx);
        }
    }

    fn render_commits(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut ix = 0;
        let mut rows = Vec::with_capacity(self.commits.len() + self.path_count());
        for (c, commit) in self.commits.iter().enumerate() {
            rows.push(
                pick_list::heading(commit_id(c), &strings::stack_commit(commit), cx)
                    .into_any_element(),
            );
            for (p, path) in commit.paths.iter().enumerate() {
                let (row, selected) = (ix, self.selection.is_selected(ix));
                let state = State { selected, indented: true, ..State::default() };
                rows.push(
                    pick_list::row(path_id(c, p), &strings::stack_path(path), state, cx)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.selection.select(row);
                            this.open_path(c, p, cx);
                        }))
                        .into_any_element(),
                );
                ix += 1;
            }
        }
        rows
    }

    /// The preview's result, in the footer.
    fn render_preview(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let text: SharedString = match self.preview.as_ref()? {
            Preview::Running => strings::preview_running(),
            Preview::Done(rewrite) => strings::stack_preview(rewrite).into(),
            Preview::Failed(error) => error.clone().into(),
        };
        Some(tool_window::footer(EFFECTS_ID, text, cx))
    }
}

impl Render for StackWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let summary = (!self.listing).then(|| strings::stack_summary(self.commits.len()).into());
        let empty = (self.commits.is_empty() && !self.listing)
            .then(|| pick_list::note(EMPTY_ID, strings::stack_empty(), muted));
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.listing,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        // Preview writes nothing, so it is not the window's primary button.
        let preview = tool_window::button(
            PREVIEW_ID,
            strings::stack_preview_button(),
            self.open.is_none(),
            cx,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_preview(cx)));
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, strings::stack_title(), window, cx, move |_, cx| {
            this.update(cx, StackWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(
            SUMMARY_ID,
            summary,
            [refresh.into_any_element(), preview.into_any_element()],
            cx,
        ))
        .children(tool_window::status(NOTE_ID, self.note.as_ref(), cx))
        .child(
            tool_window::body().child(
                self.selection
                    .render(LIST_ID, Self::step, Self::activate, cx)
                    .children(self.render_commits(cx))
                    .children(empty),
            ),
        )
        .children(self.render_preview(cx))
    }
}
