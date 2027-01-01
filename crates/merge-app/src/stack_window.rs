//! The stack window (spec §7.5.1): the conflicted jj commits a revset names, children first,
//! each with its conflicted paths. A path opens in the merge window as `resolve -r` opens it;
//! one merge window at a time. A save refreshes the list. Preview shows what saving the open
//! merge window's result would do to each descendant's conflicts, and writes nothing.
//! Closing the stack window, or Escape or Cancel, ends the run: 0 when no conflicted commit
//! is left, else 1.

use std::path::PathBuf;

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, ClickEvent, Context, ElementId, Entity, FocusHandle,
    IntoElement, ParentElement as _, Render, SharedString, WeakEntity, Window,
};
use merge_core::document::MergeOptions;
use merge_session::jj_native::{Origin, Rewrite, StackCommit, StackPath, Stacked};
use merge_session::repository::Discovery;
use merge_session::repository::RunRepository;
use merge_session::resolve::{Opened, ResolveError};
use vcs::IdKind;

use crate::decorations::Fit;
use crate::load_error::LoadError;
use crate::notice::{self, Notice};
use crate::pick_list::{self, State};
use crate::tool_window::{self, Note};
use crate::window::{MergeWindow, OpenError, Opening, WindowSettings};
use crate::{ExitCode, Finish, ignore_closed_view, strings};

/// The element ids tests look up.
pub const PREVIEW_ID: &str = "stack-preview";
pub const REFRESH_ID: &str = "stack-refresh";
pub const NOTE_ID: &str = "stack-note";
pub const EFFECTS_ID: &str = "stack-effects";
pub const EMPTY_ID: &str = "stack-empty";
pub const SUMMARY_ID: &str = "stack-summary";
pub const LIST_ID: &str = "stack-list";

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
const WINDOW_WIDTH: Rems = at_base(420.);
const WINDOW_HEIGHT: Rems = at_base(560.);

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
    notice: Notice,
    /// The selected path, counted across commits.
    selection: pick_list::Selection,
}

/// Open the stack window on `start` and list the commits. `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(start: StackStart, finish: Finish, cx: &mut App) -> Opening<StackWindow> {
    let title = strings::stack_title();
    let opening = tool_window::open(
        tool_window::Look {
            theme: start.settings.theme,
            colours: start.settings.colours,
            text: start.settings.typography.size,
            size: gpui_kit::size(WINDOW_WIDTH.into(), WINDOW_HEIGHT.into()),
            title: Some(title),
        },
        |this: &mut StackWindow, _, cx| this.close_requested(cx),
        &finish.clone(),
        cx,
        move |focus, cx| StackWindow::new(start, tool_window::Close::new(finish), focus, cx),
    );
    crate::window::then_update(opening, cx, begin)
}

/// List the commits of `view`.
fn begin(view: &Entity<StackWindow>, cx: &mut App) {
    view.update(cx, |this, cx| match this.start.listed.take() {
        Some(listed) => this.listed(Ok(listed), cx),
        None => this.refresh(cx),
    });
}

/// The merge window's banner for `path` of `change`, when its conflict arises in one of the
/// listed `commits`. It names the commit as the row does. To resolve a visible commit first
/// clears the path. A hidden commit takes no resolution, so its banner does not ask for one.
fn inherited_notice(path: &StackPath, change: &str, commits: &[StackCommit]) -> Option<String> {
    let (Origin::Listed(id), Some(origin)) = (&path.origin, &path.arises) else {
        return None;
    };
    let hidden = commits.iter().find(|commit| commit.id == *id)?.hidden;
    let notice = if hidden { strings::stack_inherited_hidden } else { strings::stack_inherited };
    Some(notice(path.path.as_str(), change, origin))
}

impl StackWindow {
    fn new(start: StackStart, close: tool_window::Close, focus: FocusHandle, cx: &mut App) -> Self {
        Self {
            start,
            notice: Notice::new(close.finish().clone(), focus.clone(), cx),
            close,
            fit: Fit::default(),
            root: None,
            commits: Vec::new(),
            listing: false,
            open: None,
            loading: false,
            preview: None,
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
        self.notice.text()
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
        let Some(listed) = self.close.finish().read_repository(cx, move || {
            merge_session::jj_native::stacked(&cwd, revset.as_deref(), &discovery)
        }) else {
            return;
        };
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
            Err(error) => self.notice.set(Note::failed(&error)),
        }
        if self.end_if_closing(cx) {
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
        let notice = inherited_notice(conflict, &change, &self.commits);
        let (options, discovery) = (self.start.options.clone(), self.start.discovery.clone());
        let load_path = PathBuf::from(&path);
        let Some(loaded) = self.close.finish().read_repository(cx, move || {
            let loaded =
                merge_session::resolve::load_at_commit(&root, &rev, &load_path, &discovery)?;
            let opened = loaded.open(options)?;
            let repo = discovery.find([root.as_path()]);
            Ok::<_, LoadError>((opened, repo, root))
        }) else {
            return;
        };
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
                self.notice.set(Note::failed(&error));
                return cx.notify();
            }
        };
        let (doc, settings) =
            crate::resolve_queue::window_settings(opened, &root, repo, self.start.settings.clone());
        let settings = WindowSettings { notice: notice.map(SharedString::from), ..settings };
        self.loading = true;
        let finish = self.close.child_finish(cx.weak_entity(), Self::merged);
        let opening = crate::window::open(doc, settings, finish.clone(), cx);
        tool_window::receive_child(
            opening,
            finish,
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
                self.notice.set(None);
            }
            Err(error) => self.notice.set(Note::failed(&error)),
        }
        cx.notify();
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
        let said = strings::stack_note(code, &open.path, &open.change);
        self.notice.set(said.map(|text| note(text.into())));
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
        let Some(previewed) = self.close.finish().read_repository(cx, move || job.run()) else {
            return;
        };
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
        let bar = tool_window::Bar {
            title: strings::stack_title(),
            summary: Some((SUMMARY_ID, summary)),
            note: None,
            buttons: [refresh.into_any_element(), preview.into_any_element()],
        };
        let frame = tool_window::frame(&self.fit, bar, window, cx, move |_, cx| {
            this.update(cx, StackWindow::close_requested).unwrap_or(true)
        })
        .children(tool_window::status(NOTE_ID, self.notice.line(), cx))
        .child(
            tool_window::body().child(pick_list::with_scrollbar(
                LIST_ID,
                self.selection
                    .render(LIST_ID, Self::step, Self::activate, cx)
                    .children(self.render_commits(cx))
                    .children(empty),
                self.selection.scroll(),
                cx,
            )),
        )
        .children(self.render_preview(cx));
        notice::over(
            frame,
            |this: &mut Self| &mut this.notice.cards,
            &self.notice.cards,
            window,
            cx,
        )
    }
}
