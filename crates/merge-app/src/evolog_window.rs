//! The evolog window (spec §7.5.4): a jj change's versions across its evolog, newest first,
//! over the files the change edited since the selected version, as `diff --since COMMIT -r
//! REV` lists them, with a rebase taken out. A file opens in the diff window, one at a time.
//! The top row, the current version, carries jj's `@` when the change is the working copy's,
//! else `current`. After each listing, a background check finds the versions that differ
//! from it in no file; their rows go muted, `(no changes)`. Closing the window, or Escape or
//! Cancel in the versions, ends the run with 0.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyWindowHandle, App, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Window, div,
};
use merge_core::diff::DiffOptions;
use merge_session::jj_native::{ChangeVersion, Evolog};
use merge_session::native::NativeError;
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use vcs::CommitId;

use crate::decorations::Fit;
use crate::notice::{self, Notice};
use crate::pick_list::{self, Activate, Row, State};
use crate::strings::Standing;
use crate::tool_window::{self, Note};
use crate::version_files::{self, FilesHost, Opens, VersionFiles};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, Finish, strings};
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

/// The files under the versions.
const FILES: version_files::Ids = version_files::Ids {
    list: FILES_ID,
    summary: FILES_SUMMARY_ID,
    note: FILES_NOTE_ID,
    file: file_id,
};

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
const WINDOW_WIDTH: Rems = at_base(520.);
const WINDOW_HEIGHT: Rems = at_base(720.);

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

pub struct EvologWindow {
    start: EvologStart,
    close: tool_window::Close,
    fit: Fit,
    /// The versions listed; none before the first list lands.
    evolog: Option<Evolog>,
    listing: bool,
    notice: Notice,
    selection: pick_list::Selection,
    /// Each version's files, against the version listed on top.
    files: VersionFiles,
    unchanged: Unchanged,
}

/// The versions that differ in no file from the current version `against`.
#[derive(Default)]
struct Unchanged {
    against: Option<CommitId>,
    commits: HashSet<CommitId>,
}

/// Open the evolog window on `start` and list the versions. `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(start: EvologStart, finish: Finish, cx: &mut App) -> Opening<EvologWindow> {
    let opening = tool_window::open(
        tool_window::Look {
            theme: start.settings.theme,
            colours: start.settings.colours,
            text: start.settings.typography.size,
            size: gpui_kit::size(WINDOW_WIDTH.into(), WINDOW_HEIGHT.into()),
            title: None,
        },
        |this: &mut EvologWindow, _, cx| this.close_requested(cx),
        &finish.clone(),
        cx,
        move |focus, cx| {
            let files = VersionFiles::new(FILES, cx);
            EvologWindow {
                start,
                notice: Notice::new(finish.clone(), focus.clone(), cx),
                close: tool_window::Close::new(finish),
                fit: Fit::default(),
                evolog: None,
                listing: false,
                selection: pick_list::Selection::new(focus),
                files,
                unchanged: Unchanged::default(),
            }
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
    pub fn versions(&self) -> &[ChangeVersion] {
        self.evolog.as_ref().map_or(&[], |evolog| evolog.versions.as_slice())
    }

    /// The files the change edited since the selected version, once they have listed.
    #[must_use]
    pub fn files(&self) -> &[merge_session::dir_diff::ChangedFile] {
        version_files::shown(self)
    }

    /// The diff window open on a file, if any.
    #[must_use]
    pub fn diff_window(&self) -> Option<AnyWindowHandle> {
        self.files.open()
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.notice.text()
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

    /// List the versions again, off the UI thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.listing {
            return;
        }
        self.listing = true;
        let EvologStart { cwd, rev, limit, discovery, .. } = &self.start;
        let (cwd, rev, limit, discovery) = (cwd.clone(), rev.clone(), *limit, discovery.clone());
        let Some(listed) = self.close.finish().read_repository(cx, move || {
            merge_session::jj_native::evolog(&cwd, rev.as_deref(), limit, &discovery)
        }) else {
            return;
        };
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
                self.check_unchanged(cx);
                version_files::list(self, cx);
            }
            Err(error) => self.notice.set(Note::failed(&error)),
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
        let Some(checked) = self.close.finish().read_repository(cx, move || {
            let same = merge_session::native::unchanged_since(&cwd, &earlier, &current, &discovery);
            (current, same.map(|same| earlier.into_iter().zip(same)))
        }) else {
            return;
        };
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

    /// Select version `version` and show its files.
    fn select_version(&mut self, version: usize, cx: &mut Context<Self>) {
        if self.selection.selected() != Some(version) {
            self.files.deselect();
        }
        self.selection.select(version);
        version_files::list(self, cx);
        cx.notify();
    }

    /// Whether the window may close: not while a diff window is open, which comes forward
    /// instead. Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(self.files.open(), self.busy(), ExitCode::Resolved, cx)
    }

    /// End the run when a close waits and no job runs: a loaded file opens no window.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), ExitCode::Resolved, cx)
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let len = self.versions().len();
        self.selection.step(step, len, Some);
        self.files.deselect();
        version_files::list(self, cx);
        cx.notify();
    }

    fn render_versions(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        let working_copy = self.evolog.as_ref().is_some_and(|evolog| evolog.working_copy);
        let mark = strings::current_version_mark(working_copy);
        self.versions().iter().enumerate().map(move |(v, version)| {
            let state = State { selected: self.selection.is_selected(v), ..State::default() };
            let standing = if v == 0 {
                Standing::Current { working_copy }
            } else if self.unchanged(v) {
                Standing::Unchanged
            } else {
                Standing::Other
            };
            // The top row has the mark, and the others keep room for it.
            let mark_room = (v > 0).then(|| mark.clone());
            let row = Row { mark_room, ..strings::evolog_version(version, standing) };
            pick_list::row(version_id(v), &row, state, cx).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.select_version(v, cx)),
            )
        })
    }
}

impl FilesHost for EvologWindow {
    fn files(&self) -> &VersionFiles {
        &self.files
    }

    fn files_mut(&mut self) -> &mut VersionFiles {
        &mut self.files
    }

    fn opens(&self) -> Opens<'_> {
        let EvologStart { cwd, discovery, diff, settings, watch, .. } = &self.start;
        Opens { cwd, discovery, diff, settings, watch: *watch }
    }

    /// The files are against the version listed on top, as the marks of the rows are, though
    /// the change has moved on since.
    fn compared(&self) -> Option<(&CommitId, &CommitId)> {
        Some((self.shown()?, &self.versions().first()?.commit))
    }

    fn set_note(&mut self, note: Option<Note>) {
        self.notice.set(note);
    }

    fn close(&self) -> &tool_window::Close {
        &self.close
    }

    /// A listing of the versions or a file's load runs off the UI thread.
    fn busy(&self) -> bool {
        self.listing || self.files.loading()
    }

    fn code(&self) -> ExitCode {
        ExitCode::Resolved
    }

    fn leave_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selection.focus(window, cx);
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
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.listing,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let files = version_files::render(
            self,
            strings::evolog_select_version(),
            strings::evolog_no_difference(),
            cx,
        );
        let versions = self
            .selection
            .render_in(LIST_ID, |this: &mut Self, step, _, cx| this.step(step, cx), cx)
            .on_action(cx.listener(|this, _: &Activate, window, cx| {
                version_files::enter(this, window, cx);
            }))
            .children(self.render_versions(cx))
            .children(empty);
        let versions = pick_list::with_scrollbar(LIST_ID, versions, self.selection.scroll(), cx);
        let this = cx.entity().downgrade();
        let bar = tool_window::Bar {
            title,
            summary: Some((SUMMARY_ID, summary)),
            note: None,
            buttons: [refresh],
        };
        let frame = tool_window::frame(&self.fit, bar, window, cx, move |_, cx| {
            this.update(cx, EvologWindow::close_requested).unwrap_or(true)
        })
        .children(tool_window::status(NOTE_ID, self.notice.line(), cx))
        .child(
            tool_window::body()
                .flex_col()
                .child(div().flex().flex_1().min_h_0().child(versions))
                .child(files),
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
