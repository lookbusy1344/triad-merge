//! The GUI forms of the command line (spec §6.1): load, open a window, and exit with the code
//! the window finishes with.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::image_window::{ImagePair, ImageSide};
use gpui_kit::{App, Task, px};
use merge_config::keybind::KeyBindings;
use merge_config::settings::Settings as Stored;
use merge_content::ByteLimit;
use merge_core::diff::DiffOptions;
use merge_core::document::{MergeDocument, MergeOptions, OutputEnding};
use merge_session::MergeRules;
use merge_session::WindowForm;
use merge_session::diff_tool::{self, Access, Tool, ToolPair, ToolSide};
use merge_session::edit::Target;
use merge_session::edit_tree::Tree;
use merge_session::env::Env;
use merge_session::invocation::{
    Absorb, Converge, DiffSince, Edit, Evolog, History, Resolve, Select, Split, Stack, Window,
};
use merge_session::jj_native::Listing;
use merge_session::native::InterdiffFile;
use merge_session::replay::{self, ListedBy};
use merge_session::repository::{Handoff, RunRepository};
use merge_session::resolve::{Destination, Snapshot};
use merge_session::semantics::Caller;
use merge_view::local_time::LocalOffset;
use merge_view::status::FileNames;
use vcs::{RepoKind, RevSpec};

use crate::absorb_window::{self, AbsorbStart, Handed};
use crate::assets::AppAssets;
use crate::conflict_view::Opened;
use crate::converge_window::{self, ConvergeStart};
use crate::diff_window::{
    Chrome, ConflictHelp, ConflictMerge, DiffFile, DiffLookup, DiffSettings, MergeSource, Origin,
    Resolver,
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

/// A diff window opened from the open dialog or the history window watches its files on
/// disk (spec §6.1).
const WATCH_FILES: bool = true;

/// Run a window form of the command line until its window finishes. Inputs load before the
/// window opens, so a bad input exits with 3 and a message, and no window shows. A merge
/// or diff window opens with the config file's bad lines in its banner. With
/// `TRIAD_MEASURE` set, a merge window measures itself from here (DESIGN.md §A6.7).
#[must_use]
pub fn run(form: WindowForm) -> ExitCode {
    let started = Instant::now();
    let WindowForm { window, settings: mut stored, settings_errors: errors, cwd, repo, listing } =
        form;
    let system = sys_locale::get_locale();
    crate::set_language(stored.ui_language, system.as_deref());
    crate::set_local_offset(LocalOffset::system());
    let bindings = std::mem::take(&mut stored.key_bindings);
    let base = WindowSettings { cwd: cwd.clone(), ..window_settings(&stored) };
    let dir = cwd.as_deref();
    match window {
        Window::Merge(merge) => {
            let measure = Measure::from_env(Measured::Merge, started).unwrap_or_else(|error| {
                eprintln!("{}: {error}; measuring nothing", strings::PROGRAM);
                None
            });
            let language = merge.language();
            let loaded = merge_session::load(
                &merge.files,
                merge.options,
                merge.labels,
                language,
                base.limit,
            );
            let doc = match loaded {
                Ok(doc) => doc,
                Err(error) => return report(&error.to_string()),
            };
            if measure.is_some() {
                let loaded = measure::span("load and merge", started.elapsed());
                eprintln!("{}: {loaded}", strings::MEASURE);
            }
            if let Some(token) = &merge.listed_at
                && let Err(error) = replay::check_listing(&doc, token, ListedBy::Inspect)
            {
                return report(&error.to_string());
            }
            let proposed = match proposed(&doc, merge.commands.as_deref(), base.limit) {
                Ok(proposed) => proposed,
                Err(error) => return report(&error.to_string()),
            };
            let files = &merge.files;
            let settings = WindowSettings {
                repo: repo.kind(),
                journal_name: Some(
                    Caller::new(&repo, dir, Some(&merge.output))
                        .journal_name(&merge.output, merge.title.as_deref()),
                ),
                origins: Some(origin_lookup(dir, &merge.output, merge.title.as_deref(), repo)),
                title: merge.title,
                destination: Some(merge_session::resolve::Destination::file_at(merge.output)),
                measure,
                file_names: FileNames::three_way(&files.base, &files.left, &files.right),
                proposed,
                ..base
            };
            launch_merge(doc, settings, errors, bindings)
        }
        Window::Edit(edit) => run_edit(&edit, &repo, base, errors, bindings),
        Window::Select { select, .. } => {
            run_select(&select, listing, &repo, base, errors, bindings)
        }
        Window::Resolve(resolve) => run_resolve(resolve, repo, base, errors, bindings),
        Window::OpenDialog => run_open_dialog(&repo, base, bindings),
        Window::Diff(diff) => run_diff(diff, repo, base, errors, bindings, started),
        Window::DiffDirs(diff) => {
            let source = Source::Dirs {
                left: diff.left,
                right: diff.right,
                readonly: [diff.readonly_left, diff.readonly_right],
            };
            let start = dir_start(source, diff.title, diff.diff, &repo, base);
            launch_dirs(start, bindings)
        }
        Window::DiffChanges { rev, diff, title } => {
            launch_dirs(dir_start(Source::Changes { rev }, title, diff, &repo, base), bindings)
        }
        Window::DiffNative { path, rev, op, last_change, diff, title } => {
            let window = NativeDiff { path, rev, op, last_change, diff, title };
            run_native_diff(window, repo, base, errors, bindings)
        }
        Window::History(history) => run_history(history, listing, &repo, base, bindings),
        Window::Evolog(evolog) => {
            let diff = stored.two_way();
            run_evolog(evolog, listing, &repo, diff, base, bindings)
        }
        Window::DiffSince(since) => run_diff_since(since, listing, &repo, base, errors, bindings),
        Window::Converge(converge) => {
            let diff = stored.two_way();
            run_converge(converge, listing, &repo, diff, base, bindings)
        }
        Window::Stack(stack) => run_stack(stack, listing, &repo, base, bindings),
        Window::Absorb(absorb) => {
            run_absorb(absorb, listing, &repo, working_dir(dir), base, bindings)
        }
        Window::Split(split) => run_split(split, listing, &repo, working_dir(dir), base, bindings),
    }
}

/// The dialog that asks for the files of a merge or a diff (spec §6.1).
fn run_open_dialog(repo: &RunRepository, base: WindowSettings, bindings: KeyBindings) -> ExitCode {
    let discovery = repo.discovery().clone();
    launch(bindings, move |cx| {
        opened(open_dialog::open(base, discovery, WATCH_FILES, exiting(), cx), cx)
    })
}

/// `edit LEFT RIGHT OUTPUT` (spec §6.1): the merge window, choosing which changes to keep, or
/// the whole-file window for a path with no lines.
fn run_edit(
    edit: &Edit,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    let cwd = working_dir(base.cwd.as_deref());
    if merge_session::edit_tree::is_tree(edit, &cwd) {
        return run_edit_tree(edit, &cwd, repo, base, errors, bindings);
    }
    match merge_session::edit::load(edit, &cwd, base.limit) {
        Ok(Some((_, target))) if target.whole() => {
            let title = merge_session::edit::title(edit, &cwd)
                .unwrap_or_else(|| target.output().display().to_string());
            let start = WholeStart { title, target, theme: base.theme, colours: base.colours };
            launch(bindings, move |cx| {
                opened(whole_window::start(start, |code, _| exit(code), cx), cx)
            })
        }
        Ok(Some((doc, target))) => {
            let settings = edit_settings(edit, &doc, target, &cwd, repo, base);
            launch_merge(doc, settings, errors, bindings)
        }
        Ok(None) => ExitCode::Resolved,
        Err(error) => report(&error.to_string()),
    }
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
fn run_edit_tree(
    edit: &Edit,
    cwd: &Path,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    let tree = match Tree::read(edit.clone(), base.limit) {
        Ok(tree) if tree.entries().is_empty() => return ExitCode::Resolved,
        Ok(tree) => tree,
        Err(error) => return report(&error.to_string()),
    };
    let root = repo.found().map(|repo| repo.root.as_path());
    let journal_name = merge_session::edit::journal_name(edit, cwd, root);
    let settings =
        WindowSettings { title: edit.title.clone(), journal_name: Some(journal_name), ..base };
    let start = TreeStart { tree, repo: repo.kind(), settings, errors, proposed: BTreeMap::new() };
    launch(bindings, move |cx| opened(tree_window::start(start, exiting(), cx), cx))
}

/// `stage`, `unstage` and `discard` (spec §7.6): the window that lists the changed files.
fn run_select(
    select: &Select,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    let Some(selection) = listing.and_then(Listing::selection) else {
        return report("the selection has no changes to open");
    };
    let start = tree_window::git_start(select.action, selection, repo, base, errors);
    launch(bindings, move |cx| opened(tree_window::start(start, exiting(), cx), cx))
}

/// `diff [PATH] --since OLD [-r REV]` (spec §7.5.4): with a path, the diff window on the
/// file's two versions; without, the directory window on `listing`'s files.
fn run_diff_since(
    since: DiffSince,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    let DiffSince { path, since, rev, diff, title } = since;
    if path.is_some() {
        let Some(InterdiffFile { root, interdiff, path, texts }) =
            listing.and_then(Listing::interdiff_file)
        else {
            return report("diff --since has no file to open");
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
        return launch_diff(left, right, settings, errors, bindings);
    }
    let listed = listing.and_then(Listing::interdiff);
    let title =
        title.or_else(|| listed.as_ref().map(|l| dir_window::interdiff_title(&l.interdiff)));
    let start =
        DirStart { listed, ..dir_start(Source::Interdiff { since, rev }, title, diff, repo, base) };
    launch_dirs(start, bindings)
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
        settings: base,
        watch: WATCH_FILES,
    }
}

/// Open the directory window on `start`.
fn launch_dirs(start: DirStart, bindings: KeyBindings) -> ExitCode {
    launch(bindings, move |cx| opened(dir_window::start(start, |code, _| exit(code), cx), cx))
}

/// The history window on `history`'s file, whose diff windows watch their files, showing
/// `listing` first when it is the history's.
fn run_history(
    history: History,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
    bindings: KeyBindings,
) -> ExitCode {
    let start = HistoryStart {
        cwd: working_dir(base.cwd.as_deref()),
        path: history.path,
        limit: history.limit,
        listed: listing.and_then(Listing::history),
        discovery: repo.discovery().clone(),
        settings: base,
        watch: WATCH_FILES,
    };
    launch(bindings, move |cx| opened(history_window::start(start, |code, _| exit(code), cx), cx))
}

/// The evolog window on `evolog`'s change, whose directory windows compare with `diff`,
/// showing `listing` first when it is the evolog's.
fn run_evolog(
    evolog: Evolog,
    listing: Option<Listing>,
    repo: &RunRepository,
    diff: DiffOptions,
    base: WindowSettings,
    bindings: KeyBindings,
) -> ExitCode {
    let start = EvologStart {
        cwd: working_dir(base.cwd.as_deref()),
        rev: evolog.rev,
        limit: evolog.limit,
        listed: listing.and_then(Listing::evolog),
        diff,
        settings: base,
        discovery: repo.discovery().clone(),
        watch: WATCH_FILES,
    };
    launch(bindings, move |cx| opened(evolog_window::start(start, |code, _| exit(code), cx), cx))
}

/// The converge window on the search space of `converge`, whose diff windows compare with
/// `diff`, showing `listing` first when it is the divergent changes'.
fn run_converge(
    converge: Converge,
    listing: Option<Listing>,
    repo: &RunRepository,
    diff: DiffOptions,
    base: WindowSettings,
    bindings: KeyBindings,
) -> ExitCode {
    let start = ConvergeStart {
        cwd: working_dir(base.cwd.as_deref()),
        revsets: converge.revsets,
        options: converge.options,
        review: converge.review,
        listed: listing.and_then(Listing::converge),
        diff,
        settings: base,
        discovery: repo.discovery().clone(),
        watch: WATCH_FILES,
    };
    launch(bindings, move |cx| {
        opened(converge_window::start(start, print_report, |code, _| exit(code), cx), cx)
    })
}

/// The absorb window on `absorb`'s paths and `--into`, from the working directory `cwd`,
/// whose hunks' lines take `settings`' font and colours, showing `listing` first when it is
/// the hunks'.
fn run_absorb(
    mut absorb: Absorb,
    listing: Option<Listing>,
    repo: &RunRepository,
    cwd: PathBuf,
    settings: WindowSettings,
    bindings: KeyBindings,
) -> ExitCode {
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
    launch(bindings, move |cx| {
        opened(absorb_window::start(start, print_report, |code, _| exit(code), cx), cx)
    })
}

/// The split window on `split`'s paths, from the working directory `cwd`, whose changes'
/// lines take `settings`' font and colours, showing `listing` first when it is the changes'.
fn run_split(
    split: Split,
    listing: Option<Listing>,
    repo: &RunRepository,
    cwd: PathBuf,
    settings: WindowSettings,
    bindings: KeyBindings,
) -> ExitCode {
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
    launch(bindings, move |cx| {
        opened(split_window::start(start, print_report, |code, _| exit(code), cx), cx)
    })
}

/// Print `report` on the terminal that started the run.
fn print_report(report: &str) {
    if let Err(error) = writeln!(std::io::stdout().lock(), "{report}") {
        // A closed pipe loses the report alone: what it reports is written.
        tracing::warn!(%error, "the report could not be printed");
    }
}

/// The stack window on `stack`'s revset, whose merge windows read with the run's jj config,
/// showing `listing` first when it is the commits'.
fn run_stack(
    stack: Stack,
    listing: Option<Listing>,
    repo: &RunRepository,
    base: WindowSettings,
    bindings: KeyBindings,
) -> ExitCode {
    let start = StackStart {
        cwd: working_dir(base.cwd.as_deref()),
        revset: stack.revset,
        options: stack.options,
        listed: listing.and_then(Listing::stack),
        discovery: repo.discovery().clone(),
        settings: base,
    };
    launch(bindings, move |cx| opened(stack_window::start(start, |code, _| exit(code), cx), cx))
}

/// `diff LEFT RIGHT` on two files (spec §6.1): the image window on two images, else the
/// diff window.
fn run_diff(
    diff: merge_session::invocation::Diff,
    repo: RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
    started: Instant,
) -> ExitCode {
    let read = match read_diff(&diff, repo.discovery()) {
        Ok(DiffInput::Images(pair)) => {
            let pair = pair.decode();
            return launch(bindings, move |cx| {
                opened(crate::image_window::open(pair, &base, exiting(), cx), cx)
            });
        }
        Ok(DiffInput::Other(read)) => read,
        Err(error) => return report(&error.to_string()),
    };
    let cwd = working_dir(base.cwd.as_deref());
    let pair = ToolPair {
        paths: [diff.left, diff.right],
        absent: [None, None],
        readonly: [diff.readonly_left, diff.readonly_right],
    };
    let ToolDiff { left, right, origins, kind, title, temporary, merge: _ } =
        match tool_diff(pair, read, diff.title, repo, cwd) {
            Ok(loaded) => loaded,
            Err(error) => return report(&error.to_string()),
        };
    let measure = Measure::from_env(Measured::Diff, started).unwrap_or_else(|error| {
        eprintln!("{}: {error}; measuring nothing", strings::MEASURE);
        None
    });
    let settings =
        DiffSettings { temporary, measure, ..diff_settings(title, diff.diff, base, origins, kind) };
    launch_diff(left, right, settings, errors, bindings)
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
}

/// The diff window of `diff PATH`: the revision against the working-tree file, both read
/// from the run's repository `repo`, which the window keeps for the line origins.
fn run_native_diff(
    window: NativeDiff,
    mut repo: RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    let NativeDiff { path, rev, op, last_change, diff, title } = window;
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
    let (mut native, rev) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => return report(&error.to_string()),
    };
    let file = working_dir(dir).join(&path);
    let merge = MergeSource::beside_right(file.clone(), native.conflict.take(), repo.discovery())
        .map(|source| Box::new(ConflictMerge::new(source, base.clone())));
    let origins = DiffLookup::Native { path: file, rev, repo: Handoff::new(repo) };
    let (left, right) = match native_sides(native, base.limit) {
        Ok(sides) => sides,
        Err(error) => return report(&error.to_string()),
    };
    let settings = DiffSettings { merge, ..diff_settings(title, diff, base, Some(origins), kind) };
    launch_diff(left, right, settings, errors, bindings)
}

/// A `diff PATH` window's sides: `native`'s revision on the left, read-only, and the
/// working-tree file on the right, which saves.
///
/// # Errors
///
/// When the working-tree file cannot be read.
pub(crate) fn native_sides(
    native: merge_session::native::NativeDiff,
    limit: ByteLimit,
) -> Result<(DiffFile, DiffFile), merge_session::SessionError> {
    let text = merge_session::read_text(&native.right, limit)?;
    let right = DiffFile { origin: Origin::File(native.right), text, read_only: false };
    let title = strings::revision_title(&native.left_at);
    Ok((DiffFile::revision(native.left, title), right))
}

/// The merge window on the conflict `resolve` names, read from the repository (spec §7.4).
fn run_resolve(
    mut resolve: Resolve,
    mut repo: RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    let Some(target) = resolve.target.take() else {
        return report("resolve has no file to open");
    };
    let cwd = working_dir(base.cwd.as_deref());
    if resolve.path.is_none() {
        let discovery = repo.discovery().clone();
        let queue = Queue::new(cwd, discovery, resolve.options, base, |code, _| exit(code));
        return launch(bindings, move |cx| {
            resolve_queue::start(queue, cx);
            Task::ready(Ok(()))
        });
    }
    let loaded = match resolve.in_commit() {
        Some(rev) => merge_session::resolve::load_at_commit(&cwd, rev, &target, repo.discovery()),
        None => merge_session::resolve::load(&mut repo, &cwd, &target, Snapshot::Take),
    };
    let opened = match loaded
        .map_err(|e| e.to_string())
        .and_then(|loaded| loaded.open(resolve.options).map_err(|e| e.to_string()))
    {
        Ok(opened) => opened,
        Err(error) => return report(&error),
    };
    let (doc, mut settings) = resolve_queue::window_settings(opened, &cwd, repo, base);
    if let Some(token) = &resolve.listed_at
        && let Err(error) = replay::check_listing(&doc, token, ListedBy::Resolve)
    {
        return report(&error.to_string());
    }
    settings.proposed = match proposed(&doc, resolve.commands.as_deref(), settings.limit) {
        Ok(proposed) => proposed,
        Err(error) => return report(&error.to_string()),
    };
    launch_merge(doc, settings, errors, bindings)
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
fn launch_merge(
    doc: MergeDocument,
    settings: WindowSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    launch(bindings, move |cx| {
        let opening = crate::window::open(doc, settings, exiting(), cx);
        let opening = crate::window::then_update(opening, cx, move |view, cx| {
            view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
        });
        opened(opening, cx)
    })
}

/// Open the diff window on `left` and `right`, with the config file's bad lines, `errors`,
/// in its banner.
fn launch_diff(
    left: DiffFile,
    right: DiffFile,
    settings: DiffSettings,
    errors: Vec<String>,
    bindings: KeyBindings,
) -> ExitCode {
    launch(bindings, move |cx| {
        let opening = crate::conflict_view::open(left, right, settings, exiting(), cx);
        cx.spawn(async move |cx| {
            let (_, view) = opening.await?;
            cx.update(|cx| match view {
                Opened::Diff(view) => {
                    view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
                }
                Opened::Merge(view) => {
                    view.update(cx, |view, cx| view.set_settings_errors(&errors, cx));
                }
                Opened::Image(_) => {}
            });
            Ok(())
        })
    })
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
        options,
        watch: true,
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

/// The window settings the settings file gives, with the platform's journal directory.
fn window_settings(stored: &Stored) -> WindowSettings {
    WindowSettings {
        journal_dir: merge_session::journal_dir(),
        typography: Typography {
            font: stored.font.clone().map(Into::into),
            size: px(stored.font_size),
            toolbar_size: px(stored.toolbar_font_size),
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
        watch_output: Watching::On,
        notice: None,
        ..WindowSettings::default()
    }
}

fn report(message: &str) -> ExitCode {
    eprintln!("{}: {}", strings::PROGRAM, merge_core::unusual::escaped(message));
    ExitCode::Error
}

/// Start the platform, open a window and exit the process when the window finishes.
fn launch(
    bindings: KeyBindings,
    open: impl FnOnce(&mut App) -> Task<Result<(), OpenError>> + 'static,
) -> ExitCode {
    gpui_kit::application().with_assets(AppAssets).run(move |cx| {
        gpui_kit::init(cx);
        crate::init_with(&bindings, cx);
        crate::prompt_view::install(cx);
        let opening = open(cx);
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                exit(report(&error.to_string()));
            }
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    });
    // Where the platform's loop returns, it ended without a decision.
    ExitCode::Error
}

/// The window `opening` gives, once open, as a launch's result.
fn opened<V: 'static>(opening: Opening<V>, cx: &mut App) -> Task<Result<(), OpenError>> {
    cx.spawn(async move |_| opening.await.map(drop))
}

/// The end of the run's window exits the process: the platform's own quit exits with 0 on
/// macOS.
fn exiting() -> Finish {
    Finish::new(|code, _| exit(code))
}

fn exit(code: ExitCode) -> ! {
    std::process::exit(i32::from(code as u8))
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
            toolbar_font_size: 11.5,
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
        assert_eq!(settings.journal_dir, merge_session::journal_dir());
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
