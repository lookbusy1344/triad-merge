//! The directory diff window (spec §6.1): the files that differ between two directories,
//! between a revision and the working copy, or between two versions of a jj change
//! (spec §7.5.4), by path. A text file opens in the diff window and an image in the image
//! window, one at a time: as `diff LEFT RIGHT` opens it, or against the revision as `diff PATH
//! --rev REV` does. Closing that window lists the files again. Binary, undecodable and
//! special files are listed and do not open. Closing the window, or Escape or Cancel,
//! ends the run with 0.

use merge_core::unusual::escaped;
use std::path::{Path, PathBuf};

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyWindowHandle, App, ClickEvent, Context, ElementId, IntoElement, ParentElement as _, Render,
    Window,
};
use merge_core::diff::DiffOptions;
use merge_core::text::Text;
use merge_session::dir_diff::{self, Change, ChangedFile, Content};
use merge_session::jj_native::{ConvergeValue, Interdiff, OldSide};
use merge_session::native::{self, Against, InterdiffListing, LeftAt, Listing, Revision};
use merge_session::repository::{Discovery, Handoff};

use crate::conflict_view::{self, Opened};
use crate::decorations::Fit;
use crate::diff_window::{ConflictMerge, DiffFile, DiffLookup, DiffSettings, MergeSource, Origin};
use crate::form::ToolDiff;
use crate::image_window::{self, DecodedPair, ImagePair, ImageSide};
use crate::load_error::LoadError;
use crate::notice::{self, Notice};
use crate::pick_list::{self, State};
use crate::tool_window::{self, Note};
use crate::window::{OpenError, Opening, WindowSettings};
use crate::{ExitCode, Finish, ignore_closed_view, strings};
use gpui_kit::SharedString;
use merge_session::diff_tool::ToolPair;
use merge_session::resolve::ConflictPair;

/// The element ids tests look up.
pub const REFRESH_ID: &str = "dirs-refresh";
pub const NOTE_ID: &str = "dirs-note";
pub const EMPTY_ID: &str = "dirs-empty";
pub const SUMMARY_ID: &str = "dirs-summary";
const LIST_ID: &str = "dirs-list";

/// The id of the row of file `file`, counted from 0 in the listed order.
#[must_use]
pub fn file_id(file: usize) -> ElementId {
    ElementId::Name(format!("dirs-file-{file}").into())
}

/// The window's size: a list beside the diff window, not over it.
const WINDOW_WIDTH: Rems = at_base(520.);
const WINDOW_HEIGHT: Rems = at_base(560.);

/// What the directory window lists.
pub enum Source {
    /// `diff LEFT_DIR RIGHT_DIR`: two directories, and whether each side is read-only.
    Dirs { left: PathBuf, right: PathBuf, readonly: [bool; 2] },
    /// `diff [--rev REV]`: the working copy's changes against `rev`, or its parent revision,
    /// in the repository holding the working directory. `read_only`: no diff window writes
    /// the working-copy file.
    Changes { rev: Option<String>, read_only: bool },
    /// `diff --since OLD [-r REV]`: a jj change against its earlier version `since`,
    /// rebased onto the change's parents. Both sides are read-only.
    Interdiff { since: String, rev: Option<String> },
}

/// What a listing compared, which a listed file loads from.
#[derive(Clone)]
enum Compared {
    Changes(Against),
    /// The repository's root and the two versions.
    Interdiff {
        root: PathBuf,
        interdiff: Box<Interdiff>,
    },
}

/// What the directory window opens with: what it lists, and what its diff windows take.
pub struct DirStart {
    pub cwd: PathBuf,
    pub source: Source,
    /// How the listing and each diff window find their repository.
    pub discovery: Discovery,
    /// The window's title; a generic one without it.
    pub title: Option<String>,
    /// The comparison options each diff window takes.
    pub diff: DiffOptions,
    /// For [`Source::Interdiff`]: the files listed before the window opened, shown first.
    pub listed: Option<InterdiffListing>,
    pub settings: WindowSettings,
    /// The diff windows watch their files on disk; tests turn it off.
    pub watch: bool,
}

pub struct DirWindow {
    start: DirStart,
    close: tool_window::Close,
    fit: Fit,
    title: SharedString,
    /// The files listed; none before a listing lands.
    files: Option<Vec<ChangedFile>>,
    /// For a repository's listing: what the last listing compared.
    compared: Option<Compared>,
    listing: ListJob,
    /// The diff window open on a file.
    open: Option<AnyWindowHandle>,
    /// A file is loading for its diff window.
    loading: bool,
    /// The last error.
    notice: Notice,
    selection: pick_list::Selection,
}

/// Open the directory window on `start` and list the files. `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(start: DirStart, finish: Finish, cx: &mut App) -> Opening<DirWindow> {
    let title = start.title.as_deref().filter(|title| !title.is_empty());
    let title = title.map_or_else(strings::dirs_title, |title| escaped(title).into_owned().into());
    let opening = tool_window::open(
        tool_window::Look {
            theme: start.settings.theme,
            colours: start.settings.colours,
            text: start.settings.typography.size,
            size: gpui_kit::size(WINDOW_WIDTH.into(), WINDOW_HEIGHT.into()),
            title: Some(title.clone()),
        },
        |this: &mut DirWindow, _, cx| this.close_requested(cx),
        &finish.clone(),
        cx,
        move |focus, cx| DirWindow {
            start,
            notice: Notice::new(finish.clone(), focus.clone(), cx),
            close: tool_window::Close::new(finish),
            fit: Fit::default(),
            title,
            files: None,
            compared: None,
            listing: ListJob::Idle,
            open: None,
            loading: false,
            selection: pick_list::Selection::new(focus),
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
        view.update(cx, |this, cx| match this.start.listed.take() {
            Some(InterdiffListing { root, interdiff, files }) => {
                this.arrived_list(
                    Ok((files, Some(Compared::Interdiff { root, interdiff: Box::new(interdiff) }))),
                    cx,
                );
            }
            None => this.refresh(cx),
        });
    })
}

/// Whether a listing runs off the UI thread.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ListJob {
    Idle,
    Running,
    /// A refresh came while it ran: its result may predate that, so it lists again.
    Stale,
}

/// A listing: its files, and for a repository's listing what it compared.
type Listed = Result<(Vec<ChangedFile>, Option<Compared>), LoadError>;

/// List `source`'s files from the working directory `cwd`.
fn list(source: &Source, cwd: &Path, discovery: &Discovery) -> Listed {
    match source {
        Source::Dirs { left, right, .. } => dir_diff::changed_files(left, right, discovery.limit())
            .map(|files| (files, None))
            .map_err(LoadError::from),
        Source::Changes { rev, .. } => {
            let mut repo = discovery.find([cwd]);
            let Listing { against, files } = native::changed_files(&mut repo, rev.as_deref())?;
            Ok((files, Some(Compared::Changes(against))))
        }
        Source::Interdiff { since, rev } => {
            let InterdiffListing { root, interdiff, files } =
                native::interdiff(cwd, since, rev.as_deref(), discovery)?;
            Ok((files, Some(Compared::Interdiff { root, interdiff: Box::new(interdiff) })))
        }
    }
}

/// A listed file, loaded: its sides for the diff window, or its images decoded for the
/// image window.
pub(crate) enum LoadedFile {
    Text(Box<ToolDiff>),
    Image(DecodedPair),
}

/// The path `file` had on the left: a rename's old path or a copy's source, else its own.
fn left_path(file: &ChangedFile) -> &Path {
    match &file.change {
        Change::Renamed { from } | Change::Copied { from } => from,
        Change::Added | Change::Deleted | Change::Modified => &file.path,
    }
}

/// The path of `file` as a window shows it.
fn shown_name(file: &ChangedFile) -> String {
    strings::shown_path(&file.display_path()).into_owned()
}

/// `path` as a side's title, as the diff window titles a file.
fn path_title(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The sides for `file` of a [`Source::Interdiff`] listing: in the diff window, or in the
/// image window for an image.
pub(crate) fn load_interdiff(
    file: &ChangedFile,
    root: &Path,
    interdiff: &Interdiff,
    discovery: &Discovery,
) -> Result<LoadedFile, LoadError> {
    let from = left_path(file);
    if file.content == Content::Image {
        let bytes = native::interdiff_bytes(root, interdiff, from, &file.path, discovery)?;
        let pair = interdiff_images(interdiff, bytes, shown_name(file));
        return Ok(LoadedFile::Image(pair.decode()));
    }
    let texts = native::load_interdiff(root, interdiff, from, &file.path, discovery)?;
    // A conflict opens as a merge only where it and its resolution sit at one path.
    let merge =
        (from == file.path).then(|| interdiff_source(root.join(&file.path), interdiff, discovery));
    Ok(LoadedFile::Text(Box::new(interdiff_diff(interdiff, texts, shown_name(file), merge))))
}

/// The sides for the text `file` of `interdiff`, with the right side in the file `result` for
/// the user to edit. Gives the bytes that it wrote there too.
pub(crate) fn load_draft(
    file: &ChangedFile,
    root: &Path,
    interdiff: &Interdiff,
    result: &Path,
    discovery: &Discovery,
) -> Result<(LoadedFile, Vec<u8>), LoadError> {
    let from = left_path(file);
    let [_, new] = native::interdiff_bytes(root, interdiff, from, &file.path, discovery)?;
    let new = new.unwrap_or_default();
    std::fs::write(result, &new).map_err(LoadError::TemporaryFile)?;
    let texts = native::load_interdiff(root, interdiff, from, &file.path, discovery)?;
    let diff = interdiff_diff(interdiff, texts, shown_name(file), None);
    let title = diff.right.origin.name().into_owned();
    let origin = Origin::Draft { path: result.to_owned(), title };
    let right = DiffFile { origin, read_only: false, ..diff.right };
    Ok((LoadedFile::Text(Box::new(ToolDiff { right, ..diff })), new))
}

/// The image window's sides for an interdiff's image: titled as [`interdiff_diff`] titles
/// them.
fn interdiff_images(
    interdiff: &Interdiff,
    [old, new]: [Option<Vec<u8>>; 2],
    shown: String,
) -> ImagePair {
    let change = change_of(interdiff);
    let side = |bytes: Option<Vec<u8>>, title: String| match bytes {
        Some(bytes) => ImageSide { title, bytes: Some(bytes) },
        None => ImageSide { title: strings::no_file(&shown), bytes: None },
    };
    let left = side(old, old_title(interdiff));
    let right = side(new, strings::interdiff_side(change, &interdiff.new_info.commit, false));
    ImagePair { title: shown, sides: [left, right] }
}

/// Where the stored conflicts of a `diff --since` diff of `file` come from (spec §7.5.4).
pub(crate) fn interdiff_source(
    file: PathBuf,
    interdiff: &Interdiff,
    discovery: &Discovery,
) -> MergeSource {
    let later = interdiff.new.clone();
    let pair = ConflictPair::Interdiff(Box::new(interdiff.clone()));
    MergeSource::versions(file, Some(pair), later, discovery)
}

/// The change both versions belong to, as titles name it.
fn change_of(interdiff: &Interdiff) -> &str {
    interdiff.new_info.change_id.as_deref().unwrap_or(&interdiff.new_info.commit)
}

/// The title of the left side.
fn old_title(interdiff: &Interdiff) -> String {
    let version = |rebased| {
        strings::interdiff_side(change_of(interdiff), &interdiff.old_info.commit, rebased)
    };
    match interdiff.side {
        OldSide::Version => version(false),
        OldSide::Rebased => version(true),
        OldSide::Parents => strings::value_name(ConvergeValue::Parents).to_string(),
    }
}

/// The directory window's title for `diff --since` (spec §7.5.4).
pub(crate) fn interdiff_title(interdiff: &Interdiff) -> String {
    strings::interdiff_title(change_of(interdiff), &interdiff.old_info.commit)
}

/// A `diff --since` diff window's sides (spec §7.5.4): the file in the earlier version,
/// rebased, on the left and in the change on the right, both read-only, their conflicts
/// opening as a merge from `merge`. A side without the file opens empty.
pub(crate) fn interdiff_diff(
    interdiff: &Interdiff,
    [old, new]: [Option<Text>; 2],
    shown: String,
    merge: Option<MergeSource>,
) -> ToolDiff {
    let change = change_of(interdiff);
    let side = |text: Option<Text>, title: String| match text {
        Some(text) => DiffFile::revision(text, title),
        None => DiffFile::revision(Text::from_utf8(String::new()), strings::no_file(&shown)),
    };
    let left = side(old, old_title(interdiff));
    let right = side(new, strings::interdiff_side(change, &interdiff.new_info.commit, false));
    ToolDiff {
        left,
        right,
        origins: None,
        kind: Some(vcs::RepoKind::Jj),
        title: Some(shown),
        temporary: None,
        merge,
    }
}

/// Open the window of a file a list window loaded: the diff window, with the list's
/// comparison options and settings, which `watch` makes watch its files on disk, or the
/// image window.
pub(crate) fn open_loaded(
    loaded: LoadedFile,
    diff: DiffOptions,
    base: WindowSettings,
    watch: bool,
    finish: Finish,
    cx: &mut App,
) -> conflict_view::Opening {
    match loaded {
        LoadedFile::Text(loaded) => open_diff(*loaded, diff, base, watch, finish, cx),
        LoadedFile::Image(pair) => {
            let opening = image_window::open(pair, &base, finish, cx);
            cx.spawn(async move |_| {
                opening.await.map(|(window, view)| (window, Opened::Image(view)))
            })
        }
    }
}

/// Open the diff window on a file a list window loaded, with the list's comparison options
/// and settings; `watch` makes it watch its files on disk.
pub(crate) fn open_diff(
    loaded: ToolDiff,
    diff: DiffOptions,
    base: WindowSettings,
    watch: bool,
    finish: Finish,
    cx: &mut App,
) -> conflict_view::Opening {
    let ToolDiff { left, right, origins, kind, title, temporary, merge } = loaded;
    let settings = DiffSettings {
        watch,
        temporary,
        merge: merge.map(|source| Box::new(ConflictMerge::new(source, base.clone()))),
        ..crate::form::diff_settings(title, diff, base, origins, kind)
    };
    conflict_view::open(left, right, settings, finish, cx)
}

/// The sides for `file` of a [`Source::Changes`] listing: the file at the listing's
/// revision on the left, read-only, and the working-copy file on the right, which saves
/// unless `read_only`. A file deleted on
/// disk opens an empty, read-only right side. An image opens in the image window.
fn load_changed(
    file: &ChangedFile,
    against: &Against,
    read_only: bool,
    discovery: &Discovery,
) -> Result<LoadedFile, LoadError> {
    let shown = shown_name(file);
    let mut repo = discovery.find([against.root.as_path()]);
    let from = left_path(file);
    if file.content == Content::Image {
        let left = native::listed_bytes(&mut repo, against, from)?;
        let at = LeftAt { revision: Revision::Named(against.rev.clone()), exists: left.is_some() };
        let left = ImageSide { title: strings::revision_title(&at), bytes: left };
        let path = against.root.join(&file.path);
        let right = match file.change {
            Change::Deleted => ImageSide { title: strings::no_file(&shown), bytes: None },
            Change::Added | Change::Modified | Change::Renamed { .. } | Change::Copied { .. } => {
                let bytes = merge_session::read_bytes(&path, discovery.limit())?;
                ImageSide { title: path_title(&path), bytes: Some(bytes) }
            }
        };
        return Ok(LoadedFile::Image(ImagePair { title: shown, sides: [left, right] }.decode()));
    }
    let mut loaded = native::load_listed(&mut repo, against, from, &file.path)?;
    let path = loaded.right.clone();
    // A conflict opens as a merge only where it and its resolution sit at one path, in a file.
    let conflict = loaded.conflict.take().filter(|_| file.change == Change::Modified);
    let merge = MergeSource::beside_right(path.clone(), conflict, discovery);
    let (left, right) = match file.change {
        Change::Deleted => {
            let empty = Text::from_utf8(String::new());
            let left = DiffFile::revision(loaded.left, strings::revision_title(&loaded.left_at));
            (left, DiffFile::revision(empty, strings::no_file(&shown)))
        }
        Change::Added | Change::Modified | Change::Renamed { .. } | Change::Copied { .. } => {
            crate::form::native_sides(loaded, repo.discovery().limit(), read_only)?
        }
    };
    let kind = repo.kind();
    let rev = against.pinned().map(|rev| vcs::RevSpec::Expr(rev.to_owned()));
    let origins = DiffLookup::Native { path, rev, repo: Handoff::new(repo) };
    Ok(LoadedFile::Text(Box::new(ToolDiff {
        left,
        right,
        origins: Some(origins),
        kind,
        title: Some(shown),
        temporary: None,
        merge,
    })))
}

/// The sides for `file`, below `start`'s directories. A side without the file opens empty
/// and read-only. An image opens in the image window.
fn load_file(
    file: &ChangedFile,
    [left, right]: [PathBuf; 2],
    readonly: [bool; 2],
    cwd: PathBuf,
    discovery: &Discovery,
) -> Result<LoadedFile, LoadError> {
    let shown = shown_name(file);
    let absent = || Some(strings::no_file(&shown));
    let absent = match &file.change {
        Change::Added => [absent(), None],
        Change::Deleted => [None, absent()],
        Change::Modified | Change::Renamed { .. } | Change::Copied { .. } => [None, None],
    };
    let paths = [left.join(left_path(file)), right.join(&file.path)];
    if file.content == Content::Image {
        let sides = read_images(&paths, &absent, discovery)?;
        return Ok(LoadedFile::Image(ImagePair { title: shown, sides }.decode()));
    }
    let repo = discovery.of_diff_tool(Some(&cwd), &paths[1]);
    let pair = ToolPair { paths, absent, readonly };
    Ok(LoadedFile::Text(Box::new(crate::form::tool_diff(
        pair,
        [None, None],
        // The line origins look for this path, so it keeps its `/`. The window shows it with
        // the separator of the platform.
        Some(file.display_path()),
        repo,
        cwd,
    )?)))
}

/// The image at each of `paths`, or for a side with an `absent` title, no image.
pub(crate) fn read_images(
    paths: &[PathBuf; 2],
    absent: &[Option<String>; 2],
    discovery: &Discovery,
) -> Result<[ImageSide; 2], merge_session::SessionError> {
    let [left, right] = [0, 1].map(|side| match &absent[side] {
        Some(title) => Ok(ImageSide { title: title.clone(), bytes: None }),
        None => merge_session::read_bytes(&paths[side], discovery.limit())
            .map(|bytes| ImageSide { title: path_title(&paths[side]), bytes: Some(bytes) }),
    });
    Ok([left?, right?])
}

impl DirWindow {
    /// The files listed, by path.
    #[must_use]
    pub fn files(&self) -> &[ChangedFile] {
        self.files.as_deref().unwrap_or_default()
    }

    /// The diff window open on a file, if any.
    #[must_use]
    pub fn diff_window(&self) -> Option<AnyWindowHandle> {
        self.open
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.notice.text()
    }

    /// List the files again, off the UI thread; once the running listing lands if one runs.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.listing != ListJob::Idle {
            self.listing = ListJob::Stale;
            return;
        }
        self.listing = ListJob::Running;
        let (source, cwd) = (self.source_owned(), self.start.cwd.clone());
        let discovery = self.start.discovery.clone();
        let Some(listed) =
            self.close.finish().read_repository(cx, move || list(&source, &cwd, &discovery))
        else {
            return;
        };
        tool_window::receive(listed, Self::arrived_list, cx);
        cx.notify();
    }

    /// A copy of the source for a job off the UI thread.
    fn source_owned(&self) -> Source {
        match &self.start.source {
            Source::Dirs { left, right, readonly } => {
                Source::Dirs { left: left.clone(), right: right.clone(), readonly: *readonly }
            }
            Source::Changes { rev, read_only } => {
                Source::Changes { rev: rev.clone(), read_only: *read_only }
            }
            Source::Interdiff { since, rev } => {
                Source::Interdiff { since: since.clone(), rev: rev.clone() }
            }
        }
    }

    fn arrived_list(&mut self, listed: Listed, cx: &mut Context<Self>) {
        let stale = self.listing == ListJob::Stale;
        self.listing = ListJob::Idle;
        if self.end_if_closing(cx) {
            if let Err(error) = &listed {
                tracing::warn!(%error, "listing failed as the window closed; the run ends anyway");
            }
            return;
        }
        if stale {
            return self.refresh(cx);
        }
        match listed {
            Ok((files, compared)) => {
                // The selection follows its file by path; it goes when the file drops out.
                let old = self.files.as_deref().unwrap_or_default();
                self.selection.follow(|ix| {
                    let old = old.get(ix)?;
                    files.iter().position(|file| file.path == old.path)
                });
                self.files = Some(files);
                self.compared = compared;
                self.notice.set(None);
            }
            Err(error) => self.notice.set(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Open file `file` in the diff window, loaded off the UI thread. While a diff window is
    /// open, bring it forward instead. A file that does not open does nothing.
    fn open_file(&mut self, file: usize, cx: &mut Context<Self>) {
        if tool_window::raise(self.open, cx) {
            return;
        }
        let Some(listed) = self.files().get(file).filter(|file| file.opens()).cloned() else {
            return;
        };
        if self.loading {
            return;
        }
        let discovery = self.start.discovery.clone();
        let finish = self.close.finish().clone();
        let loaded = match (self.source_owned(), self.compared.clone()) {
            (Source::Dirs { left, right, readonly }, _) => {
                let cwd = self.start.cwd.clone();
                finish.read_repository(cx, move || {
                    load_file(&listed, [left, right], readonly, cwd, &discovery)
                })
            }
            (source, Some(Compared::Changes(against))) => {
                let read_only = matches!(source, Source::Changes { read_only: true, .. });
                finish.read_repository(cx, move || {
                    load_changed(&listed, &against, read_only, &discovery)
                })
            }
            (_, Some(Compared::Interdiff { root, interdiff })) => finish
                .read_repository(cx, move || {
                    load_interdiff(&listed, &root, &interdiff, &discovery)
                }),
            (Source::Changes { .. } | Source::Interdiff { .. }, None) => return,
        };
        let Some(loaded) = loaded else { return };
        self.loading = true;
        tool_window::receive(loaded, Self::arrived_file, cx);
        cx.notify();
    }

    fn arrived_file(&mut self, loaded: Result<LoadedFile, LoadError>, cx: &mut Context<Self>) {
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
                self.notice.set(Note::failed(&error));
                return cx.notify();
            }
        };
        let (diff, base) = (self.start.diff.clone(), self.start.settings.clone());
        self.loading = true;
        let finish = self.close.child_finish(cx.weak_entity(), |this, _, cx| this.compared(cx));
        let opening = open_loaded(loaded, diff, base, self.start.watch, finish.clone(), cx);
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

    /// The open diff window finished: close it and list the files again.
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
        self.listing != ListJob::Idle || self.loading
    }

    /// End the run when a close waits and no job runs: a loaded file opens no window.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), ExitCode::Resolved, cx)
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let len = self.files().len();
        self.selection.step(step, len, Some);
        cx.notify();
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.selection.selected() {
            self.open_file(file, cx);
        }
    }

    fn render_files(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        self.files().iter().enumerate().map(|(ix, file)| {
            let state = State {
                selected: self.selection.is_selected(ix),
                disabled: !file.opens(),
                ..State::default()
            };
            pick_list::row(file_id(ix), &strings::dir_file(file), state, cx).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.selection.select(ix);
                    this.open_file(ix, cx);
                },
            ))
        })
    }
}

impl Render for DirWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let summary = self.files.as_ref().map(|files| {
            match &self.compared {
                Some(Compared::Changes(against)) => {
                    strings::dirs_summary(files.len(), Some(&against.rev))
                }
                Some(Compared::Interdiff { interdiff, .. }) => {
                    strings::interdiff_summary(files.len(), &interdiff.old_info.commit)
                }
                None => strings::dirs_summary(files.len(), None),
            }
            .into()
        });
        let empty = (self.files.as_ref().is_some_and(Vec::is_empty)
            && self.listing == ListJob::Idle)
            .then(|| pick_list::note(EMPTY_ID, strings::dirs_empty(), muted));
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.listing != ListJob::Idle,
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
            this.update(cx, DirWindow::close_requested).unwrap_or(true)
        })
        .children(tool_window::status(NOTE_ID, self.notice.line(), cx))
        .child(
            tool_window::body().child(pick_list::with_scrollbar(
                LIST_ID,
                self.selection
                    .render(LIST_ID, Self::step, Self::activate, cx)
                    .children(self.render_files(cx))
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
