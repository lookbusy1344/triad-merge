//! The files under a list of versions (spec §7.5.4, §7.5.7): those that a change edited
//! between the selected version and another commit, as `diff --since` compares them. A file
//! opens in the diff window, one at a time. The evolog and converge windows hold it.

use std::collections::HashMap;
use std::path::Path;

use camino::Utf8PathBuf;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ClickEvent, Context, Div, ElementId, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div,
};
use merge_core::diff::DiffOptions;
use merge_session::dir_diff::ChangedFile;
use merge_session::native::{InterdiffListing, NativeError};
use merge_session::repository::Discovery;
use vcs::CommitId;

use crate::conflict_view::Opened;
use crate::dir_window;
use crate::load_error::LoadError;
use crate::pick_list::{self, Activate, Leave, SelectNext, SelectPrevious, State, Status};
use crate::tool_window::{self, Close, Note};
use crate::window::{OpenError, WindowSettings};
use crate::{ExitCode, strings};

/// The element ids of one window's files.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ids {
    pub list: &'static str,
    pub summary: &'static str,
    /// The line in the files' place: none selected, none differ, or why they did not list.
    pub note: &'static str,
    /// The row of file `file`, counted from 0 in the listed order.
    pub file: fn(file: usize) -> ElementId,
}

/// The files of one version, as far as they have listed.
enum Files {
    Listing,
    Listed(Box<InterdiffListing>),
    Failed(SharedString),
}

/// The files of each version, all against one commit.
pub(crate) struct VersionFiles {
    ids: Ids,
    /// The commit that the files of every version are against.
    against: Option<CommitId>,
    files: HashMap<CommitId, Files>,
    selection: pick_list::Selection,
    focus: FocusHandle,
    /// The window open on a file.
    open: Option<AnyWindowHandle>,
    /// A file is loading for its window.
    loading: bool,
}

/// What the window of a file takes from its host.
pub(crate) struct Opens<'a> {
    pub cwd: &'a Path,
    pub discovery: &'a Discovery,
    pub diff: &'a DiffOptions,
    pub settings: &'a WindowSettings,
    pub watch: bool,
}

/// A window that shows [`VersionFiles`] under its list.
pub(crate) trait FilesHost: Render + Sized {
    fn files(&self) -> &VersionFiles;
    fn files_mut(&mut self) -> &mut VersionFiles;
    fn opens(&self) -> Opens<'_>;
    /// The selected version, and the commit that its files are against.
    fn compared(&self) -> Option<(&CommitId, &CommitId)>;
    /// The paths in conflict in the commit that the files are against. They come first.
    fn conflicts(&self) -> &[Utf8PathBuf] {
        &[]
    }
    /// The heading of the `files` that differ, where the host has its own. It is on the shade
    /// of a form, and it stays while no files are listed.
    fn heading(&self, _files: usize) -> Option<String> {
        None
    }
    /// Whether the host gives [`Self::heading`].
    fn has_heading(&self) -> bool {
        false
    }
    fn set_note(&mut self, note: Option<Note>);
    fn close(&self) -> &Close;
    /// A job runs that a close waits for.
    fn busy(&self) -> bool;
    /// The code the run ends with now.
    fn code(&self) -> ExitCode;
    /// Whether a file can open now.
    fn opens_files(&self) -> bool {
        true
    }
    /// Escape in the files: the focus goes back to the versions.
    fn leave_files(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

impl VersionFiles {
    pub(crate) fn new(ids: Ids, cx: &App) -> Self {
        let focus = cx.focus_handle();
        Self {
            ids,
            against: None,
            files: HashMap::new(),
            selection: pick_list::Selection::new(focus.clone()),
            focus,
            open: None,
            loading: false,
        }
    }

    /// The window open on a file.
    pub(crate) fn open(&self) -> Option<AnyWindowHandle> {
        self.open
    }

    /// A file is loading, or its window is opening.
    pub(crate) fn loading(&self) -> bool {
        self.loading
    }

    pub(crate) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Forget the files of every version.
    pub(crate) fn clear(&mut self) {
        self.against = None;
        self.files.clear();
        self.deselect();
    }

    pub(crate) fn deselect(&mut self) {
        self.selection.clear();
    }

    /// The files that `version` lists; none before they have listed.
    pub(crate) fn of(&self, version: Option<&CommitId>) -> &[ChangedFile] {
        match version.and_then(|version| self.files.get(version)) {
            Some(Files::Listed(listing)) => &listing.files,
            Some(Files::Listing | Files::Failed(_)) | None => &[],
        }
    }
}

/// The files of `host`'s selected version.
pub(crate) fn shown<T: FilesHost>(host: &T) -> &[ChangedFile] {
    host.files().of(host.compared().map(|(version, _)| version))
}

/// List the selected version's files off the UI thread, unless they have listed or are
/// listing.
pub(crate) fn list<T: FilesHost>(host: &mut T, cx: &mut Context<T>) {
    let Some((version, against)) = host.compared() else {
        return;
    };
    let (version, against) = (version.clone(), against.clone());
    let files = host.files_mut();
    if files.against.as_ref() != Some(&against) {
        files.clear();
        files.against = Some(against.clone());
    }
    if files.files.contains_key(&version) {
        return;
    }
    files.files.insert(version.clone(), Files::Listing);
    let Opens { cwd, discovery, .. } = host.opens();
    let (cwd, discovery) = (cwd.to_owned(), discovery.clone());
    let listed = cx.background_spawn(async move {
        let listing = merge_session::native::interdiff_of(&cwd, &version, &against, &discovery);
        (version, against, listing)
    });
    tool_window::receive(listed, arrived::<T>, cx);
    cx.notify();
}

fn arrived<T: FilesHost>(
    host: &mut T,
    (version, against, listing): (CommitId, CommitId, Result<InterdiffListing, NativeError>),
    cx: &mut Context<T>,
) {
    let listing = listing.map(|mut listing| {
        // The sort is stable, so each part keeps the order of the paths.
        listing.files.sort_by_key(|file| !in_conflict(file, host.conflicts()));
        listing
    });
    let files = host.files_mut();
    // The files may be against another commit since the listing started.
    if files.against.as_ref() != Some(&against) {
        return;
    }
    files.files.insert(
        version,
        match listing {
            Ok(listing) => Files::Listed(Box::new(listing)),
            Err(error) => Files::Failed(crate::error_text::describe(&error).into()),
        },
    );
    cx.notify();
}

fn in_conflict(file: &ChangedFile, conflicts: &[Utf8PathBuf]) -> bool {
    conflicts.iter().any(|path| path.as_std_path() == file.path)
}

/// Move the focus to the files, on the first that opens when none is selected. Tells whether
/// a file opens at all.
pub(crate) fn enter<T: FilesHost>(host: &mut T, window: &mut Window, cx: &mut Context<T>) -> bool {
    let Some(first) = shown(host).iter().position(ChangedFile::opens) else {
        return false;
    };
    let files = host.files_mut();
    if files.selection.selected().is_none() {
        files.selection.select(first);
    }
    files.selection.focus(window, cx);
    cx.notify();
    true
}

/// Open file `file` of the selected version, loaded off the UI thread. While a window is open
/// on a file, bring it forward instead. A file that does not open does nothing.
fn open_file<T: FilesHost>(host: &mut T, file: usize, cx: &mut Context<T>) {
    if tool_window::raise(host.files().open, cx) || host.files().loading || !host.opens_files() {
        return;
    }
    let version = host.compared().map(|(version, _)| version);
    let Some(Files::Listed(listing)) = version.and_then(|v| host.files().files.get(v)) else {
        return;
    };
    let Some(listed) = listing.files.get(file).filter(|file| file.opens()).cloned() else {
        return;
    };
    let (root, interdiff) = (listing.root.clone(), listing.interdiff.clone());
    let discovery = host.opens().discovery.clone();
    let loaded = cx.background_spawn(async move {
        dir_window::load_interdiff(&listed, &root, &interdiff, &discovery)
    });
    host.files_mut().loading = true;
    tool_window::receive(loaded, loaded_file::<T>, cx);
    cx.notify();
}

fn loaded_file<T: FilesHost>(
    host: &mut T,
    loaded: Result<dir_window::LoadedFile, LoadError>,
    cx: &mut Context<T>,
) {
    host.files_mut().loading = false;
    if host.close().finish_if_ready(host.busy(), host.code(), cx) {
        if let Err(error) = &loaded {
            tracing::warn!(%error, "a file failed to load as the window closed");
        }
        return;
    }
    let loaded = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            host.set_note(Some(Note::failed(&error)));
            return cx.notify();
        }
    };
    let Opens { diff, settings, watch, .. } = host.opens();
    let (diff, settings) = (diff.clone(), settings.clone());
    host.files_mut().loading = true;
    let opening = dir_window::open_loaded(loaded, diff, settings, watch, cx);
    tool_window::receive(opening, opened_file::<T>, cx);
    cx.notify();
}

/// The window of a file opened, or did not. While the host closes, it closes too.
fn opened_file<T: FilesHost>(
    host: &mut T,
    opened: Result<(AnyWindowHandle, Opened), OpenError>,
    cx: &mut Context<T>,
) {
    host.files_mut().loading = false;
    let Some(opened) = host.close().settle_child(opened, host.busy(), host.code(), cx) else {
        return;
    };
    match opened {
        Ok((window, _)) => {
            host.files_mut().open = Some(window);
            host.set_note(None);
        }
        Err(error) => host.set_note(Some(Note::failed(&error))),
    }
    cx.notify();
}

/// The window open on a file finished: close it. Both of its sides are commits, which it
/// cannot change, so nothing lists again.
pub(crate) fn finished<T: FilesHost>(host: &mut T, cx: &mut Context<T>) {
    if let Some(window) = host.files_mut().open.take() {
        tool_window::remove(window, cx);
    }
    cx.notify();
}

fn step<T: FilesHost>(host: &mut T, step: pick_list::Step, cx: &mut Context<T>) {
    let len = shown(host).len();
    host.files_mut().selection.step(step, len, Some);
    cx.notify();
}

/// The files' header, once they have listed, over their rows. `absent` is the line in their
/// place while no version is compared, and `same` the line when no file differs.
pub(crate) fn render<T: FilesHost>(
    host: &T,
    absent: SharedString,
    same: SharedString,
    cx: &Context<T>,
) -> Div {
    let theme = cx.theme();
    let (muted, border) = (theme.muted_foreground, theme.border);
    let files = host.files();
    let ids = files.ids;
    let compared = host.compared();
    let (summary, note) = match compared.and_then(|(version, _)| files.files.get(version)) {
        Some(Files::Listed(listing)) => {
            let count = listing.files.len();
            let summary = host.heading(count).unwrap_or_else(|| {
                strings::interdiff_summary(count, &listing.interdiff.old_info.commit)
            });
            (Some(summary), listing.files.is_empty().then_some(same))
        }
        Some(Files::Failed(reason)) => (None, Some(reason.clone())),
        Some(Files::Listing) => (None, None),
        None if host.has_heading() => (Some(absent.into()), None),
        None => (None, Some(absent)),
    };
    let summary = summary.map(SharedString::from);
    let header = if host.has_heading() {
        Some(tool_window::shaded_header(ids.summary, summary, cx))
    } else {
        summary.map(|text| tool_window::header(ids.summary, Some(text), [] as [Div; 0], cx))
    };
    let rows = pick_list::list(ids.list, &files.focus, files.selection.scroll())
        .flex_1()
        .on_action(cx.listener(|host, _: &SelectNext, _, cx| step(host, pick_list::next, cx)))
        .on_action(
            cx.listener(|host, _: &SelectPrevious, _, cx| step(host, pick_list::previous, cx)),
        )
        .on_action(cx.listener(|host: &mut T, _: &Activate, _, cx| {
            if let Some(file) = host.files().selection.selected() {
                open_file(host, file, cx);
            }
        }))
        .on_action(cx.listener(|host: &mut T, _: &Leave, window, cx| {
            host.files_mut().deselect();
            host.leave_files(window, cx);
            cx.notify();
        }))
        .children(render_rows(host, cx))
        .children(note.map(|text| pick_list::note(ids.note, text, muted)));
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .border_t_1()
        .border_color(border)
        .children(header)
        .child(div().flex().flex_1().min_h_0().child(rows))
}

fn render_rows<T: FilesHost>(host: &T, cx: &Context<T>) -> impl Iterator<Item = impl IntoElement> {
    let files = host.files();
    shown(host).iter().enumerate().map(move |(ix, file)| {
        let state = State {
            selected: files.selection.is_selected(ix),
            disabled: !file.opens(),
            ..State::default()
        };
        let row = strings::dir_file(file);
        let row = if in_conflict(file, host.conflicts()) {
            pick_list::Row {
                status: Some(Status::Conflict),
                label: Some(strings::conflicted_file(&row.label()).into()),
                ..row
            }
        } else {
            row
        };
        pick_list::row((files.ids.file)(ix), &row, state, cx).on_click(cx.listener(
            move |host: &mut T, _: &ClickEvent, window, cx| {
                let selection = &mut host.files_mut().selection;
                selection.select(ix);
                selection.focus(window, cx);
                open_file(host, ix, cx);
            },
        ))
    })
}
