//! The files under a list of versions (spec §7.5.4, §7.5.7): those that a change edited
//! between the selected version and another commit, as `diff --since` compares them, or those
//! that a commit changes against its parents. A file opens in the diff window, one at a time.
//! The evolog and converge windows hold it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use camino::Utf8PathBuf;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyWindowHandle, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle,
    InteractiveElement as _, ParentElement as _, Render, SharedString, Styled as _, Window, div,
};
use merge_core::diff::DiffOptions;
use merge_core::document::MergeOptions;
use merge_session::dir_diff::{Change, ChangedFile, Content};
use merge_session::jj_native::{DivergentChange, Interdiff};
use merge_session::native::{InterdiffListing, NativeError};
use merge_session::repository::{Discovery, Handoff};
use merge_session::resolve::{Destination, ResolvedMerge};
use vcs::CommitId;

use crate::conflict_view::Opened;
use crate::diff_window::DiffWindow;
use crate::dir_window;
use crate::id_chip::CopyIds;
use crate::load_error::LoadError;
use crate::pick_list::{self, Activate, Leave, SelectNext, SelectPrevious, State};
use crate::tool_window::{self, Close, Note};
use crate::window::{OpenError, OriginLookup, WindowSettings};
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

/// The heading of the files that keep a conflict.
pub(crate) const CONFLICTED_ID: &str = "files-conflicted";
/// The heading of the files that merged.
pub(crate) const MERGED_ID: &str = "files-merged";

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
    /// The file that the user can edit in the open window.
    editing: Option<Editing>,
}

/// A file open for the user to edit: a conflict in a merge window, or a merged file in a diff
/// window. The window saves to a file of its own, so the repository does not change.
struct Editing {
    /// What [`FilesHost::resolves`] named.
    owner: String,
    path: Utf8PathBuf,
    marker_length: usize,
    /// Holds [`RESULT`], and goes with it.
    dir: tempfile::TempDir,
    /// The text of a merged file before an edit. A conflict has none.
    before: Option<Vec<u8>>,
    /// The diff window of a merged file.
    diff: Option<Entity<DiffWindow>>,
}

impl Editing {
    fn result(&self) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.dir.path().join(RESULT))
    }

    /// Whether a converge now loses work: an open conflict, or an edit that the host does
    /// not have yet.
    fn holds_work(&self, cx: &App) -> bool {
        let Some(before) = &self.before else { return true };
        let unsaved = self.diff.as_ref().is_some_and(|diff| diff.read(cx).any_modified());
        // A file that cannot be read stays open, and its close shows the error.
        unsaved || self.result().map_or(true, |now| now != *before)
    }
}

/// The name of the file that the window saves to.
const RESULT: &str = "result";

/// The text that the user saved for a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fix {
    pub path: Utf8PathBuf,
    pub content: Vec<u8>,
    pub marker_length: usize,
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
    /// Whether the files are those that the commit changes against its parents. The version
    /// is then the commit itself.
    fn against_parents(&self) -> bool {
        false
    }
    /// The paths in conflict in the commit that the files are against. They come first.
    fn conflicts(&self) -> &[Utf8PathBuf] {
        &[]
    }
    /// The short ID of the change below that the conflict at `path` comes from. A fix there
    /// resolves it here.
    fn inherits(&self, _path: &Path) -> Option<&str> {
        None
    }
    /// The divergent change whose copies are the sides of the conflicts.
    fn divergent(&self) -> Option<&DivergentChange> {
        None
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
    /// The merge options of the files that the user can edit here, and the name that
    /// [`Self::fixed`] gets with the result. None opens each file read-only.
    fn resolves(&self) -> Option<(MergeOptions, String)> {
        None
    }
    /// The conflict at `path` of `owner` cannot open for the user to resolve.
    fn refused(&mut self, _owner: String, _path: Utf8PathBuf) {}
    /// The user saved `fix` for a file of `owner`.
    fn fixed(&mut self, _owner: String, _fix: Fix, _cx: &mut Context<Self>) {}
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
            editing: None,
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

    /// The window in which the user can edit a file.
    pub(crate) fn editing(&self) -> Option<AnyWindowHandle> {
        self.open.filter(|_| self.editing.is_some())
    }

    /// The window with work that the host does not have yet.
    pub(crate) fn unfinished(&self, cx: &App) -> Option<AnyWindowHandle> {
        self.open.filter(|_| self.editing.as_ref().is_some_and(|editing| editing.holds_work(cx)))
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
    let parents = host.against_parents();
    let Some(listed) = host.close().finish().read_repository(cx, move || {
        let listing = if parents {
            merge_session::native::changes_of(&cwd, &against, &discovery)
        } else {
            merge_session::native::interdiff_of(&cwd, &version, &against, &discovery)
        };
        (version, against, listing)
    }) else {
        return;
    };
    tool_window::receive(listed, arrived::<T>, cx);
    cx.notify();
}

fn arrived<T: FilesHost>(
    host: &mut T,
    (version, against, listing): (CommitId, CommitId, Result<InterdiffListing, NativeError>),
    cx: &mut Context<T>,
) {
    let listing = listing.map(|mut listing| {
        // A conflict that a parent has too is no change of the commit, but it must show.
        let inherited: Vec<_> = host
            .conflicts()
            .iter()
            .filter(|path| listing.files.iter().all(|file| file.path != path.as_std_path()))
            .map(|path| ChangedFile {
                path: path.clone().into_std_path_buf(),
                change: Change::Modified,
                content: Content::Text,
            })
            .collect();
        listing.files.extend(inherited);
        if host.resolves().is_some() {
            // Each conflict takes a click, which tells why when it cannot open.
            for file in &mut listing.files {
                if in_conflict(file, host.conflicts()) {
                    file.content = Content::Text;
                }
            }
        }
        // The sort is stable, so each part keeps the order of the paths.
        listing.files.sort_by_key(|file| {
            (!in_conflict(file, host.conflicts()), host.inherits(&file.path).is_some())
        });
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
    if let Some((options, owner)) = host.resolves() {
        if in_conflict(&listed, host.conflicts()) {
            return match Utf8PathBuf::from_path_buf(listed.path) {
                Ok(path) => open_conflict(host, &root, path, options, owner, cx),
                // A path in conflict comes from the UTF-8 paths of the host.
                Err(path) => tracing::warn!(?path, "a conflicted path is not UTF-8"),
            };
        }
        if listed.content == Content::Text && listed.change != Change::Deleted {
            let marker_length = options.marker_length;
            return open_merged(host, listed, (root, interdiff), (owner, marker_length), cx);
        }
    }
    let discovery = host.opens().discovery.clone();
    let Some(loaded) = host.close().finish().read_repository(cx, move || {
        dir_window::load_interdiff(&listed, &root, &interdiff, &discovery)
    }) else {
        return;
    };
    host.files_mut().loading = true;
    tool_window::receive(loaded, loaded_file::<T>, cx);
    cx.notify();
}

/// Open the conflict at `path` under `root` for the user to resolve, loaded off the UI thread.
fn open_conflict<T: FilesHost>(
    host: &mut T,
    root: &Path,
    path: Utf8PathBuf,
    options: MergeOptions,
    owner: String,
    cx: &mut Context<T>,
) {
    let Some((_, against)) = host.compared() else { return };
    let file = root.join(&path);
    let notice = host
        .inherits(path.as_std_path())
        .map(|origin| strings::stack_inherited(path.as_str(), &owner, origin).into());
    let (against, discovery) = (against.clone(), host.opens().discovery.clone());
    let divergent = host.divergent().cloned();
    let Some(loaded) = host.close().finish().read_repository(cx, move || {
        let numbered = |label: &str| divergent.as_ref()?.numbered_label(label);
        let merged =
            merge_session::resolve::load_stored(&file, &against, options, &discovery, numbered)?;
        let origins = divergent.map(|change| copy_origins(&change, &merged, file, &discovery));
        let dir = tempfile::tempdir().map_err(LoadError::TemporaryFile)?;
        Ok::<_, LoadError>((merged, origins, dir))
    }) else {
        return;
    };
    host.files_mut().loading = true;
    tool_window::receive(
        loaded,
        move |host, loaded, cx| loaded_conflict(host, loaded, (owner, path), notice, cx),
        cx,
    );
    cx.notify();
}

/// Where the line origins of `merged`, the conflict of the copies of `change` at `file`, come
/// from: each side from the copy that its label names.
fn copy_origins(
    change: &DivergentChange,
    merged: &ResolvedMerge,
    file: PathBuf,
    discovery: &Discovery,
) -> OriginLookup {
    let labels = merged.doc.labels();
    let commit = |side| {
        let number = labels.copy_number(side)?;
        change.copies.iter().find(|copy| copy.offset == number).map(|copy| copy.id.clone())
    };
    OriginLookup {
        sides: Some((0..merged.doc.inputs().sides().len()).map(commit).collect()),
        title: None,
        cwd: PathBuf::new(),
        repo: Handoff::new(discovery.of_file(&file)),
        output: file,
    }
}

fn loaded_conflict<T: FilesHost>(
    host: &mut T,
    loaded: Result<(ResolvedMerge, Option<OriginLookup>, tempfile::TempDir), LoadError>,
    (owner, path): (String, Utf8PathBuf),
    notice: Option<SharedString>,
    cx: &mut Context<T>,
) {
    if let Err(LoadError::Resolve(error)) = &loaded
        && error.is_refusal()
    {
        host.refused(owner.clone(), path);
    }
    let Some((ResolvedMerge { doc, path }, origins, dir)) = landed(host, loaded, cx) else {
        return;
    };
    let settings = WindowSettings {
        notice,
        title: Some(strings::shown_path(path.as_str()).into_owned()),
        destination: Some(Destination::file_at(dir.path().join(RESULT))),
        repo: Some(vcs::RepoKind::Jj),
        journal_dir: None,
        journal_name: None,
        origins,
        copies: host.divergent().map_or_default(|change| {
            change.copies.iter().map(|copy| CopyIds::of(&copy.change, copy.offset)).collect()
        }),
        ..host.opens().settings.clone()
    };
    let marker_length = doc.marker_length();
    let editing = Editing { owner, path, marker_length, dir, before: None, diff: None };
    host.files_mut().loading = true;
    let finish = host.close().child_finish(cx.weak_entity(), finished::<T>);
    let opening = crate::window::open(doc, settings, finish.clone(), cx);
    let opening = cx
        .spawn(async move |_, _| opening.await.map(|(window, view)| (window, Opened::Merge(view))));
    tool_window::receive_child(
        opening,
        finish,
        move |host, opened, cx| opened_to_edit(host, opened, editing, cx),
        cx,
    );
    cx.notify();
}

fn opened_to_edit<T: FilesHost>(
    host: &mut T,
    opened: Result<(AnyWindowHandle, Opened), OpenError>,
    editing: Editing,
    cx: &mut Context<T>,
) {
    if let Ok((_, opened)) = &opened {
        let diff = match opened {
            Opened::Diff(view) => Some(view.clone()),
            Opened::Merge(_) | Opened::Image(_) => None,
        };
        host.files_mut().editing = Some(Editing { diff, ..editing });
    }
    opened_file(host, opened, cx);
}

/// Open the merged file `file` beside its parents, for the user to edit, loaded off the UI
/// thread.
fn open_merged<T: FilesHost>(
    host: &mut T,
    file: ChangedFile,
    (root, interdiff): (PathBuf, Interdiff),
    (owner, marker_length): (String, usize),
    cx: &mut Context<T>,
) {
    let discovery = host.opens().discovery.clone();
    let Some(loaded) = host.close().finish().read_repository(cx, move || {
        let dir = tempfile::tempdir().map_err(LoadError::TemporaryFile)?;
        let result = dir.path().join(RESULT);
        let (diff, before) = dir_window::load_draft(&file, &root, &interdiff, &result, &discovery)?;
        let path = Utf8PathBuf::from_path_buf(file.path)
            .map_err(|path| LoadError::Native(vcs::VcsError::NotUtf8(path).into()))?;
        let before = Some(before);
        let editing = Editing { owner, path, marker_length, dir, before, diff: None };
        Ok::<_, LoadError>((diff, editing))
    }) else {
        return;
    };
    host.files_mut().loading = true;
    tool_window::receive(loaded, loaded_merged::<T>, cx);
    cx.notify();
}

fn loaded_merged<T: FilesHost>(
    host: &mut T,
    loaded: Result<(dir_window::LoadedFile, Editing), LoadError>,
    cx: &mut Context<T>,
) {
    let Some((loaded, editing)) = landed(host, loaded, cx) else { return };
    let Opens { diff, settings, .. } = host.opens();
    let (diff, settings) = (diff.clone(), settings.clone());
    host.files_mut().loading = true;
    // Only the window writes its own file.
    let finish = host.close().child_finish(cx.weak_entity(), finished::<T>);
    let opening = dir_window::open_loaded(loaded, diff, settings, false, finish.clone(), cx);
    tool_window::receive_child(
        opening,
        finish,
        move |host, opened, cx| opened_to_edit(host, opened, editing, cx),
        cx,
    );
    cx.notify();
}

/// What a load gave, unless it failed or the window closes now.
fn landed<T: FilesHost, L>(
    host: &mut T,
    loaded: Result<L, LoadError>,
    cx: &mut Context<T>,
) -> Option<L> {
    host.files_mut().loading = false;
    if host.close().finish_if_ready(host.busy(), host.code(), cx) {
        if let Err(error) = &loaded {
            tracing::warn!(%error, "a file failed to load as the window closed");
        }
        return None;
    }
    loaded
        .map_err(|error| {
            host.set_note(Some(Note::failed(&error)));
            cx.notify();
        })
        .ok()
}

fn loaded_file<T: FilesHost>(
    host: &mut T,
    loaded: Result<dir_window::LoadedFile, LoadError>,
    cx: &mut Context<T>,
) {
    let Some(loaded) = landed(host, loaded, cx) else { return };
    let Opens { diff, settings, watch, .. } = host.opens();
    let (diff, settings) = (diff.clone(), settings.clone());
    host.files_mut().loading = true;
    let finish = host.close().child_finish(cx.weak_entity(), finished::<T>);
    let opening = dir_window::open_loaded(loaded, diff, settings, watch, finish.clone(), cx);
    tool_window::receive_child(opening, finish, opened_file::<T>, cx);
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

/// The window open on a file finished with `code`: close it. The host gets the text of a
/// file that the user edited. Each other window shows commits, which it cannot change, so
/// nothing lists again.
fn finished<T: FilesHost>(host: &mut T, code: ExitCode, cx: &mut Context<T>) {
    if let Some(window) = host.files_mut().open.take() {
        tool_window::remove(window, cx);
    }
    // A merge that is cancelled saves nothing. A diff window can save many times before its
    // close, so its text tells whether it did.
    let saved = matches!(code, ExitCode::Resolved | ExitCode::Conflicts);
    let editing = host.files_mut().editing.take();
    if let Some(editing) = editing.filter(|editing| saved || editing.before.is_some()) {
        let result = editing.result();
        let Editing { owner, path, marker_length, before, .. } = editing;
        match result {
            Ok(content) if before.as_ref() == Some(&content) => {}
            Ok(content) => host.fixed(owner, Fix { path, content, marker_length }, cx),
            Err(error) => {
                host.set_note(Some(Note::failed(&LoadError::TemporaryFile(error))));
            }
        }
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
    let rows = pick_list::with_scrollbar(ids.list, rows, files.selection.scroll(), cx);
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

/// The rows of the files. A host that the user can edit files in has them in two groups. The
/// heading of a group is in the element of its first row, so that the list scrolls to a row
/// by its place.
fn render_rows<T: FilesHost>(host: &T, cx: &Context<T>) -> impl Iterator<Item = Div> {
    let files = host.files();
    let grouped = host.resolves().is_some();
    let conflicted =
        |ix: usize| shown(host).get(ix).is_some_and(|file| in_conflict(file, host.conflicts()));
    shown(host).iter().enumerate().map(move |(ix, file)| {
        let first = ix == 0 || conflicted(ix - 1) != conflicted(ix);
        let heading = (grouped && first).then(|| {
            let (id, text) = if conflicted(ix) {
                (CONFLICTED_ID, strings::converge_conflicted())
            } else {
                (MERGED_ID, strings::converge_merged())
            };
            pick_list::heading(id, &pick_list::Row { text, ..pick_list::Row::default() }, cx)
        });
        let state = State {
            selected: files.selection.is_selected(ix),
            disabled: !file.opens(),
            ..State::default()
        };
        let row = strings::dir_file(file);
        let row = if in_conflict(file, host.conflicts()) {
            strings::conflicted_row(row, host.inherits(&file.path).is_some())
        } else {
            row
        };
        let row = pick_list::row((files.ids.file)(ix), &row, state, cx).on_click(cx.listener(
            move |host: &mut T, _: &ClickEvent, window, cx| {
                let selection = &mut host.files_mut().selection;
                selection.select(ix);
                selection.focus(window, cx);
                open_file(host, ix, cx);
            },
        ));
        div().children(heading).child(row)
    })
}
