//! The history window (spec §7.5.2): a file's versions in the working-copy commit across
//! jj's operation log, newest first. A version opens in the diff window on what it changed:
//! the version it replaced on the left, the version on the right, both read-only. Its
//! compare button, or Space, opens it as `diff PATH --op OP` does: the version on the left,
//! the working-copy file on the right, where lines copied back save. One diff window at a
//! time; closing it lists the versions again. Closing the history window, or Escape or Cancel, ends the run with 0.

use std::path::{Path, PathBuf};

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, ClickEvent, Context, ElementId, InteractiveElement as _,
    IntoElement, KeyBinding, KeyContext, ParentElement as _, Render, Window, actions,
};
use merge_core::text::Text;
use merge_session::jj_native::{FileHistory, FileVersion};
use merge_session::native::{VersionChange, VersionSide};
use merge_session::repository::{Discovery, Handoff};
use merge_session::resolve::ResolveError;
use vcs::{RepoKind, RevSpec};

use crate::conflict_view::{self, Opened};
use crate::decorations::Fit;
use crate::diff_window::{ConflictMerge, DiffFile, DiffLookup, DiffSettings, MergeSource};
use crate::load_error::LoadError;
use crate::notice::{self, Notice};
use crate::pick_list::{self, State};
use crate::tool_window::{self, Note};
use crate::window::{OpenError, Opening, WindowSettings};
use crate::{ExitCode, Finish, ignore_closed_view, strings, tooltip};
use gpui_kit::SharedString;
use merge_session::resolve::ConflictPair;

actions!(triad_history_window, [CompareCurrent]);

/// The key context of the versions, beside a list's own.
const VERSIONS_CONTEXT: &str = "TriadHistoryVersions";

/// Bind the versions' own key: Space compares the selected version with the current file.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("space", CompareCurrent, Some(VERSIONS_CONTEXT))]);
}

/// The versions' key context: a list's, and their own.
fn versions_context() -> KeyContext {
    let mut context = KeyContext::default();
    context.add(pick_list::CONTEXT);
    context.add(VERSIONS_CONTEXT);
    context
}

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

/// The id of the button that compares version `version`, counted from 0, with the
/// working-copy file.
#[must_use]
pub fn compare_id(version: usize) -> ElementId {
    ElementId::Name(format!("history-compare-{version}").into())
}

/// The icon on each row's button that compares the version with the working-copy file.
pub(crate) const COMPARE_ICON: IconName = IconName::GitCompare;

/// The window's size: a list beside the diff window, not over it, wide enough for a row's
/// description beside its compare button (STYLE.md § Window sizes).
const WINDOW_WIDTH: Rems = at_base(600.);
const WINDOW_HEIGHT: Rems = at_base(560.);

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

/// The listed file.
#[derive(Debug, Clone)]
struct Listed {
    /// The repository's root.
    root: PathBuf,
    /// Relative to `root`.
    path: PathBuf,
}

/// What a version is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Against {
    /// The version it replaced.
    Previous,
    /// The working-copy file.
    Current,
}

/// A diff window's sides, loaded off the UI thread.
struct Loaded {
    left: DiffFile,
    right: DiffFile,
    /// The window's title, which also names the language of sides without a file.
    title: Option<String>,
    /// None for two versions, which no file on disk holds.
    origins: Option<DiffLookup>,
    /// Where the sides' stored conflicts come from, which open in the merge window (spec
    /// §7.5.4).
    merge: Option<MergeSource>,
}

/// `version` of `file` against `against`. Blocks on the repository.
fn load(
    file: &Listed,
    version: &FileVersion,
    against: Against,
    cwd: &Path,
    discovery: &Discovery,
) -> Result<Loaded, LoadError> {
    match against {
        Against::Previous => {
            let shown = strings::shown_path(&file.path.to_string_lossy()).into_owned();
            let VersionChange { before, after } =
                merge_session::native::load_version(&file.root, &file.path, version, discovery)?;
            let side =
                |VersionSide { text, at }| DiffFile::revision(text, strings::revision_title(&at));
            let before = before.map_or_else(
                || {
                    let title = strings::no_file(&shown);
                    DiffFile::revision(Text::from_utf8(String::new()), title)
                },
                side,
            );
            let pair = version.previous.as_ref().map(|previous| ConflictPair::Commits {
                conflicted: previous.commit.clone(),
                resolved: version.commit.clone(),
            });
            let file = file.root.join(&file.path);
            let merge = MergeSource::versions(file, pair, version.commit.clone(), discovery);
            Ok(Loaded {
                left: before,
                right: side(after),
                title: Some(shown),
                origins: None,
                merge: Some(merge),
            })
        }
        Against::Current => {
            let path = file.root.join(&file.path);
            let mut repo = discovery.find([cwd]);
            let (mut native, commit) =
                merge_session::native::load_at_operation(&mut repo, &path, &version.operation)?;
            let merge = MergeSource::beside_right(path.clone(), native.conflict.take(), discovery);
            let (left, right) = crate::form::native_sides(native, repo.discovery().limit(), false)?;
            let rev = Some(RevSpec::Commit(commit));
            let origins = DiffLookup::Native { path, rev, repo: Handoff::new(repo) };
            Ok(Loaded { left, right, title: None, origins: Some(origins), merge })
        }
    }
}

pub struct HistoryWindow {
    start: HistoryStart,
    close: tool_window::Close,
    fit: Fit,
    title: SharedString,
    /// None before the first list lands.
    file: Option<Listed>,
    versions: Vec<FileVersion>,
    /// The list is loading.
    listing: bool,
    /// The diff window open on a version.
    open: Option<AnyWindowHandle>,
    /// A version is loading for its diff window.
    loading: bool,
    /// The last error.
    notice: Notice,
    selection: pick_list::Selection,
}

/// Open the history window on `start` and list the versions. `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(start: HistoryStart, finish: Finish, cx: &mut App) -> Opening<HistoryWindow> {
    let title = SharedString::from(strings::history_title(&start.path.to_string_lossy()));
    let opening = tool_window::open(
        tool_window::Look {
            theme: start.settings.theme,
            colours: start.settings.colours,
            text: start.settings.typography.size,
            size: gpui_kit::size(WINDOW_WIDTH.into(), WINDOW_HEIGHT.into()),
            title: Some(title.clone()),
        },
        |this: &mut HistoryWindow, _, cx| this.close_requested(cx),
        &finish.clone(),
        cx,
        move |focus, cx| HistoryWindow {
            start,
            notice: Notice::new(finish.clone(), focus.clone(), cx),
            close: tool_window::Close::new(finish),
            fit: Fit::default(),
            title,
            file: None,
            versions: Vec::new(),
            listing: false,
            open: None,
            loading: false,
            selection: pick_list::Selection::new(focus),
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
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
        self.notice.text()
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
        let Some(listed) = self.close.finish().read_repository(cx, move || {
            merge_session::jj_native::file_history(&cwd, &path, limit, &discovery)
        }) else {
            return;
        };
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
                self.file =
                    Some(Listed { root: root.into_std_path_buf(), path: path.into_std_path_buf() });
                self.versions = versions;
                let len = self.versions.len();
                self.selection.keep_within(len);
            }
            Err(error) => self.notice.set(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Open version `version` against `against` in the diff window, loaded off the UI
    /// thread. While a diff window is open, bring it forward instead.
    fn open_version(&mut self, version: usize, against: Against, cx: &mut Context<Self>) {
        if tool_window::raise(self.open, cx) {
            return;
        }
        let (Some(file), Some(listed)) = (self.file.clone(), self.versions.get(version)) else {
            return;
        };
        if self.loading {
            return;
        }
        let (listed, discovery) = (listed.clone(), self.start.discovery.clone());
        let cwd = self.start.cwd.clone();
        let Some(loaded) = self
            .close
            .finish()
            .read_repository(cx, move || load(&file, &listed, against, &cwd, &discovery))
        else {
            return;
        };
        self.loading = true;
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
        let Loaded { left, right, title, origins, merge } = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.notice.set(Note::failed(&error));
                return cx.notify();
            }
        };
        let base = self.start.settings.clone();
        let options = base.diff_options.clone();
        let settings = DiffSettings {
            watch: self.start.watch,
            merge: merge.map(|source| Box::new(ConflictMerge::new(source, base.clone()))),
            ..crate::form::diff_settings(title, options, base, origins, Some(RepoKind::Jj))
        };
        self.loading = true;
        let finish = self.close.child_finish(cx.weak_entity(), |this, _, cx| this.compared(cx));
        let opening = conflict_view::open(left, right, settings, finish.clone(), cx);
        tool_window::receive_child(opening, finish, Self::opened, cx);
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
                self.notice.set(None);
            }
            Err(error) => self.notice.set(Note::failed(&error)),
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
            self.open_version(version, Against::Previous, cx);
        }
    }

    fn compare_selected(&mut self, _: &CompareCurrent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(version) = self.selection.selected() {
            self.open_version(version, Against::Current, cx);
        }
    }

    /// The button on version `version`'s row that compares it with the working-copy file.
    fn compare_button(version: usize, cx: &Context<Self>) -> AnyElement {
        let button = Button::new(compare_id(version))
            .ghost()
            .small()
            .icon(COMPARE_ICON)
            .accessibility_label(strings::history_compare_current())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // The row would take the click too.
                cx.stop_propagation();
                this.selection.focus(window, cx);
                this.selection.select(version);
                this.open_version(version, Against::Current, cx);
            }));
        let tip = tooltip::build_with_action(
            strings::history_compare_current(),
            Box::new(CompareCurrent),
            VERSIONS_CONTEXT,
        );
        tooltip::wrap(compare_id(version), button, tip).into_any_element()
    }

    fn render_versions(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        self.versions.iter().enumerate().map(|(v, version)| {
            let state = State { selected: self.selection.is_selected(v), ..State::default() };
            let controls = pick_list::Controls {
                button: Some(Self::compare_button(v, cx)),
                ..Default::default()
            };
            let content = strings::history_version(version);
            pick_list::row_with(version_id(v), &content, state, controls, cx).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.selection.select(v);
                    this.open_version(v, Against::Previous, cx);
                },
            ))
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
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.listing,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let this = cx.entity().downgrade();
        let bar = tool_window::Bar {
            title: self.title.clone(),
            summary: Some((SUMMARY_ID, summary)),
            note: None,
            buttons: [refresh],
        };
        let frame = tool_window::frame(&self.fit, bar, window, cx, move |_, cx| {
            this.update(cx, HistoryWindow::close_requested).unwrap_or(true)
        })
        .children(tool_window::status(NOTE_ID, self.notice.line(), cx))
        .child(
            tool_window::body().child(pick_list::with_scrollbar(
                LIST_ID,
                self.selection
                    .render(LIST_ID, Self::step, Self::activate, cx)
                    .key_context(versions_context())
                    .on_action(cx.listener(Self::compare_selected))
                    .children(self.render_versions(cx))
                    .children(empty),
                self.selection.scroll(),
                cx,
            )),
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
