//! The GUI forms of the command line (spec §6.1): load the inputs, then open the window.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use crate::image_window::{ImagePair, ImageSide};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, Task, px};
use merge_config::settings::{DiffLayout, Settings as Stored};
use merge_content::ByteLimit;
use merge_core::diff::DiffOptions;
use merge_core::document::{MergeDocument, MergeOptions, OutputEnding};
use merge_core::text::{DecodeError, Text};
use merge_session::MergeRules;
use merge_session::diff_tool::{self, Access, Tool, ToolPair, ToolSide};
use merge_session::edit::Target;
use merge_session::edit_tree::{Tree, TreeError};
use merge_session::env::Env;
use merge_session::invocation::{
    Absorb, Converge, DiffSince, Edit, Evolog, History, Merge, Resolve, Select, Split, Stack,
    Window,
};
use merge_session::jj_native::Listing;
use merge_session::native::{InterdiffFile, NativeError};
use merge_session::replay::{self, ListedBy};
use merge_session::repository::{Discovery, Handoff, RunRepository};
use merge_session::resolve::{Destination, ResolveError, Snapshot};
use merge_session::semantics::Caller;
use merge_session::{SessionError, WindowForm};
use merge_view::status::FileNames;
use vcs::{CommitId, RepoKind, RevSpec, WriteQueue};

use crate::absorb_window::{self, AbsorbStart, Handed};
use crate::conflict_view::Opened;
use crate::converge_window::{self, ConvergeStart};
use crate::diff_window::{
    Chrome, Compared, ConflictHelp, ConflictMerge, DiffFile, DiffLookup, DiffSettings, DiffWindow,
    MergeSource, Origin, Resolver,
};
use crate::dir_window::{self, DirStart, Source};
use crate::evolog_window::{self, EvologStart};
use crate::history_window::{self, HistoryStart};
use crate::measure::{self, Measure, Measured};
use crate::resolve_queue::{self, Queue};
use crate::split_window::{self, Proposal, SplitStart};
use crate::stack_window::{self, StackStart};
use crate::tree_window::{self, TreeStart};
use crate::whole_window::{self, WholeStart};
use crate::window::{OpenError, Opening, OriginLookup, Watching, WindowSettings};
use crate::{ExitCode, Finish, Typography, open_dialog, strings};

/// Why the window of a form did not open.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FormError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Tree(#[from] TreeError),
    #[error(transparent)]
    Native(#[from] NativeError),
    #[error(transparent)]
    Decode(#[from] DecodeError),
    #[error(transparent)]
    Resolve(#[from] ResolveError),
    /// The form names no file or change to open.
    #[error("{0}")]
    Empty(&'static str),
    #[error(transparent)]
    Open(#[from] OpenError),
}

/// Where the window of a form sends its results.
pub(crate) struct Outlet {
    pub finish: Finish,
    /// Takes the report of each write, which the command line prints on stdout.
    pub report: Rc<dyn Fn(&str)>,
}

/// The open of a loaded form's window. It gives the window, or none for a form that opens a
/// window for each file in turn.
pub(crate) type Opener =
    Box<dyn FnOnce(Outlet, &mut App) -> Task<Result<Option<AnyWindowHandle>, OpenError>> + Send>;

/// A form after its inputs loaded.
pub(crate) enum Loaded {
    /// The form has nothing to show, and ends with this code.
    Ended(ExitCode),
    Window(Opener),
}

/// The form's window, which `open` opens.
fn window<V: 'static>(
    open: impl FnOnce(Outlet, &mut App) -> Opening<V> + Send + 'static,
) -> Loaded {
    Loaded::Window(Box::new(move |outlet, cx| {
        let opening = open(outlet, cx);
        cx.spawn(async move |_| opening.await.map(|(window, _)| Some(window)))
    }))
}

/// Open the window of `form` in the application `cx`, which runs already. The inputs load off
/// the UI thread. The task gives the window, or none when the form has nothing to show or
/// opens a window for each file in turn. Keep or detach the task: a drop stops the open.
/// To close a window that is open at the drop, use [`Finish::close_unless_claimed`].
///
/// `watching` tells whether the windows watch their files on disk.
/// `finish` gets the code of the form's end, once, after its window closes. `report` gets the
/// report of each write. The key bindings and the language of `form`'s settings have no
/// effect: they belong to the application.
///
/// # Errors
///
/// The task fails with [`FormError`] when an input does not load or the platform refuses the
/// window. `finish` then does not run.
pub fn open_form(
    form: WindowForm,
    watching: Watching,
    finish: Finish,
    report: impl Fn(&str) + 'static,
    cx: &mut App,
) -> Task<Result<Option<AnyWindowHandle>, FormError>> {
    let loading = cx.background_spawn(async move { load(form, watching, None) });
    open_loaded(loading, finish, report, cx)
}

/// Open the read-only diff window of one file at two revisions, in the application `cx`, which
/// runs already. Two images open the image window. The task and `finish` operate as those of
/// [`open_form`]. A bad line of the settings file, `errors`, shows in the banner of the window.
/// A read of the repository can merge concurrent operations, which waits for its turn in
/// `write_queue`.
///
/// # Errors
///
/// The task fails with [`FormError::Decode`] when a side is neither text nor an image beside an
/// image, and with [`FormError::Open`] when the platform refuses the window.
pub fn open_versions(
    versions: FileVersions,
    settings: Stored,
    errors: Vec<String>,
    write_queue: Option<Arc<dyn WriteQueue>>,
    finish: Finish,
    cx: &mut App,
) -> Task<Result<Option<AnyWindowHandle>, FormError>> {
    let loading = cx.background_spawn(async move {
        let discovery = Discovery::default().with_write_queue(write_queue);
        load_versions(versions, &settings, errors, discovery)
    });
    open_loaded(loading, finish, |_| {}, cx)
}

/// Open the window that `loading` gives.
fn open_loaded(
    loading: Task<Result<Loaded, FormError>>,
    finish: Finish,
    report: impl Fn(&str) + 'static,
    cx: &mut App,
) -> Task<Result<Option<AnyWindowHandle>, FormError>> {
    cx.spawn(async move |cx| match loading.await? {
        Loaded::Ended(code) => {
            cx.update(|cx| finish.call(code, cx));
            Ok(None)
        }
        Loaded::Window(open) => {
            let outlet = Outlet { finish: finish.closing(), report: Rc::new(report) };
            Ok(cx.update(|cx| open(outlet, cx)).await?)
        }
    })
}

/// Load the inputs of `form`. It blocks on files and repositories. A merge or diff window
/// opens with the config file's bad lines in its banner. `measured` is the start of a run that
/// `TRIAD_MEASURE` can measure (DESIGN.md §A6.7).
pub(crate) fn load(
    form: WindowForm,
    watching: Watching,
    measured: Option<Instant>,
) -> Result<Loaded, FormError> {
    let WindowForm {
        window,
        settings: stored,
        settings_errors: errors,
        cwd,
        repo,
        listing,
        journal_dir,
    } = form;
    let base = WindowSettings {
        cwd: cwd.clone(),
        watch_output: watching,
        journal_dir,
        ..window_settings(&stored)
    };
    let dir = cwd.as_deref();
    match window {
        Window::Merge(merge) => load_merge(merge, repo, base, errors, measured),
        Window::Edit(edit) => load_edit(&edit, &repo, base, errors),
        Window::Select { select, .. } => load_select(&select, listing, &repo, base, errors),
        Window::SelectParts(_) => load_parts(listing, &repo, base, errors),
        Window::Resolve(resolve) => load_resolve(resolve, repo, base, errors),
        Window::OpenDialog => Ok(load_open_dialog(&repo, base)),
        Window::Diff(diff) => load_diff(diff, repo, base, errors, measured),
        Window::DiffDirs(diff) => {
            let source = Source::Dirs {
                left: diff.left,
                right: diff.right,
                readonly: [diff.readonly_left, diff.readonly_right],
            };
            let start = dir_start(source, diff.title, diff.diff, &repo, base);
            Ok(dirs_window(start))
        }
        Window::DiffChanges { rev, diff, title, read_only } => {
            let source = Source::Changes { rev, read_only };
            Ok(dirs_window(dir_start(source, title, diff, &repo, base)))
        }
        Window::DiffNative { path, rev, op, last_change, diff, title, headings, read_only } => {
            let window =
                NativeDiff { path, rev, op, last_change, diff, title, headings, read_only };
            load_native_diff(window, repo, base, errors)
        }
        Window::History(history) => Ok(load_history(history, listing, &repo, base)),
        Window::Evolog(evolog) => {
            let diff = stored.two_way();
            Ok(load_evolog(evolog, listing, &repo, diff, base))
        }
        Window::DiffSince(since) => load_diff_since(since, listing, &repo, base, errors),
        Window::Converge(converge) => {
            let diff = stored.two_way();
            Ok(load_converge(converge, listing, &repo, diff, base))
        }
        Window::Stack(stack) => Ok(load_stack(stack, listing, &repo, base)),
        Window::Absorb(absorb) => Ok(load_absorb(absorb, listing, &repo, working_dir(dir), base)),
        Window::Split(split) => Ok(load_split(split, listing, &repo, working_dir(dir), base)),
    }
}

/// `BASE LEFT RIGHT -o OUTPUT` (spec §6.1): the merge window on the three files.
fn load_merge(
    merge: Merge,
    repo: RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    measured: Option<Instant>,
) -> Result<Loaded, FormError> {
    let measure = measure(Measured::Merge, measured, strings::PROGRAM);
    let language = merge.language();
    let doc = merge_session::load(&merge.files, merge.options, merge.labels, language, base.limit)?;
    if let Some(started) = measured.filter(|_| measure.is_some()) {
        let loaded = measure::span("load and merge", started.elapsed());
        eprintln!("{}: {loaded}", strings::MEASURE);
    }
    if let Some(token) = &merge.listed_at {
        replay::check_listing(&doc, token, ListedBy::Inspect)?;
    }
    let proposed = proposed(&doc, merge.commands.as_deref(), base.limit)?;
    let (files, dir, title) = (&merge.files, base.cwd.as_deref(), merge.title.as_deref());
    let settings = WindowSettings {
        repo: repo.kind(),
        journal_name: Some(
            Caller::new(&repo, dir, Some(&merge.output)).journal_name(&merge.output, title),
        ),
        origins: Some(origin_lookup(dir, &merge.output, title, repo)),
        title: merge.title,
        destination: Some(Destination::file_at(merge.output)),
        measure,
        file_names: FileNames::three_way(&files.base, &files.left, &files.right),
        proposed,
        ..base
    };
    Ok(merge_window(doc, settings, errors))
}

/// The measure that `TRIAD_MEASURE` asks of `window`, for a run that started at `started`.
/// `name` leads the message about a bad value.
fn measure(window: Measured, started: Option<Instant>, name: &str) -> Option<Measure> {
    Measure::from_env(window, started?).unwrap_or_else(|error| {
        eprintln!("{name}: {error}; measuring nothing");
        None
    })
}

/// The dialog that asks for the files of a merge or a diff (spec §6.1).
fn load_open_dialog(repo: &RunRepository, base: WindowSettings) -> Loaded {
    let discovery = repo.discovery().clone();
    let watch = base.watch_output.is_on();
    window(move |outlet, cx| open_dialog::open(base, discovery, watch, outlet.finish, cx))
}

/// `edit LEFT RIGHT OUTPUT` (spec §6.1): the merge window, choosing which changes to keep, or
/// the whole-file window for a path with no lines.
fn load_edit(
    edit: &Edit,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> Result<Loaded, FormError> {
    let cwd = working_dir(base.cwd.as_deref());
    if merge_session::edit_tree::is_tree(edit, &cwd) {
        return load_edit_tree(edit, &cwd, repo, base, errors);
    }
    Ok(match merge_session::edit::load(edit, &cwd, base.limit)? {
        Some((_, target)) if target.whole() => {
            let title = merge_session::edit::title(edit, &cwd)
                .unwrap_or_else(|| target.output().display().to_string());
            let start = WholeStart {
                title,
                target,
                theme: base.theme,
                colours: base.colours,
                text: base.typography.size,
            };
            window(move |outlet, cx| whole_window::start(start, outlet.finish, cx))
        }
        Some((doc, target)) => {
            let settings = edit_settings(edit, &doc, target, &cwd, repo, base);
            merge_window(doc, settings, errors)
        }
        None => Loaded::Ended(ExitCode::Resolved),
    })
}

/// The settings of `edit`'s window in the run's repository `repo`. Each line keeps its own
/// ending, so a change kept or dropped gives back its file's bytes. jj's temporary files name
/// no revision, so the window has no line origins.
fn edit_settings(
    edit: &Edit,
    doc: &MergeDocument,
    target: Target,
    cwd: &Path,
    repo: &RunRepository,
    base: WindowSettings,
) -> WindowSettings {
    let root = repo.found().map(|repo| repo.root.as_path());
    let notice = merge_session::edit::holds_markers(doc).then(strings::selection_markers);
    WindowSettings {
        notice,
        repo: repo.kind(),
        journal_name: Some(merge_session::edit::journal_name(edit, cwd, root)),
        title: merge_session::edit::title(edit, cwd),
        destination: Some(Destination::Selection(target)),
        line_ending: OutputEnding::Keep,
        ..base
    }
}

/// `edit LEFT_DIR RIGHT_DIR OUTPUT_DIR` (spec §6.1): the window that lists the changed files.
fn load_edit_tree(
    edit: &Edit,
    cwd: &Path,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> Result<Loaded, FormError> {
    let tree = Tree::read(edit.clone(), base.limit)?;
    if tree.entries().is_empty() {
        return Ok(Loaded::Ended(ExitCode::Resolved));
    }
    let root = repo.found().map(|repo| repo.root.as_path());
    let journal_name = merge_session::edit::journal_name(edit, cwd, root);
    let settings =
        WindowSettings { title: edit.title.clone(), journal_name: Some(journal_name), ..base };
    let start = TreeStart { tree, repo: repo.kind(), settings, errors, proposed: BTreeMap::new() };
    Ok(window(move |outlet, cx| tree_window::start(start, outlet.finish, cx)))
}

/// `stage`, `unstage` and `discard` (spec §7.6): the window that lists the changed files.
fn load_select(
    select: &Select,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> Result<Loaded, FormError> {
    let Some(selection) = listing.and_then(Listing::selection) else {
        return Err(FormError::Empty("the selection has no changes to open"));
    };
    let start = tree_window::git_start(select.action, selection, repo, base, errors);
    Ok(window(move |outlet, cx| tree_window::start(start, outlet.finish, cx)))
}

/// The choice among the changes of a jj commit (spec §7.5.8).
fn load_parts(
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> Result<Loaded, FormError> {
    let Some(selection) = listing.and_then(Listing::parts) else {
        return Err(FormError::Empty("the commit has no changes to open"));
    };
    let start = tree_window::parts_start(selection, repo, base, errors);
    Ok(window(move |outlet, cx| tree_window::start(start, outlet.finish, cx)))
}

/// `diff [PATH] --since OLD [-r REV]` (spec §7.5.4): with a path, the diff window on the
/// file's two versions; without, the directory window on `listing`'s files.
fn load_diff_since(
    since: DiffSince,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> Result<Loaded, FormError> {
    let DiffSince { path, since, rev, diff, title } = since;
    if path.is_some() {
        let Some(InterdiffFile { root, interdiff, path, texts }) =
            listing.and_then(Listing::interdiff_file)
        else {
            return Err(FormError::Empty("diff --since has no file to open"));
        };
        let shown = path.to_string();
        let file = root.join(path.as_std_path());
        let source = dir_window::interdiff_source(file, &interdiff, repo.discovery());
        let ToolDiff { left, right, origins, kind, title: shown, temporary: _, merge } =
            dir_window::interdiff_diff(&interdiff, texts, shown, Some(source));
        let settings = DiffSettings {
            merge: merge.map(|source| Box::new(ConflictMerge::new(source, base.clone()))),
            ..diff_settings(title.or(shown), diff, base, origins, kind)
        };
        return Ok(diff_window_of(left, right, settings, errors));
    }
    let listed = listing.and_then(Listing::interdiff);
    let title =
        title.or_else(|| listed.as_ref().map(|l| dir_window::interdiff_title(&l.interdiff)));
    let start =
        DirStart { listed, ..dir_start(Source::Interdiff { since, rev }, title, diff, repo, base) };
    Ok(dirs_window(start))
}

/// The directory window on `source`, listing its files once it opens.
fn dir_start(
    source: Source,
    title: Option<String>,
    diff: DiffOptions,
    repo: &RunRepository,
    base: WindowSettings,
) -> DirStart {
    DirStart {
        cwd: working_dir(base.cwd.as_deref()),
        source,
        discovery: repo.discovery().clone(),
        title,
        diff,
        listed: None,
        watch: base.watch_output.is_on(),
        settings: base,
    }
}

/// Open the directory window on `start`.
fn dirs_window(start: DirStart) -> Loaded {
    window(move |outlet, cx| dir_window::start(start, outlet.finish, cx))
}

/// The history window on `history`'s file, whose diff windows watch their files, showing
/// `listing` first when it is the history's.
fn load_history(
    history: History,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
) -> Loaded {
    let start = HistoryStart {
        cwd: working_dir(base.cwd.as_deref()),
        path: history.path,
        limit: history.limit,
        listed: listing.and_then(Listing::history),
        discovery: repo.discovery().clone(),
        watch: base.watch_output.is_on(),
        settings: base,
    };
    window(move |outlet, cx| history_window::start(start, outlet.finish, cx))
}

/// The evolog window on `evolog`'s change, whose directory windows compare with `diff`,
/// showing `listing` first when it is the evolog's.
fn load_evolog(
    evolog: Evolog,
    listing: Option<Listing>,
    repo: &RunRepository,
    diff: DiffOptions,
    base: WindowSettings,
) -> Loaded {
    let start = EvologStart {
        cwd: working_dir(base.cwd.as_deref()),
        rev: evolog.rev,
        limit: evolog.limit,
        listed: listing.and_then(Listing::evolog),
        diff,
        watch: base.watch_output.is_on(),
        settings: base,
        discovery: repo.discovery().clone(),
    };
    window(move |outlet, cx| evolog_window::start(start, outlet.finish, cx))
}

/// The converge window on the search space of `converge`, whose diff windows compare with
/// `diff`, showing `listing` first when it is the divergent changes'.
fn load_converge(
    converge: Converge,
    listing: Option<Listing>,
    repo: &RunRepository,
    diff: DiffOptions,
    base: WindowSettings,
) -> Loaded {
    let start = ConvergeStart {
        cwd: working_dir(base.cwd.as_deref()),
        revsets: converge.revsets,
        options: converge.options,
        review: converge.review,
        listed: listing.and_then(Listing::converge),
        diff,
        watch: base.watch_output.is_on(),
        settings: base,
        discovery: repo.discovery().clone(),
    };
    window(move |outlet, cx| {
        let Outlet { finish, report } = outlet;
        converge_window::start(start, move |text| report(text), finish, cx)
    })
}

/// The absorb window on `absorb`'s paths and `--into`, from the working directory `cwd`,
/// whose hunks' lines take `settings`' font and colours, showing `listing` first when it is
/// the hunks'.
fn load_absorb(
    mut absorb: Absorb,
    listing: Option<Listing>,
    repo: &RunRepository,
    cwd: PathBuf,
    settings: WindowSettings,
) -> Loaded {
    let start = AbsorbStart {
        cwd,
        paths: absorb.paths,
        into: absorb.into,
        from: absorb.from,
        listed: listing.and_then(Listing::absorb),
        json: absorb.review.as_ref().is_some_and(|review| review.json),
        notes: absorb
            .review
            .as_mut()
            .map_or_else(Vec::new, |review| std::mem::take(&mut review.notes)),
        handed: absorb.review.map(|review| Handed {
            commits: review.commits,
            placement: review.placement,
            from_before_write: None,
        }),
        settings,
        discovery: repo.discovery().clone(),
    };
    window(move |outlet, cx| {
        let Outlet { finish, report } = outlet;
        absorb_window::start(start, move |text| report(text), finish, cx)
    })
}

/// The split window on `split`'s paths, from the working directory `cwd`, whose changes'
/// lines take `settings`' font and colours, showing `listing` first when it is the changes'.
fn load_split(
    split: Split,
    listing: Option<Listing>,
    repo: &RunRepository,
    cwd: PathBuf,
    settings: WindowSettings,
) -> Loaded {
    let start = SplitStart {
        cwd,
        rev: split.rev,
        paths: split.paths,
        listed: listing.and_then(Listing::split),
        json: split.review.as_ref().is_some_and(|review| review.json),
        proposal: split.review.map(|review| Proposal {
            commits: review.commits,
            placement: review.placement,
            notes: review.notes,
        }),
        settings,
        discovery: repo.discovery().clone(),
    };
    window(move |outlet, cx| {
        let Outlet { finish, report } = outlet;
        split_window::start(start, move |text| report(text), finish, cx)
    })
}

/// The stack window on `stack`'s revset, whose merge windows read with the run's jj config,
/// showing `listing` first when it is the commits'.
fn load_stack(
    stack: Stack,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
) -> Loaded {
    let start = StackStart {
        cwd: working_dir(base.cwd.as_deref()),
        revset: stack.revset,
        options: stack.options,
        listed: listing.and_then(Listing::stack),
        discovery: repo.discovery().clone(),
        settings: base,
    };
    window(move |outlet, cx| stack_window::start(start, outlet.finish, cx))
}

/// `diff LEFT RIGHT` on two files (spec §6.1): the image window on two images, else the
/// diff window.
fn load_diff(
    diff: merge_session::invocation::Diff,
    repo: RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    measured: Option<Instant>,
) -> Result<Loaded, FormError> {
    let read = match read_diff(&diff, repo.discovery())? {
        DiffInput::Images(pair) => {
            let pair = pair.decode();
            return Ok(window(move |outlet, cx| {
                crate::image_window::open(pair, &base, outlet.finish, cx)
            }));
        }
        DiffInput::Other(read) => read,
    };
    let cwd = working_dir(base.cwd.as_deref());
    let pair = ToolPair {
        paths: [diff.left, diff.right],
        absent: [None, None],
        readonly: [diff.readonly_left, diff.readonly_right],
    };
    let ToolDiff { left, right, origins, kind, title, temporary, merge: _ } =
        tool_diff(pair, read, diff.title, repo, cwd)?;
    let measure = measure(Measured::Diff, measured, strings::MEASURE);
    let settings =
        DiffSettings { temporary, measure, ..diff_settings(title, diff.diff, base, origins, kind) };
    Ok(diff_window_of(left, right, settings, errors))
}

/// The two files of `diff LEFT RIGHT`, each read one time: a pipe gives its bytes only once.
enum DiffInput {
    /// Both files are images, for the image window.
    Images(ImagePair),
    /// The bytes of each file read, for the diff window. The right is none when the left is
    /// no image: the text load reads it after the left decodes, as the diff window reads.
    Other([Option<Vec<u8>>; 2]),
}

/// Read the files of `diff` whole, under the byte limit, and sort them by their bytes. The
/// right file is read only when the left is an image.
///
/// # Errors
///
/// [`merge_session::SessionError::Read`] when a file cannot be read or passes the limit.
fn read_diff(
    diff: &merge_session::invocation::Diff,
    discovery: &merge_session::repository::Discovery,
) -> Result<DiffInput, merge_session::SessionError> {
    let limit = discovery.limit();
    let is_image = |bytes: &[u8]| merge_session::image::sniff(bytes).is_some();
    let left = merge_session::read_bytes(&diff.left, limit)?;
    if !is_image(&left) {
        return Ok(DiffInput::Other([Some(left), None]));
    }
    let right = merge_session::read_bytes(&diff.right, limit)?;
    if !is_image(&right) {
        return Ok(DiffInput::Other([Some(left), Some(right)]));
    }
    let title =
        diff.title.as_deref().map_or_else(|| diff.right.to_string_lossy(), strings::shown_path);
    let side = |path: &Path, bytes| ImageSide {
        title: path.to_string_lossy().into_owned(),
        bytes: Some(bytes),
    };
    Ok(DiffInput::Images(ImagePair {
        title: title.into_owned(),
        sides: [side(&diff.left, left), side(&diff.right, right)],
    }))
}

/// A tool diff's sides, loaded, with its line origins' lookup, its repository's kind and
/// its window's title.
pub(crate) struct ToolDiff {
    pub left: DiffFile,
    pub right: DiffFile,
    /// None for sides no file on disk holds, such as two versions of a jj change.
    pub origins: Option<DiffLookup>,
    pub kind: Option<RepoKind>,
    pub title: Option<String>,
    /// The tool whose temporary copy a side is, opened read-only (spec §7.1).
    pub temporary: Option<Tool>,
    /// Where the sides' stored conflicts come from, which open in the merge window (spec
    /// §7.5.4).
    pub merge: Option<MergeSource>,
}

/// Load `pair` from the working directory `cwd`, in the run's repository `repo`, as
/// [`diff_tool::read_pair_from`] reads it, with the bytes of each side in `read` already
/// read. `title`, from `--title`, names the window and the file's path for the line origins.
///
/// # Errors
///
/// When a side cannot be read or decoded.
pub(crate) fn tool_diff(
    pair: ToolPair,
    read: [Option<Vec<u8>>; 2],
    title: Option<String>,
    mut repo: RunRepository,
    cwd: PathBuf,
) -> Result<ToolDiff, merge_session::SessionError> {
    let sides = diff_tool::read_pair_from(&pair, read, &mut repo, &cwd)?;
    let temporary = sides.iter().find_map(|side| match side {
        ToolSide::File { access: Access::Temporary(tool), .. } => Some(*tool),
        ToolSide::File { .. } | ToolSide::Absent { .. } => None,
    });
    let [left, right] = sides.map(diff_file);
    let kind = repo.kind();
    let origins =
        DiffLookup::Tool { paths: pair.paths, title: title.clone(), cwd, repo: Handoff::new(repo) };
    Ok(ToolDiff { left, right, origins: Some(origins), kind, title, temporary, merge: None })
}

/// The pane a tool diff's side opens.
fn diff_file(side: ToolSide) -> DiffFile {
    match side {
        ToolSide::File { path, text, access } => {
            DiffFile { origin: Origin::File(path), text, read_only: access.read_only() }
        }
        ToolSide::Absent { title, text } => DiffFile::revision(text, title),
    }
}

/// The parts of a `diff PATH` window form.
struct NativeDiff {
    path: PathBuf,
    rev: Option<String>,
    op: Option<String>,
    last_change: bool,
    diff: DiffOptions,
    title: Option<String>,
    headings: Option<[String; 2]>,
    read_only: bool,
}

/// The diff window of `diff PATH`: the revision against the working-tree file, both read
/// from the run's repository `repo`, which the window keeps for the line origins.
fn load_native_diff(
    window: NativeDiff,
    mut repo: RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> Result<Loaded, FormError> {
    let NativeDiff { path, rev, op, last_change, diff, title, headings, read_only } = window;
    let dir = base.cwd.as_deref();
    let kind = repo.kind();
    let loaded = match &op {
        Some(op) => merge_session::native::load_at_operation(&mut repo, &path, op)
            .map(|(native, commit)| (native, Some(RevSpec::Commit(commit)))),
        None if last_change => merge_session::native::load_last_change(&mut repo, &path)
            .map(|(native, rev)| (native, Some(rev))),
        None => merge_session::native::load(&mut repo, &path, rev.as_deref())
            .map(|n| (n, rev.map(RevSpec::Expr))),
    };
    let (mut native, rev) = loaded?;
    let file = working_dir(dir).join(&path);
    let merge = MergeSource::beside_right(file.clone(), native.conflict.take(), repo.discovery())
        .map(|source| Box::new(ConflictMerge::new(source, base.clone())));
    let origins = DiffLookup::Native { path: file, rev, repo: Handoff::new(repo) };
    let (heading, right_heading) = headings.map(|[left, right]| (left, right)).unzip();
    let exists = native.left_at.exists;
    let (mut left, right) = native_sides(native, base.limit, read_only)?;
    let mut patch_names = [None, None];
    if let Some(heading) = heading {
        // The heading of a host is no name of a file. The right side keeps its path.
        patch_names = [Some(patch_name(&right.origin.name(), exists)), None];
        let title = if exists { heading } else { strings::no_file(&heading) };
        left = DiffFile::revision(left.text, title);
    }
    let settings = DiffSettings {
        right_heading,
        patch_names,
        merge,
        ..diff_settings(title, diff, base, Some(origins), kind)
    };
    Ok(diff_window_of(left, right, settings, errors))
}

/// A `diff PATH` window's sides: `native`'s revision on the left, read-only, and the
/// working-tree file on the right, which saves unless `read_only`.
///
/// # Errors
///
/// When the working-tree file cannot be read.
pub(crate) fn native_sides(
    native: merge_session::native::NativeDiff,
    limit: ByteLimit,
    read_only: bool,
) -> Result<(DiffFile, DiffFile), merge_session::SessionError> {
    let text = merge_session::read_text(&native.right, limit)?;
    let right = DiffFile { origin: Origin::File(native.right), text, read_only };
    let title = strings::revision_title(&native.left_at);
    Ok((DiffFile::revision(native.left, title), right))
}

/// The merge window on the conflict `resolve` names, read from the repository (spec §7.4).
fn load_resolve(
    mut resolve: Resolve,
    mut repo: RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> Result<Loaded, FormError> {
    let Some(target) = resolve.target.take() else {
        return Err(FormError::Empty("resolve has no file to open"));
    };
    let cwd = working_dir(base.cwd.as_deref());
    if resolve.path.is_none() {
        let discovery = repo.discovery().clone();
        return Ok(Loaded::Window(Box::new(move |outlet, cx| {
            let queue = Queue::new(cwd, discovery, resolve.options, base, outlet.finish);
            resolve_queue::start(queue, cx);
            Task::ready(Ok(None))
        })));
    }
    let loaded = match resolve.in_commit() {
        Some(rev) => merge_session::resolve::load_at_commit(&cwd, rev, &target, repo.discovery()),
        None => merge_session::resolve::load(&mut repo, &cwd, &target, Snapshot::Take),
    };
    let opened = loaded?.open(resolve.options)?;
    let (doc, mut settings) = resolve_queue::window_settings(opened, &cwd, repo, base);
    if let Some(token) = &resolve.listed_at {
        replay::check_listing(&doc, token, ListedBy::Resolve)?;
    }
    settings.proposed = proposed(&doc, resolve.commands.as_deref(), settings.limit)?;
    Ok(merge_window(doc, settings, errors))
}

/// The commands of `--commands` at `commands`, read under `limit`, once each applies to a copy
/// of `doc`; none without the option.
///
/// # Errors
///
/// [`merge_session::SessionError`] when the file cannot be read, or for its first line that
/// does not parse or apply.
fn proposed(
    doc: &MergeDocument,
    commands: Option<&Path>,
    limit: ByteLimit,
) -> Result<Vec<merge_core::document::Command>, merge_session::SessionError> {
    commands.map_or_else(|| Ok(Vec::new()), |path| replay::checked_file(doc, path, limit))
}

/// Open the merge window on `doc`, with the config file's bad lines, `errors`, in its banner.
fn merge_window(doc: MergeDocument, settings: WindowSettings, errors: Vec<String>) -> Loaded {
    window(move |outlet, cx| {
        let opening = crate::window::open(doc, settings, outlet.finish, cx);
        crate::window::then_update(opening, cx, move |view, cx| {
            view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
        })
    })
}

/// Open the diff window on `left` and `right`, with the config file's bad lines, `errors`,
/// in its banner.
fn diff_window_of(
    left: DiffFile,
    right: DiffFile,
    settings: DiffSettings,
    errors: Vec<String>,
) -> Loaded {
    Loaded::Window(Box::new(move |outlet, cx| {
        let opening = crate::conflict_view::open(left, right, settings, outlet.finish, cx);
        cx.spawn(async move |cx| {
            let (window, view) = opening.await?;
            cx.update(|cx| match view {
                Opened::Diff(view) => {
                    view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
                }
                Opened::Merge(view) => {
                    view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
                }
                Opened::Image(_) => {}
            });
            Ok(Some(window))
        })
    }))
}

/// A diff window's settings: the run's title, options and origins, and the settings file's
/// text, scrolling and origin column.
pub(crate) fn diff_settings(
    title: Option<String>,
    options: DiffOptions,
    base: WindowSettings,
    origins: Option<DiffLookup>,
    repo: Option<RepoKind>,
) -> DiffSettings {
    DiffSettings {
        conflict_help: origins
            .as_ref()
            .and_then(|lookup| Resolver::of(lookup, &base))
            .map_or(ConflictHelp::None, |resolver| ConflictHelp::Resolve(Box::new(resolver))),
        working_copy: origins.as_ref().and_then(DiffLookup::working_copy),
        title,
        right_heading: None,
        patch_names: [None, None],
        options,
        watch: base.watch_output.is_on(),
        typography: base.typography,
        window_size: base.window_size,
        origins,
        origin_column: base.origin_column,
        revision_id: base.revision_id,
        theme: base.theme,
        colours: base.colours,
        repo,
        syntax: base.syntax,
        limit: base.limit,
        soft_wrap: base.soft_wrap,
        whitespace: base.whitespace,
        lookalikes: base.lookalikes,
        collapsing: base.collapsing,
        layout: base.diff_layout,
        scrollbars: base.scrollbars,
        cwd: base.cwd,
        temporary: None,
        open_at: None,
        merge: None,
        failed: None,
        chrome: Chrome::Window,
        measure: None,
    }
}

/// The kind of the repository a run writing `file` lies in ([`RunRepository::of_merge`]):
/// the working directory's, else that of `file`'s directory.
pub(crate) fn repo_kind(cwd: Option<&Path>, file: &Path) -> Option<RepoKind> {
    RunRepository::of_merge(cwd, Some(file)).kind()
}

/// Where a merge run's line origins come from: its output and title, from the working
/// directory `cwd`, in the run's repository `repo`.
fn origin_lookup(
    cwd: Option<&Path>,
    output: &Path,
    title: Option<&str>,
    repo: RunRepository,
) -> OriginLookup {
    OriginLookup {
        output: output.to_owned(),
        title: title.map(str::to_owned),
        cwd: working_dir(cwd),
        sides: None,
        repo: Handoff::new(repo),
    }
}

/// The working directory origins and conflicts are looked up from. Without one it is empty,
/// which finds no repository, so the lookup falls back to the files' own directories.
pub(crate) fn working_dir(cwd: Option<&Path>) -> PathBuf {
    cwd.map_or_default(Path::to_path_buf)
}

/// The bytes of one file at two revisions, for [`open_versions`].
#[derive(Debug, Clone)]
pub struct FileVersions {
    /// A directory in the repository of the revisions.
    pub root: PathBuf,
    /// The commit of each side in hex, which its heading shows on a chip; none for a side that
    /// is no commit, such as the merge of several.
    pub commits: [Option<String>; 2],
    /// The path of the file from the root of the repository, which is the title of the window and names the language.
    pub path: String,
    /// The headings of the two sides, left then right.
    pub titles: [String; 2],
    /// The bytes of each side; none where the revision does not have the file.
    pub bytes: [Option<Vec<u8>>; 2],
}

/// The image window when each version that exists is an image, else the diff window.
fn load_versions(
    versions: FileVersions,
    stored: &Stored,
    errors: Vec<String>,
    discovery: Discovery,
) -> Result<Loaded, FormError> {
    let FileVersions { root, commits, path, titles, bytes: [left, right] } = versions;
    let [left_title, right_title] = titles;
    let base = window_settings(stored);
    let is_image = |side: &Option<Vec<u8>>| {
        side.as_ref().is_none_or(|bytes| merge_session::image::sniff(bytes).is_some())
    };
    let exists = left.is_some() || right.is_some();
    if exists && is_image(&left) && is_image(&right) {
        let side = |title: String, bytes: Option<Vec<u8>>| ImageSide {
            title: if bytes.is_some() { title } else { strings::no_file(&title) },
            bytes,
        };
        let sides = [side(left_title, left), side(right_title, right)];
        let pair = ImagePair { title: strings::shown_path(&path).into_owned(), sides }.decode();
        return Ok(window(move |outlet, cx| {
            crate::image_window::open(pair, &base, outlet.finish, cx)
        }));
    }
    let side = |title, bytes: Option<Vec<u8>>| {
        bytes.map(Text::decode).transpose().map(|text| revision_side(title, text))
    };
    let patch_names = [&left, &right].map(|side| Some(patch_name(&path, side.is_some())));
    let (left, right) = (side(left_title, left)?, side(right_title, right)?);
    let repo = discovery.with_limit(base.limit).find([root.as_path()]);
    let kind = repo.kind();
    let origins = DiffLookup::Versions {
        path: path.clone().into(),
        commits: commits.map(|commit| commit.map(CommitId::new)),
        repo: Handoff::new(repo),
    };
    let options = base.diff_options.clone();
    let settings = DiffSettings {
        watch: false,
        patch_names,
        ..diff_settings(Some(path), options, base, Some(origins), kind)
    };
    Ok(diff_window_of(left, right, settings, errors))
}

/// The name of a side without a file in a patch, as git writes it.
const NO_FILE_IN_PATCH: &str = "/dev/null";

/// The name in a patch of the side that has the file `path`, if it `exists` there.
fn patch_name(path: &str, exists: bool) -> String {
    if exists { path } else { NO_FILE_IN_PATCH }.to_owned()
}

/// The side of a file at the revision `title`. Without a text, the file does not exist there.
fn revision_side(title: String, text: Option<Text>) -> DiffFile {
    match text {
        Some(text) => DiffFile::revision(text, title),
        None => DiffFile::revision(Text::from_utf8(String::new()), strings::no_file(&title)),
    }
}

/// One file at two revisions, for a host that shows the difference in a view of its own.
#[derive(Debug, Clone)]
pub struct RevisionDiff {
    /// The path of the file, which names its language.
    pub path: String,
    /// The headings of the two sides, left then right.
    pub titles: [String; 2],
    /// The text of each side; none where the revision does not have the file.
    pub texts: [Option<Text>; 2],
}

/// A [`RevisionDiff`] with its differences, ready for [`diff_view`].
#[derive(Debug)]
pub struct ComparedDiff {
    path: String,
    compared: Compared,
}

impl RevisionDiff {
    /// Find the differences under `settings`. The cost grows with the size of the texts, so call
    /// it off the UI thread.
    #[must_use]
    pub fn compare(self, settings: &Stored) -> ComparedDiff {
        let Self { path, titles, texts: [left, right] } = self;
        let [left_title, right_title] = titles;
        let files = [revision_side(left_title, left), revision_side(right_title, right)];
        ComparedDiff {
            path,
            compared: Compared::new(files, window_settings(settings).diff_options),
        }
    }
}

/// The panes of `diff` side by side, without the menus, toolbar and status bar of a window.
/// Both sides are read-only. The focus stays where it is in the window. `settings` are those that
/// `diff` was compared under.
pub fn diff_view(
    diff: ComparedDiff,
    settings: &Stored,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> Entity<DiffWindow> {
    let ComparedDiff { path, compared } = diff;
    let base = window_settings(settings);
    let settings = DiffSettings {
        watch: false,
        chrome: Chrome::Embedded,
        layout: DiffLayout::SideBySide,
        ..diff_settings(Some(path), base.diff_options.clone(), base, None, Some(RepoKind::Jj))
    };
    let focused = window.focused(cx);
    let view =
        crate::diff_window::build_compared(compared, &settings, Finish::of_part(), window, cx);
    // The view takes the focus to put the caret on its first difference.
    match focused {
        Some(focused) => focused.focus(window, cx),
        None => window.blur(cx),
    }
    view
}

/// The window settings the settings file gives, without a recovery journal.
fn window_settings(stored: &Stored) -> WindowSettings {
    WindowSettings {
        journal_dir: None,
        typography: Typography {
            font: stored.font.clone().map(Into::into),
            size: px(stored.font_size),
            toolbar_size: px(stored.toolbar_text()),
            tab_width: stored.tab_width,
            spacing: stored.line_height,
        },
        window_size: crate::window_size(stored.window_size),
        theme: stored.theme,
        colours: stored.colours,
        unresolved_save: stored.confirm_unresolved_save.into(),
        line_ending: stored.line_ending,
        syntax: stored.syntax.into(),
        limit: stored.max_file_size,
        soft_wrap: stored.soft_wrap,
        whitespace: stored.show_whitespace.into(),
        lookalikes: stored.mark_lookalikes.into(),
        collapsing: stored.collapsing(),
        diff_layout: stored.diff_layout,
        scroll_sync: stored.scroll_sync,
        scrollbars: stored.scrollbars,
        base_pane: stored.base_pane,
        origin_column: stored.origin_column.into(),
        revision_id: merge_session::origin::id_kind(stored.revision_id),
        diff_options: stored.two_way(),
        options: MergeOptions {
            diff: stored.diff.clone(),
            refine: stored.refine,
            syntax_boundaries: stored.syntax_boundaries,
            marker_style: stored.conflict_style.map_or_else(Default::default, Into::into),
            ..MergeOptions::default()
        },
        rules: MergeRules::new(stored.clone(), Env::from_process()),
        notice: None,
        ..WindowSettings::default()
    }
}

#[cfg(test)]
mod tests {
    use merge_config::settings::Collapsing;
    use merge_core::diff::{
        Algorithm, BlankLineRule, CaseRule, DiffOptions, LineEndingRule, Whitespace,
    };
    use merge_core::merge3::Refine;
    use merge_core::pattern::Patterns;

    use super::*;
    use crate::origin_column::Visibility;
    use merge_session::invocation;
    use merge_session::repository::Discovery;
    use std::path::Path;

    /// A selection's window, run by jj: OUTPUT lies in a directory jj makes anew each run.
    #[test]
    fn an_edit_keeps_line_endings_and_names_its_journal_by_the_repositorys_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join(".jj")).unwrap();
        let output = root.join("jj-diff-Ab12Cd").join("output").join("src").join("a.rs");
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        let version = |name: &str, text: &str| {
            let path = root.join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let edit = Edit {
            left: version("l", "a\n"),
            right: version("r", "b\n"),
            output: output.clone(),
            title: None,
        };
        let (doc, target) =
            merge_session::edit::load(&edit, &root, ByteLimit::default()).unwrap().unwrap();
        let base = WindowSettings {
            cwd: Some(root.clone()),
            line_ending: OutputEnding::CrLf,
            ..WindowSettings::default()
        };
        let settings =
            edit_settings(&edit, &doc, target, &root, &RunRepository::find([root.as_path()]), base);
        let file = Path::new("src").join("a.rs");
        assert_eq!(settings.line_ending, OutputEnding::Keep);
        assert_eq!(settings.journal_name, Some(root.join(&file)));
        assert_eq!(settings.title, Some(file.display().to_string()));
        assert_eq!(settings.output(), Some(output.as_path()));
        assert_eq!(settings.repo, Some(RepoKind::Jj));
    }

    /// jj reads a conflict's markers back from the file it takes.
    #[test]
    fn an_edit_of_a_file_with_conflict_markers_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        let edit = Edit { left: path("l"), right: path("r"), output: path("out"), title: None };
        let notice = |left: &str| {
            std::fs::write(&edit.left, left).unwrap();
            std::fs::write(&edit.right, "a\n").unwrap();
            let (doc, target) = merge_session::edit::load(&edit, dir.path(), ByteLimit::default())
                .unwrap()
                .unwrap();
            let base = WindowSettings::default();
            edit_settings(&edit, &doc, target, dir.path(), &RunRepository::find([]), base).notice
        };
        let marked = "<<<<<<< a\nx\n=======\ny\n>>>>>>> b\n";
        assert_eq!(
            notice(marked).as_deref(),
            Some("This file holds conflict markers: keep or drop each conflict whole")
        );
        assert_eq!(notice("x\n"), None);
    }

    #[test]
    fn the_repository_comes_from_the_file_when_the_working_directory_has_none() {
        let t = tempfile::tempdir().unwrap();
        let plain = t.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let git = vcs_git::testing::Fixture::new();
        assert_eq!(
            repo_kind(Some(&plain), &git.root().join("out.txt").into_std_path_buf()),
            Some(RepoKind::Git)
        );
        assert_eq!(repo_kind(Some(&plain), &plain.join("out.txt")), None);
        assert_eq!(repo_kind(None, &plain.join("out.txt")), None);
    }

    #[test]
    fn a_run_in_jj_names_its_journal_by_the_repositorys_file() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("repo");
        std::fs::create_dir_all(root.join(".jj")).unwrap();
        let output = t.path().join("jj-resolve-AAAA/output");
        let repo = RunRepository::of_merge(Some(&root), Some(&output));
        // Repository roots are canonical, as discovery gives them.
        assert_eq!(
            Caller::new(&repo, Some(&root), Some(&output)).journal_name(&output, Some("src/a.txt")),
            dunce::canonicalize(&root).unwrap().join("src/a.txt")
        );
    }

    #[test]
    fn the_working_directorys_repository_wins_over_the_files() {
        let t = tempfile::tempdir().unwrap();
        let (jj, git) = (t.path().join("jj"), t.path().join("git"));
        std::fs::create_dir_all(jj.join(".jj")).unwrap();
        std::fs::create_dir_all(git.join(".git")).unwrap();
        assert_eq!(repo_kind(Some(&jj), &git.join("out.txt")), Some(RepoKind::Jj));
        assert_eq!(repo_kind(None, &jj.join("out.txt")), Some(RepoKind::Jj));
    }

    #[test]
    fn the_diff_window_takes_the_files_colours_theme_syntax_revision_id_wrap_whitespace_folds_and_scrollbars()
     {
        let base = WindowSettings {
            theme: merge_config::settings::Theme::Dark,
            colours: merge_config::settings::Colours {
                right: merge_config::settings::Themed::both(merge_config::settings::Colour::rgb(
                    0x65_43_21,
                )),
                ..merge_config::settings::DEFAULT_COLOURS
            },
            syntax: crate::window::Syntax::Plain,
            revision_id: vcs::IdKind::Commit,
            soft_wrap: true,
            whitespace: Visibility::Shown,
            lookalikes: Visibility::Hidden,
            collapsing: Collapsing { on: true, context_lines: 0 },
            diff_layout: merge_config::settings::DiffLayout::Unified,
            scrollbars: merge_config::settings::Scrollbars::WhenScrolling,
            window_size: gpui_kit::size(px(1024.), px(768.)),
            limit: ByteLimit::from_mib(3).expect("3 MiB is a limit"),
            ..WindowSettings::default()
        };
        let colours = base.colours;
        let lookup = DiffLookup::Native {
            path: PathBuf::from("f"),
            rev: None,
            repo: Handoff::new(RunRepository::none()),
        };
        let diff = diff_settings(None, DiffOptions::default(), base, Some(lookup), None);
        assert_eq!(diff.limit.bytes(), 3 * 1024 * 1024);
        assert_eq!(diff.colours, colours);
        assert_eq!(diff.theme, merge_config::settings::Theme::Dark);
        assert_eq!(diff.syntax, crate::window::Syntax::Plain);
        assert_eq!(diff.revision_id, vcs::IdKind::Commit);
        assert!(diff.soft_wrap);
        assert_eq!(diff.whitespace, Visibility::Shown);
        assert_eq!(diff.lookalikes, Visibility::Hidden);
        assert_eq!(diff.collapsing, Collapsing { on: true, context_lines: 0 });
        assert_eq!(diff.layout, merge_config::settings::DiffLayout::Unified);
        assert_eq!(diff.scrollbars, merge_config::settings::Scrollbars::WhenScrolling);
        assert_eq!(diff.window_size, gpui_kit::size(px(1024.), px(768.)));
    }

    #[test]
    fn every_window_setting_comes_from_the_file() {
        let stored = Stored {
            semantics: merge_config::settings::Choice::Jj,
            same_change: Some(merge_core::merge3::SameChange::Keep),
            hunk_level: Some(merge_core::merge3::HunkLevel::Word),
            diff: DiffOptions {
                algorithm: Algorithm::Myers,
                whitespace: Whitespace::All,
                line_endings: LineEndingRule::Ignore,
                case: CaseRule::Ignore,
                patterns: Patterns::new(["x"]).expect("valid"),
                blank_lines: BlankLineRule::Compare,
                intraline: merge_core::diff::Similarity::from_ratio(0.25).expect("in range"),
            },
            diff_line_endings: LineEndingRule::Compare,
            diff_blank_lines: BlankLineRule::Ignore,
            refine: Refine::Off,
            syntax_boundaries: true,
            font: Some("Menlo".to_owned()),
            font_size: 14.,
            toolbar_font_size: Some(11.5),
            window_size: merge_config::settings::WindowSize { width: 1600, height: 1000 },
            tab_width: 8,
            scroll_sync: false,
            scrollbars: merge_config::settings::Scrollbars::Hover,
            base_pane: true,
            origin_column: true,
            revision_id: merge_config::settings::RevisionId::Commit,
            theme: merge_config::settings::Theme::Dark,
            ui_language: merge_config::settings::UiLanguage::Ja,
            line_height: 2.5,
            colours: merge_config::settings::Colours {
                left: merge_config::settings::Themed::both(merge_config::settings::Colour::rgb(
                    0x12_34_56,
                )),
                ..merge_config::settings::DEFAULT_COLOURS
            },
            conflict_style: Some(merge_config::settings::ConflictStyle::Merge),
            line_ending: merge_core::document::OutputEnding::CrLf,
            confirm_unresolved_save: false,
            syntax: false,
            soft_wrap: true,
            show_whitespace: true,
            mark_lookalikes: false,
            collapse_unchanged: true,
            context_lines: 9,
            diff_layout: merge_config::settings::DiffLayout::Unified,
            max_file_size: ByteLimit::from_mib(5).expect("5 MiB is a limit"),
            key_bindings: merge_config::keybind::KeyBindings::default(),
        };
        let settings = window_settings(&stored);
        assert_eq!(settings.limit.bytes(), 5 * 1024 * 1024);
        assert_eq!(
            settings.typography,
            Typography {
                font: Some("Menlo".into()),
                size: px(14.),
                toolbar_size: px(11.5),
                tab_width: 8,
                spacing: 2.5,
            }
        );
        assert_eq!(settings.theme, merge_config::settings::Theme::Dark);
        assert_eq!(settings.colours, stored.colours);
        assert_eq!(settings.unresolved_save, merge_session::ending::UnresolvedSave::Write);
        assert!(!settings.scroll_sync);
        assert_eq!(settings.scrollbars, merge_config::settings::Scrollbars::Hover);
        assert_eq!(settings.line_ending, merge_core::document::OutputEnding::CrLf);
        assert_eq!(settings.syntax, crate::window::Syntax::Plain);
        assert!(settings.soft_wrap);
        assert_eq!(settings.whitespace, Visibility::Shown);
        assert_eq!(settings.lookalikes, Visibility::Hidden);
        assert_eq!(settings.collapsing, Collapsing { on: true, context_lines: 9 });
        assert_eq!(settings.diff_layout, merge_config::settings::DiffLayout::Unified);
        assert!(settings.base_pane);
        assert_eq!(settings.origin_column, Visibility::Shown);
        assert_eq!(settings.revision_id, vcs::IdKind::Commit);
        assert_eq!(settings.options.diff, stored.diff);
        assert_eq!(
            settings.diff_options,
            DiffOptions {
                algorithm: Algorithm::Myers,
                whitespace: Whitespace::All,
                line_endings: LineEndingRule::Compare,
                case: CaseRule::Ignore,
                patterns: Patterns::new(["x"]).expect("valid"),
                blank_lines: BlankLineRule::Ignore,
                intraline: merge_core::diff::Similarity::from_ratio(0.25).expect("in range"),
            }
        );
        assert_eq!(settings.options.refine, Refine::Off);
        assert!(settings.options.syntax_boundaries);
        assert_eq!(settings.options.marker_style, merge_core::document::MarkerStyle::Merge);
        assert_eq!(settings.options.marker_length, MergeOptions::default().marker_length);
        assert_eq!(settings.window_size, gpui_kit::size(px(1600.), px(1000.)));
    }

    /// `diff LEFT RIGHT` on the files `left` and `right` written in `dir`, with `title`.
    fn diff_of(dir: &Path, left: &[u8], right: &[u8], title: Option<&str>) -> invocation::Diff {
        let [l, r] = ["left.png", "right.png"].map(|name| dir.join(name));
        std::fs::write(&l, left).expect("written");
        std::fs::write(&r, right).expect("written");
        invocation::Diff {
            left: l,
            right: r,
            diff: DiffOptions::default(),
            title: title.map(str::to_owned),
            readonly_left: false,
            readonly_right: false,
        }
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
    const GIF: &[u8] = b"GIF89a\x01\0\x01\0";

    /// The image pair `read_diff` gives, or a panic naming what it gave.
    fn images(read: Result<DiffInput, merge_session::SessionError>) -> ImagePair {
        match read.expect("both sides read") {
            DiffInput::Images(pair) => pair,
            DiffInput::Other(_) => panic!("an image pair, got other input"),
        }
    }

    #[test]
    fn two_images_open_the_image_window_titled_by_the_right_file_or_the_title() {
        let dir = tempfile::tempdir().expect("tempdir");
        let diff = diff_of(dir.path(), PNG, GIF, None);
        let pair = images(read_diff(&diff, &Discovery::default()));
        let right = diff.right.to_string_lossy().into_owned();
        assert_eq!(pair.title, right);
        let sides = pair.sides.map(|side| (side.title, side.bytes));
        let left = diff.left.to_string_lossy().into_owned();
        assert_eq!(sides, [(left, Some(PNG.to_vec())), (right, Some(GIF.to_vec()))]);
        let titled = diff_of(dir.path(), PNG, GIF, Some("img/a.png"));
        let shown = Path::new("img").join("a.png").display().to_string();
        assert_eq!(images(read_diff(&titled, &Discovery::default())).title, shown);
    }

    /// The left and right files, and the bytes `read_diff` gives of each.
    type Case<'a> = (&'a [u8], &'a [u8], [Option<&'a [u8]>; 2]);

    /// A left image against a right side of another kind gives both sides' bytes. A left side
    /// that is no image gives its bytes alone: the text load reads the right after the left
    /// decodes.
    #[test]
    fn a_side_of_another_kind_gives_the_bytes_read_to_the_diff_window() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cases: [Case; 2] = [
            (PNG, b"text\n", [Some(PNG), Some(b"text\n")]),
            (b"\0bin", PNG, [Some(b"\0bin"), None]),
        ];
        for (left, right, expected) in cases {
            let read = read_diff(&diff_of(dir.path(), left, right, None), &Discovery::default());
            match read.expect("the sides read") {
                DiffInput::Other(bytes) => {
                    assert_eq!(bytes, expected.map(|side| side.map(<[u8]>::to_vec)));
                }
                DiffInput::Images(_) => panic!("{left:?} and {right:?} are no image pair"),
            }
        }
    }

    /// A left side that does not decode is an error before the right side opens, so a right
    /// pipe with no writer does not stop the run.
    #[cfg(unix)]
    #[test]
    fn a_binary_left_side_fails_before_the_right_pipe_opens() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut diff = diff_of(dir.path(), b"\0bin", b"", None);
        diff.right = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&diff.right).status().expect("mkfifo");
        assert!(made.success(), "mkfifo: {made}");
        let read = match read_diff(&diff, &Discovery::default()).expect("the left side reads") {
            DiffInput::Other(read) => read,
            DiffInput::Images(_) => panic!("binary is no image pair"),
        };
        let pair = ToolPair {
            paths: [diff.left.clone(), diff.right.clone()],
            absent: [None, None],
            readonly: [false, false],
        };
        let error = tool_diff(pair, read, None, RunRepository::none(), dir.path().to_path_buf())
            .err()
            .expect("the left side is binary");
        assert!(
            matches!(&error, merge_session::SessionError::Decode { path, .. } if *path == diff.left),
            "{error:?}"
        );
    }

    #[test]
    fn a_missing_side_is_an_error_that_names_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut missing = diff_of(dir.path(), PNG, PNG, None);
        missing.left = dir.path().join("missing.png");
        let error = read_diff(&missing, &Discovery::default()).err().expect("the left is missing");
        assert!(
            matches!(&error, merge_session::SessionError::Read { path, .. } if *path == missing.left),
            "{error:?}"
        );
    }

    /// A pipe gives its bytes one time: `diff <(…) RIGHT` reads it one time, and the diff
    /// window shows those bytes. A second read would wait for a writer that never comes.
    #[cfg(unix)]
    #[test]
    fn a_pipe_side_is_read_one_time() {
        const PIPED: &[u8] = b"piped\n";
        let dir = tempfile::tempdir().expect("tempdir");
        let mut diff = diff_of(dir.path(), b"", b"right\n", None);
        diff.left = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&diff.left).status().expect("mkfifo");
        assert!(made.success(), "mkfifo: {made}");
        let pipe = diff.left.clone();
        let writer = std::thread::spawn(move || std::fs::write(pipe, PIPED).expect("written"));
        let read = match read_diff(&diff, &Discovery::default()).expect("both sides read") {
            DiffInput::Other(bytes) => bytes,
            DiffInput::Images(_) => panic!("text is no image pair"),
        };
        writer.join().expect("the writer ends");
        let pair = ToolPair {
            paths: [diff.left.clone(), diff.right.clone()],
            absent: [None, None],
            readonly: [false, false],
        };
        let loaded = tool_diff(pair, read, None, RunRepository::none(), dir.path().to_path_buf())
            .expect("the sides load");
        assert_eq!(
            (loaded.left.text.content(), loaded.right.text.content()),
            ("piped\n", "right\n")
        );
    }

    #[test]
    fn an_image_past_the_byte_limit_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let large = [PNG, &vec![0; 2 * 1024 * 1024]].concat();
        let diff = diff_of(dir.path(), &large, PNG, None);
        let discovery = Discovery::default()
            .with_limit(merge_content::ByteLimit::from_mib(1).expect("a limit"));
        let error = read_diff(&diff, &discovery).err().expect("past the limit");
        assert!(
            matches!(&error, merge_session::SessionError::Read { path, .. } if *path == diff.left),
            "{error:?}"
        );
    }
}
