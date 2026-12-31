//! Argument parsing, headless merge, `inspect` and `diff --inspect`, `install` and the exit
//! codes, over `merge-session`. A library with no GUI dependency.

pub mod args;
pub mod converge;
pub mod forward;
pub mod inspect;
pub mod install;
pub mod jj_native;
use merge_session::converge_report::{STALE_WORKING_COPY, none_listed};
use merge_session::jj_native::WORKING_COPY;
pub mod logging;

use std::borrow::Cow;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use merge_config::settings::{self, Settings};
use merge_content::ByteLimit;
use merge_core::document::{MergeDocument, OutputEnding};
use merge_session::commit_select;
use merge_session::dir_diff::{self, Pair};
use merge_session::edit::Chosen;
use merge_session::edit_tree::{self, Tree, TreeError};
use merge_session::env::Env;
use merge_session::git_select::{self, Selection};
use merge_session::invocation::{
    Absorb, Converge, ConvergeChoices, ConvergeReview, Diff, DiffSince, Edit, Evolog, Merge,
    Resolve, Select, SelectParts, SelectProposal, SemanticsFlags, Split, Window,
};
use merge_session::jj_native::{
    AbsorbRequest, Absorbed, ConvergeProposal, Divergences, Listing, Placement, ProposalRequest,
    Split as SplitListed, SplitRequest, converge_proposal, divergences, file_history, stacked,
};
use merge_session::repository::{Discovery, RunRepository};
use merge_session::resolve::Destination;
use merge_session::{
    EncodedOutput, Recorded, SaveError, SessionError, apply_semantics, choose_semantics, edit,
    load, replay, resolve,
};

pub use merge_session::{ExitCode, WindowForm};

use vcs::WriteQueue;

use crate::args::{Batch, Invocation, JjBatch, ParseError, parse_over};

/// What the binary does next.
#[derive(Debug)]
pub enum Outcome {
    /// Finished: exit with this code.
    Exit(ExitCode),
    /// The invocation needs a window, which `merge-cli` does not link.
    Window(Box<WindowForm>),
}

impl Outcome {
    /// The code to exit with, when the run finished without a window.
    #[must_use]
    pub fn exit_code(&self) -> Option<ExitCode> {
        match self {
            Self::Exit(code) => Some(*code),
            Self::Window(_) => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("cannot write the report as JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    EditTree(#[from] TreeError),
    #[error(transparent)]
    DirDiff(#[from] dir_diff::DirDiffError),
    #[error(transparent)]
    Native(#[from] merge_session::native::NativeError),
    #[error(transparent)]
    Install(#[from] install::InstallError),
    #[error(transparent)]
    Resolve(#[from] resolve::ResolveError),
    #[error(transparent)]
    Save(#[from] SaveError),
    #[error("cannot find the working directory")]
    NoWorkingDirectory,
    #[error("--unified needs two files, not two directories")]
    UnifiedDirectories,
    /// The result is written, but the repository refused it.
    #[error("{path}: {source}")]
    Rewrite { path: camino::Utf8PathBuf, source: vcs::VcsError },
    #[error("cannot reuse the earlier resolutions: {0}")]
    Reuse(#[source] merge_core::document::CommandError),
    #[error("cannot write to stdout: {0}")]
    Output(#[source] io::Error),
    #[error("--note {change}=…: no change {change}; there are {count}")]
    NoteWithoutChange { change: usize, count: usize },
    #[error(
        "{0} has children; --parallel puts new commits beside a commit without children: \
         propose another placement"
    )]
    ParallelWithChildren(String),
    /// A converge without a choice for a value that jj does not find.
    #[error("{0}")]
    NeedsChoice(String),
}

/// Refuse a proposal of `--review` with `placement` [`Placement::Parallel`] for a source with
/// children: the window could not write it. `rev` names the source, `@` without it.
///
/// # Errors
///
/// [`CliError::ParallelWithChildren`] for such a proposal.
fn check_placement(
    placement: Placement,
    has_children: bool,
    rev: Option<&str>,
) -> Result<(), CliError> {
    if placement == Placement::Parallel && has_children {
        Err(CliError::ParallelWithChildren(rev.unwrap_or(WORKING_COPY).to_owned()))
    } else {
        Ok(())
    }
}

/// Refuse a note of `--review` for a change past the `count` changes of the listing.
///
/// # Errors
///
/// [`CliError::NoteWithoutChange`] for the first such note.
fn check_notes(notes: &[(usize, String)], count: usize) -> Result<(), CliError> {
    match notes.iter().find(|(change, _)| *change > count) {
        Some(&(change, _)) => Err(CliError::NoteWithoutChange { change, count }),
        None => Ok(()),
    }
}

/// [`apply_semantics`] for `merge`, reading the run's repository `repo`.
fn choose_for(
    merge: &mut Merge,
    settings: &Settings,
    cwd: Option<&Path>,
    repo: &mut RunRepository,
    run: Run<'_>,
) -> Result<(), CliError> {
    let output = Some(merge.output.as_path());
    apply_semantics(&mut merge.options, merge.semantics, settings, repo, output, cwd, run.env)?;
    Ok(())
}

/// A window form settled before its window opens: the run's repository, and what a
/// jj-native form listed.
struct Prepared {
    window: Window,
    repo: RunRepository,
    listing: Option<Listing>,
}

impl Prepared {
    fn new(window: Window, repo: RunRepository) -> Self {
        Self { window, repo, listing: None }
    }
}

/// Prefix of every error line on stderr.
const PROGRAM: &str = "triad-merge";

/// Why a written save left git's index alone (spec §7.4).
const INDEX_LEFT_ALONE: &str =
    "the conflict changed outside triad since it loaded; git's index is left as it is";

/// Run the command line, program name first, with the settings file at `settings`
/// ([`settings::path`]; none for the defaults). Help and version go to `stdout`; errors go
/// to `stderr` and give [`ExitCode::Error`]. `reader` says what reads `stdout`.
pub fn run<I, T>(
    args: I,
    settings: Option<&Path>,
    stdout: &mut impl Write,
    reader: Reader,
    stderr: &mut impl Write,
) -> Outcome
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let (settings, settings_errors) = settings
        .map_or_else(|| (Settings::default(), Vec::new()), |path| read_settings(path, stderr));
    let (invocation, settings) = match parse_over(args, settings) {
        Ok(parsed) => parsed,
        Err(ParseError::Clap(e)) if !e.use_stderr() => {
            return Outcome::Exit(or_report(
                show(stdout, &e.render().to_string(), ExitCode::Resolved),
                stderr,
            ));
        }
        Err(ParseError::Clap(e)) => {
            return Outcome::Exit(report(stderr, &e.render().to_string(), ExitCode::Error));
        }
        Err(ParseError::Usage(e)) => {
            return Outcome::Exit(report(stderr, &format!("{PROGRAM}: {e}\n"), ExitCode::Error));
        }
    };
    tracing::debug!(?invocation, "parsed the command line");
    let cwd = || {
        std::env::current_dir()
            .inspect_err(|error| {
                tracing::warn!(%error, "no working directory; repositories come from the files'");
            })
            .ok()
    };
    let env = Env::from_process();
    let discovery = Discovery::from_env(&env).with_limit(settings.max_file_size);
    match invocation {
        Invocation::ShowConfig { defaults, docs } => {
            let shown = if defaults { &Settings::default() } else { &settings };
            let code =
                if settings_errors.is_empty() { ExitCode::Resolved } else { ExitCode::Error };
            Outcome::Exit(or_report(show(stdout, &settings::render(shown, docs), code), stderr))
        }
        Invocation::Window(window) => {
            let run = Run { env: &env, discovery: &discovery, reader };
            window_form(window, settings, settings_errors, cwd(), run, stdout, stderr)
        }
        Invocation::Batch(batch) => {
            let run = Run { env: &env, discovery: &discovery, reader };
            let result = batch_form(batch, &settings, cwd().as_deref(), run, stdout, stderr);
            Outcome::Exit(or_report(result, stderr))
        }
    }
}

/// The process environment a run reads, and how it finds its repositories.
#[derive(Clone, Copy)]
struct Run<'a> {
    env: &'a Env,
    discovery: &'a Discovery,
    reader: Reader,
}

/// What reads stdout. A patch goes to a terminal escaped, as all output does, and to a
/// program or a file byte for byte, so it applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    Terminal,
    /// A pipe or a file.
    Program,
}

impl Reader {
    /// What reads this process's stdout.
    #[must_use]
    pub fn of_stdout() -> Self {
        if io::IsTerminal::is_terminal(&io::stdout()) { Self::Terminal } else { Self::Program }
    }
}

/// Settle a window form's repository, and for a merge its semantics, before the window
/// opens. `resolve` first finds its target, and exits when there is none.
fn window_form(
    window: Window,
    settings: Settings,
    settings_errors: Vec<String>,
    cwd: Option<PathBuf>,
    run: Run<'_>,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Outcome {
    match prepare_window(window, &settings, cwd.as_deref(), run, stdout) {
        Ok(Some(Prepared { window, repo, listing })) => Outcome::Window(Box::new(WindowForm {
            window,
            settings,
            settings_errors,
            cwd,
            repo,
            listing,
            journal_dir: merge_session::journal_dir(),
        })),
        Ok(None) => Outcome::Exit(ExitCode::Resolved),
        Err(error) => {
            Outcome::Exit(report(stderr, &format!("{PROGRAM}: {error}\n"), ExitCode::Error))
        }
    }
}

/// A merge window's repository and semantics, once its output's directory proves to exist.
///
/// # Errors
///
/// [`CliError`] when the output's directory is missing, or the semantics cannot be chosen.
fn merge_form(
    mut merge: Merge,
    settings: &Settings,
    cwd: Option<&Path>,
    run: Run<'_>,
) -> Result<Prepared, CliError> {
    merge_session::check_output_dir(&merge.output)?;
    let mut repo = run.discovery.of_merge(cwd, Some(&merge.output));
    choose_for(&mut merge, settings, cwd, &mut repo, run)?;
    Ok(Prepared::new(Window::Merge(merge), repo))
}

/// The window of `stage`, `unstage` or `discard`, with the commands of `proposal` to apply;
/// none when there is nothing to choose.
///
/// # Errors
///
/// As [`git_selection`], and [`CliError::Session`] for a proposal that does not apply.
fn select_form(
    select: Select,
    proposal: Option<SelectProposal>,
    cwd: &Path,
    discovery: &Discovery,
    stdout: &mut impl Write,
) -> Result<Option<Prepared>, CliError> {
    let token = proposal.as_ref().map(|proposal| proposal.listed_at.as_str());
    let (selection, repo) = git_selection(&select, token, cwd, discovery, stdout)?;
    let selection = match &proposal {
        Some(proposal) => selection.with_proposal(proposal, discovery.limit())?,
        None => selection,
    };
    Ok((!selection.tree.entries().is_empty()).then(|| Prepared {
        window: Window::Select { select, proposal },
        repo,
        listing: Some(Listing::Selection(selection)),
    }))
}

/// The window on the changes of a jj commit; none when there is nothing to choose. `stdout` gets
/// the reason for each path that is left out.
///
/// # Errors
///
/// As [`commit_select::open`].
fn parts_form(
    select: SelectParts,
    cwd: &Path,
    discovery: &Discovery,
    stdout: &mut impl Write,
) -> Result<Option<Prepared>, CliError> {
    let listed = commit_select::open(cwd, &select, discovery)?;
    for left in &listed.selection.left {
        show(stdout, &format!("{left}\n"), ExitCode::Resolved)?;
    }
    Ok((!listed.selection.tree.entries().is_empty()).then(|| Prepared {
        window: Window::SelectParts(select),
        repo: discovery.of_resolve(cwd, None),
        listing: Some(Listing::Parts(Box::new(listed))),
    }))
}

/// The window of `diff --since`, its comparison read.
///
/// # Errors
///
/// [`CliError::Native`] when the revisions or the path cannot be read.
fn diff_since_form(
    since: DiffSince,
    cwd: &Path,
    discovery: &Discovery,
) -> Result<Prepared, CliError> {
    use merge_session::native::{interdiff, interdiff_path};
    let (old, rev) = (since.since.as_str(), since.rev.as_deref());
    let listing = match &since.path {
        Some(path) => Listing::InterdiffFile(interdiff_path(cwd, path, old, rev, discovery)?),
        None => Listing::Interdiff(interdiff(cwd, old, rev, discovery)?),
    };
    Ok(Prepared {
        window: Window::DiffSince(since),
        repo: discovery.of_resolve(cwd, None),
        listing: Some(listing),
    })
}

/// The window of `evolog`, its versions listed.
///
/// # Errors
///
/// [`CliError::Native`] when the versions cannot be read.
fn evolog_form(evolog: Evolog, cwd: &Path, discovery: &Discovery) -> Result<Prepared, CliError> {
    let listed =
        merge_session::jj_native::evolog(cwd, evolog.rev.as_deref(), evolog.limit, discovery)?;
    Ok(Prepared {
        window: Window::Evolog(evolog),
        repo: discovery.of_resolve(cwd, None),
        listing: Some(Listing::Evolog(listed)),
    })
}

/// A form that a caller in this process asks for, once settled.
#[derive(Debug)]
pub enum Settled {
    Window(Box<WindowForm>),
    /// The form has nothing to open, with the report that the command prints.
    Nothing(String),
}

/// Settle `window` for a caller that opens it in its own process, as a run of the command in
/// `cwd` does: the repository, the semantics of a merge, and the first listing. It blocks on
/// files and repositories. Each write to a repository, now and in the window, waits for its
/// turn in `write_queue`. With `ignores_immutable`, a write can change immutable jj commits.
///
/// # Errors
///
/// [`CliError`] when the form's repository or target cannot be settled.
pub fn prepare(
    window: Window,
    settings: Settings,
    settings_errors: Vec<String>,
    cwd: Option<PathBuf>,
    write_queue: Option<Arc<dyn WriteQueue>>,
    ignores_immutable: bool,
) -> Result<Settled, CliError> {
    let env = Env::from_process();
    let discovery = Discovery::from_env(&env)
        .with_limit(settings.max_file_size)
        .with_write_queue(write_queue)
        .ignoring_immutable(ignores_immutable);
    let run = Run { env: &env, discovery: &discovery, reader: Reader::Program };
    let mut stdout = Vec::new();
    let prepared = prepare_window(window, &settings, cwd.as_deref(), run, &mut stdout)?;
    Ok(match prepared {
        Some(Prepared { window, repo, listing }) => Settled::Window(Box::new(WindowForm {
            window,
            settings,
            settings_errors,
            cwd,
            repo,
            listing,
            journal_dir: merge_session::journal_dir(),
        })),
        None => Settled::Nothing(String::from_utf8_lossy(&stdout).trim_end().to_owned()),
    })
}

/// The window `window` opens, settled; none when there is nothing to open.
///
/// # Errors
///
/// [`CliError`] when the form's repository or target cannot be settled.
fn prepare_window(
    window: Window,
    settings: &Settings,
    cwd: Option<&Path>,
    run: Run<'_>,
    stdout: &mut impl Write,
) -> Result<Option<Prepared>, CliError> {
    let need_cwd = || cwd.ok_or(CliError::NoWorkingDirectory);
    Ok(Some(match window {
        Window::Merge(merge) => merge_form(merge, settings, cwd, run)?,
        Window::Resolve(mut resolve) => {
            let (targets, repo) =
                resolve_prepare(&mut resolve, settings, need_cwd()?, run, stdout)?;
            let Some(first) = targets.first().cloned() else {
                return Ok(None);
            };
            resolve.target = Some(first);
            Prepared::new(Window::Resolve(resolve), repo)
        }
        Window::Diff(diff) | Window::DiffDirs(diff) => {
            let (window, repo) = diff_form(diff, cwd, run.discovery)?;
            Prepared::new(window, repo)
        }
        Window::DiffChanges { rev, diff, title, read_only } => {
            let repo = changes_repository(need_cwd()?, run.discovery)?;
            Prepared::new(Window::DiffChanges { rev, diff, title, read_only }, repo)
        }
        Window::DiffNative { path, rev, op, last_change, diff, title, headings, read_only } => {
            let repo = run.discovery.of_file(&path);
            Prepared::new(
                Window::DiffNative { path, rev, op, last_change, diff, title, headings, read_only },
                repo,
            )
        }
        Window::Edit(edit) => {
            let repo = run.discovery.of_merge(cwd, None);
            Prepared::new(Window::Edit(edit), repo)
        }
        Window::Select { select, proposal } => {
            return select_form(select, proposal, need_cwd()?, run.discovery, stdout);
        }
        Window::SelectParts(select) => {
            return parts_form(select, need_cwd()?, run.discovery, stdout);
        }
        Window::OpenDialog => Prepared::new(Window::OpenDialog, run.discovery.find([])),
        Window::DiffSince(since) => diff_since_form(since, need_cwd()?, run.discovery)?,
        Window::Evolog(evolog) => evolog_form(evolog, need_cwd()?, run.discovery)?,
        Window::Converge(form) => {
            return prepare_converge(form, settings, need_cwd()?, run, stdout);
        }
        Window::History(history) => {
            let cwd = need_cwd()?;
            let listed = file_history(cwd, &history.path, history.limit, run.discovery)?;
            Prepared {
                window: Window::History(history),
                repo: run.discovery.of_resolve(cwd, None),
                listing: Some(Listing::History(listed)),
            }
        }
        Window::Absorb(absorb) => {
            let cwd = need_cwd()?;
            let listed = absorb_list(&absorb, cwd, run.discovery)?;
            if let Some(review) = &absorb.review {
                check_notes(&review.notes, listed.hunks.len())?;
                check_placement(review.placement, listed.has_children, absorb.from.as_deref())?;
            }
            if listed.hunks.is_empty() {
                return Ok(None);
            }
            Prepared {
                window: Window::Absorb(absorb),
                repo: run.discovery.of_resolve(cwd, None),
                listing: Some(Listing::Absorb(listed)),
            }
        }
        Window::Split(split) => {
            let cwd = need_cwd()?;
            let listed = split_list(&split, cwd, run.discovery)?;
            if let Some(review) = &split.review {
                check_notes(&review.notes, listed.changes.len())?;
                check_placement(review.placement, listed.has_children, split.rev.as_deref())?;
            }
            if listed.changes.is_empty() {
                return Ok(None);
            }
            Prepared {
                window: Window::Split(split),
                repo: run.discovery.of_resolve(cwd, None),
                listing: Some(Listing::Split(listed)),
            }
        }
        Window::Stack(mut stack) => {
            let cwd = need_cwd()?;
            let listed = stacked(cwd, stack.revset.as_deref(), run.discovery)?;
            if listed.commits.is_empty() {
                return Ok(None);
            }
            let repo = stack_repository(&mut stack.options, settings, cwd, run)?;
            Prepared { window: Window::Stack(stack), repo, listing: Some(Listing::Stack(listed)) }
        }
    }))
}

/// The repository at `cwd`, whose merge semantics go into the `options` of a stack window.
fn stack_repository(
    options: &mut merge_core::document::MergeOptions,
    settings: &Settings,
    cwd: &Path,
    run: Run<'_>,
) -> Result<RunRepository, CliError> {
    let mut repo = run.discovery.of_resolve(cwd, None);
    apply_semantics(
        options,
        SemanticsFlags::default(),
        settings,
        &mut repo,
        None,
        Some(cwd),
        run.env,
    )?;
    Ok(repo)
}

/// The one change that `review` is a proposal for. Each choice of `review` then names its copy
/// by the full commit ID.
///
/// # Errors
///
/// [`CliError`] outside a jj repository, for a repository that moved past `--listed-at`, and
/// for a choice that a converge refuses.
fn converge_proposed(
    revsets: &[String],
    review: &mut ConvergeReview,
    cwd: &Path,
    discovery: &Discovery,
) -> Result<Divergences, CliError> {
    let ConvergeReview { choices, listed_at, .. } = review;
    let request = ProposalRequest {
        revsets,
        listed_at,
        parents_of: choices.parents_of.as_deref(),
        description_of: choices.description_of.as_deref(),
        author_of: choices.author_of.as_deref(),
    };
    let ConvergeProposal { listed, parents, description, author } =
        converge_proposal(cwd, &request, discovery)?;
    let id = |copy: vcs::CommitId| copy.as_str().to_owned();
    *choices = ConvergeChoices {
        parents_of: parents.map(id),
        description_of: description.map(id),
        message: choices.message.take(),
        author_of: author.map(id),
    };
    Ok(listed)
}

/// The converge window; none when no change is divergent, which the report on `stdout` says.
fn prepare_converge(
    mut converge: Converge,
    settings: &Settings,
    cwd: &Path,
    run: Run<'_>,
    stdout: &mut impl Write,
) -> Result<Option<Prepared>, CliError> {
    let listed = match &mut converge.review {
        Some(review) => converge_proposed(&converge.revsets, review, cwd, run.discovery)?,
        None => divergences(cwd, &converge.revsets, run.discovery)?,
    };
    if listed.changes.is_empty() {
        show(stdout, &none_listed(&listed), ExitCode::Resolved)?;
        return Ok(None);
    }
    let repo = stack_repository(&mut converge.options, settings, cwd, run)?;
    let listing = Some(Listing::Converge(listed));
    Ok(Some(Prepared { window: Window::Converge(converge), repo, listing }))
}

/// The window `diff LEFT RIGHT` opens and its repository: the diff window on two files, in
/// the repository of the working directory or else of the right file, or the directory window
/// on two directories, where each file finds its own repository as it opens.
///
/// # Errors
///
/// [`CliError::DirDiff`] when one side is a directory and the other is not.
fn diff_form(
    diff: Diff,
    cwd: Option<&Path>,
    discovery: &Discovery,
) -> Result<(Window, RunRepository), CliError> {
    Ok(match dir_diff::pair(&diff.left, &diff.right)? {
        Pair::Files => {
            let repo = discovery.of_diff_tool(cwd, &diff.right);
            (Window::Diff(diff), repo)
        }
        Pair::Directories => (Window::DiffDirs(diff), discovery.find([])),
    })
}

/// The repository `diff` with no path lists the changes of: the one holding `cwd`, opened
/// now so a run outside any repository ends before a window opens. jj's snapshots read the
/// user's config.
///
/// # Errors
///
/// [`CliError::Native`] when no repository holds `cwd` or it cannot be opened.
fn changes_repository(cwd: &Path, discovery: &Discovery) -> Result<RunRepository, CliError> {
    let mut repo = discovery.find([cwd]);
    repo.require().map_err(merge_session::native::NativeError::from)?;
    Ok(repo)
}

/// Run a form that needs no window, with its report on `stdout`.
///
/// # Errors
///
/// [`CliError`] when the form fails.
fn batch_form(
    batch: Batch,
    settings: &Settings,
    cwd: Option<&Path>,
    run: Run<'_>,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<ExitCode, CliError> {
    let limit = run.discovery.limit();
    match batch {
        Batch::Headless { mut merge } => {
            let mut repo = run.discovery.of_merge(cwd, Some(&merge.output));
            choose_for(&mut merge, settings, cwd, &mut repo, run)?;
            headless(&merge, merge.commands.as_deref(), settings.line_ending, limit)
        }
        Batch::Edit { edit, commands } => edit_headless(&edit, commands.as_deref(), cwd, limit),
        Batch::Select { select, commands, listed_at } => {
            let cwd = cwd.ok_or(CliError::NoWorkingDirectory)?;
            let (selection, _) =
                git_selection(&select, listed_at.as_deref(), cwd, run.discovery, stdout)?;
            write_tree(&selection.tree, commands.as_deref(), limit)
        }
        Batch::SelectInspect { select, json } => {
            let cwd = cwd.ok_or(CliError::NoWorkingDirectory)?;
            let mut repo = select_repository(&select, cwd, run.discovery);
            let selection = git_select::open(cwd, &select, &mut repo)?;
            let (text, code) = inspect::selection_regions(&selection, select.action, json, limit)?;
            show(stdout, &text, code)
        }
        Batch::Resolve(mut resolve) => {
            let cwd = cwd.ok_or(CliError::NoWorkingDirectory)?;
            let (targets, mut repo) = resolve_prepare(&mut resolve, settings, cwd, run, stdout)?;
            if targets.is_empty() {
                return Ok(ExitCode::Resolved);
            }
            if let (Some(rev), Some(path)) = (resolve.in_commit(), &resolve.path) {
                return resolve_in_commit(
                    &resolve,
                    rev,
                    path,
                    settings.line_ending,
                    cwd,
                    run.discovery,
                    stdout,
                );
            }
            let streams = (stdout, stderr);
            resolve_headless(
                &resolve,
                settings.line_ending,
                limit,
                cwd,
                &targets,
                &mut repo,
                streams,
            )
        }
        Batch::ResolveInspect { resolve, json } => {
            let cwd = cwd.ok_or(CliError::NoWorkingDirectory)?;
            resolve_inspect(resolve, json, settings, cwd, run, stdout)
        }
        Batch::Inspect { files, output, title, options, semantics, json } => {
            let output = output.as_deref();
            let repo = run.discovery.of_merge(cwd, output);
            let mode = choose_semantics(semantics, settings, &repo, output, cwd, run.env)?;
            let language = files.language(output, title.as_deref());
            let ending = settings.line_ending;
            let (text, code) =
                inspect::inspect(&files, language, options, mode, ending, json, limit)?;
            show(stdout, &text, code)
        }
        Batch::DiffInspect { left, right, diff, json, unified } => {
            let (text, code) = match (dir_diff::pair(&left, &right)?, unified) {
                (Pair::Directories, None) => inspect::dirs_inspect(&left, &right, json, limit)?,
                (Pair::Directories, Some(_)) => return Err(CliError::UnifiedDirectories),
                (Pair::Files, None) => inspect::diff_inspect(&left, &right, &diff, json, limit)?,
                (Pair::Files, Some(context)) => {
                    let (patch, code) =
                        inspect::diff_unified(&left, &right, &diff, context, limit)?;
                    if run.reader == Reader::Terminal {
                        return show(stdout, &patch.text(), code);
                    }
                    return deliver(stdout, &patch.bytes(), code);
                }
            };
            show(stdout, &text, code)
        }
        Batch::ChangesInspect { rev, json } => {
            let cwd = cwd.ok_or(CliError::NoWorkingDirectory)?;
            let mut repo = changes_repository(cwd, run.discovery)?;
            let listing = merge_session::native::changed_files(&mut repo, rev.as_deref())?;
            let (text, code) = inspect::files_report("diff-changes", &listing.files, json)?;
            show(stdout, &text, code)
        }
        Batch::Install { vcs, diff_editor, config } => {
            let message = install::run(vcs, diff_editor, config.as_deref())?;
            show(stdout, &message, ExitCode::Resolved)
        }
        Batch::Jj(jj) => {
            let cwd = cwd.ok_or(CliError::NoWorkingDirectory)?;
            jj_native_batch(jj, cwd, run.discovery, stdout)
        }
    }
}

/// Run a jj-native form that needs no window (spec §7.5), with its report on `stdout`.
///
/// # Errors
///
/// [`CliError`] when the form fails.
fn jj_native_batch(
    batch: JjBatch,
    cwd: &Path,
    discovery: &Discovery,
    stdout: &mut impl Write,
) -> Result<ExitCode, CliError> {
    match batch {
        JjBatch::Stack { revset, json } => {
            let commits = merge_session::jj_native::stack(cwd, revset.as_deref(), discovery)?;
            let (text, code) = jj_native::stack_report(&commits, json)?;
            show(stdout, &text, code)
        }
        JjBatch::History { path, limit, json } => {
            let (path, versions) = merge_session::jj_native::history(cwd, &path, limit, discovery)?;
            let text = jj_native::history_report(&path, &versions, json)?;
            show(stdout, &text, ExitCode::Resolved)
        }
        JjBatch::Evolog { rev, limit, json } => {
            let evolog = merge_session::jj_native::evolog(cwd, rev.as_deref(), limit, discovery)?;
            let text = jj_native::evolog_report(&evolog, json)?;
            show(stdout, &text, ExitCode::Resolved)
        }
        JjBatch::Divergences { revsets, json } => {
            let (text, code) = converge::list(cwd, &revsets, json, discovery)?;
            show(stdout, &text, code)
        }
        JjBatch::Converge { revsets, choices, dry_run, json } => {
            let (text, code) =
                converge::headless(cwd, &revsets, &choices, dry_run, json, discovery)?;
            show(stdout, &text, code)
        }
        JjBatch::Interdiff { since, rev, json } => {
            let listing = merge_session::native::interdiff(cwd, &since, rev.as_deref(), discovery)?;
            let (text, code) = inspect::files_report("diff-changes", &listing.files, json)?;
            show(stdout, &text, code)
        }
        JjBatch::Absorb {
            paths,
            into,
            from,
            choices,
            commits,
            lines,
            placement,
            apply,
            listed_at,
            json,
        } => {
            let request = AbsorbRequest {
                into: into.as_deref(),
                from: from.as_deref(),
                choices: &choices,
                commits: &commits,
                lines: &lines,
                placement,
                apply,
                listed_at: listed_at.as_deref(),
                ..AbsorbRequest::default()
            };
            let absorbed = merge_session::jj_native::absorb(cwd, &paths, &request, discovery)?;
            let text = jj_native::absorb_report(&absorbed, apply, json)?;
            show(stdout, &text, ExitCode::Resolved)
        }
        JjBatch::Split { rev, paths, commits, to, lines, placement, apply, listed_at, json } => {
            let request = merge_session::jj_native::SplitRequest {
                rev: rev.as_deref(),
                paths: &[],
                commits: &commits,
                to: &to,
                lines: &lines,
                placement,
                apply,
                listed_at: listed_at.as_deref(),
            };
            let split = merge_session::jj_native::split(cwd, &paths, &request, discovery)?;
            show(stdout, &jj_native::split_report(&split, json)?, ExitCode::Resolved)
        }
    }
}

/// Open `resolve`'s repository and list its targets ([`resolve_targets`]); with a target,
/// choose the semantics and markers in `resolve`'s options for the first. The repository
/// stays open for the steps after.
///
/// # Errors
///
/// [`CliError`] when the repository, its conflicts or jj's config cannot be read, or the
/// semantics do not fit it.
fn resolve_prepare(
    resolve: &mut Resolve,
    settings: &Settings,
    cwd: &Path,
    run: Run<'_>,
    stdout: &mut impl Write,
) -> Result<(Vec<PathBuf>, RunRepository), CliError> {
    let mut repo = run.discovery.of_resolve(cwd, resolve.path.as_deref());
    if resolve.reuse && repo.kind() != Some(vcs::RepoKind::Jj) {
        return Err(resolve::ResolveError::NeedsJj("resolve --reuse").into());
    }
    let targets = resolve_targets(&mut repo, cwd, resolve.path.as_deref(), stdout)?;
    if let Some(first) = targets.first() {
        let (flags, output) = (resolve.semantics, Some(first.as_path()));
        apply_semantics(
            &mut resolve.options,
            flags,
            settings,
            &mut repo,
            output,
            Some(cwd),
            run.env,
        )?;
    }
    Ok((targets, repo))
}

/// `resolve PATH --inspect`: print the regions of the conflict at the path, loaded as
/// `resolve` loads it, on `stdout`: 0 without conflicts, 1 with (spec §7.4).
///
/// # Errors
///
/// [`CliError`] when the conflict cannot be loaded, as for `resolve PATH`.
fn resolve_inspect(
    mut resolve: Resolve,
    json: bool,
    settings: &Settings,
    cwd: &Path,
    run: Run<'_>,
    stdout: &mut impl Write,
) -> Result<ExitCode, CliError> {
    let (targets, mut repo) = resolve_prepare(&mut resolve, settings, cwd, run, stdout)?;
    let loaded = match (resolve.in_commit(), &resolve.path, targets.first()) {
        (Some(rev), Some(path), _) => resolve::load_at_commit(cwd, rev, path, run.discovery),
        (None, _, Some(target)) => resolve::load(&mut repo, cwd, target, resolve::Snapshot::Take),
        _ => return Ok(ExitCode::Resolved),
    };
    let opened = loaded?.open(resolve.options)?;
    let (text, code) = inspect::resolve_regions(&opened.doc, &opened.path, json)?;
    show(stdout, &text, code)
}

/// `absorb`'s hunks, listed once before its window opens, which shows them first. Under
/// `--review`, the listing has the choices of the proposal.
///
/// # Errors
///
/// [`CliError`] outside a jj repository, for a path outside it, or when `--into` does not
/// resolve. Under `--review`, also for a repository that moved past `--listed-at` and for a
/// choice that the listing refuses.
fn absorb_list(absorb: &Absorb, cwd: &Path, discovery: &Discovery) -> Result<Absorbed, CliError> {
    let review = absorb.review.as_ref();
    let request = AbsorbRequest {
        into: absorb.into.as_deref(),
        from: absorb.from.as_deref(),
        choices: review.map_or(&[], |review| &review.choices),
        commits: review.map_or(&[], |review| &review.commits),
        lines: review.map_or(&[], |review| &review.lines),
        placement: review.map_or_else(Placement::default, |review| review.placement),
        listed_at: review.map(|review| review.listed_at.as_str()),
        ..AbsorbRequest::default()
    };
    Ok(merge_session::jj_native::absorb(cwd, &absorb.paths, &request, discovery)?)
}

/// `split`'s changes, listed once before its window opens, which shows them first. Under
/// `--review`, the listing has the choices of the proposal.
///
/// # Errors
///
/// [`CliError`] outside a jj repository or for a path outside it. Under `--review`, also for
/// a repository that moved past `--listed-at` and for a choice that the listing refuses.
fn split_list(split: &Split, cwd: &Path, discovery: &Discovery) -> Result<SplitListed, CliError> {
    let review = split.review.as_ref();
    let request = SplitRequest {
        rev: split.rev.as_deref(),
        paths: &[],
        commits: review.map_or(&[], |review| &review.commits),
        to: review.map_or(&[], |review| &review.to),
        lines: review.map_or(&[], |review| &review.lines),
        placement: review.map_or_else(Placement::default, |review| review.placement),
        apply: false,
        listed_at: review.map(|review| review.listed_at.as_str()),
    };
    Ok(merge_session::jj_native::split(cwd, &split.paths, &request, discovery)?)
}

/// `resolve -r REV PATH --headless`: the automatic merge of the conflict in `rev`'s commit,
/// with `resolve`'s commands applied, written into the commit; on a dry run, only reported.
/// The report goes to `stdout`: 0 when the save resolves the conflict, else 1.
///
/// # Errors
///
/// [`CliError`] when the conflict cannot be loaded or changed by its commands, the result
/// cannot be written, or the repository refuses it.
fn resolve_in_commit(
    resolve: &Resolve,
    rev: &str,
    path: &Path,
    ending: OutputEnding,
    cwd: &Path,
    discovery: &Discovery,
    stdout: &mut impl Write,
) -> Result<ExitCode, CliError> {
    let loaded = resolve::load_at_commit(cwd, rev, path, discovery)?;
    let mut opened = loaded.open(resolve.options.clone())?;
    if let Some(token) = &resolve.listed_at {
        replay::check_listing(&opened.doc, token, replay::ListedBy::Resolve)?;
    }
    if resolve.reuse {
        let taken = reuse(&mut opened)?;
        show(stdout, &reuse_line(taken, resolve.dry_run), ExitCode::Resolved)?;
    }
    if let Some(commands) = &resolve.commands {
        replay::apply_file(&mut opened.doc, commands, discovery.limit().for_own_files())?;
    }
    let output = encoded(&opened.doc, ending, opened.path.as_std_path())?;
    let commit = match &opened.destination {
        Destination::Commit(commit) => commit,
        file @ (Destination::File { .. } | Destination::Selection(_)) => {
            return Ok(output.save(file, None)?.code);
        }
    };
    let rewrite = commit
        .write(output.bytes(), resolve.dry_run)
        .map_err(|source| CliError::Rewrite { path: opened.path.clone(), source })?;
    let code = output.code();
    show(stdout, &jj_native::rewrite_report(&opened.path, &rewrite, resolve.dry_run), code)
}

/// Write each target's automatic merge, with `resolve`'s commands applied, to its
/// working-tree file: 0 when every one resolved, else 1. Without a path, a target `resolve`
/// refuses is skipped, its reason on `stderr`, and counts as unresolved. The commands file
/// reads under `limit`.
///
/// # Errors
///
/// [`CliError`] for the first target that cannot be loaded, changed by its commands, or
/// written, refusals aside; the targets before it stay written.
fn resolve_headless(
    resolve: &Resolve,
    ending: OutputEnding,
    limit: ByteLimit,
    cwd: &Path,
    targets: &[PathBuf],
    repo: &mut RunRepository,
    (stdout, stderr): (&mut impl Write, &mut impl Write),
) -> Result<ExitCode, CliError> {
    // Without a path, the list snapshotted `repo`, and each save is recorded through it, so
    // each load reads at the step before without scanning the working tree again.
    let snapshot =
        if resolve.path.is_none() { resolve::Snapshot::Taken } else { resolve::Snapshot::Take };
    targets.iter().try_fold(ExitCode::Resolved, |code, target| {
        let opened = resolve::load(repo, cwd, target, snapshot)
            .and_then(|loaded| loaded.open(resolve.options.clone()));
        let mut opened = match opened {
            Err(error) if resolve.path.is_none() && error.is_refusal() => {
                return Ok(report(stderr, &format!("{PROGRAM}: {error}\n"), ExitCode::Conflicts));
            }
            opened => opened?,
        };
        if let Some(token) = &resolve.listed_at {
            replay::check_listing(&opened.doc, token, replay::ListedBy::Resolve)?;
        }
        if resolve.reuse {
            let taken = reuse(&mut opened)?;
            show(stdout, &reuse_line(taken, resolve.dry_run), ExitCode::Resolved)?;
        }
        if let Some(path) = &resolve.commands {
            replay::apply_file(&mut opened.doc, path, limit.for_own_files())?;
        }
        let output = encoded(&opened.doc, ending, opened.destination.name())?;
        let written = if resolve.dry_run {
            output.code()
        } else {
            let written = output.save(&opened.destination, Some(repo))?;
            let note = match written.recorded {
                Recorded::StaleWorkingCopy => Some(Cow::Borrowed(STALE_WORKING_COPY)),
                Recorded::LeftAlone => Some(Cow::Owned(format!(
                    "{}: {INDEX_LEFT_ALONE}",
                    opened.destination.name().display()
                ))),
                Recorded::Held => None,
            };
            note.map_or(written.code, |note| {
                report(stderr, &format!("{PROGRAM}: {note}\n"), written.code)
            })
        };
        Ok(if written == ExitCode::Resolved { code } else { written })
    })
}

/// Take the newest earlier resolution of every unresolved conflict region of `opened`'s
/// merge, as one step (spec §7.5.5). Gives the number of regions taken.
///
/// # Errors
///
/// [`CliError::Resolve`] for a conflict no jj repository holds, or when the evolog cannot be
/// read; [`CliError::Reuse`] when the take does not apply.
fn reuse(opened: &mut resolve::Opened) -> Result<usize, CliError> {
    let source = opened
        .destination
        .earlier_source(opened.repo)
        .ok_or(resolve::ResolveError::NeedsJj("resolve --reuse"))?;
    let found = source.find()?;
    let pairs = found.iter().map(|earlier| (&earlier.conflict, &earlier.resolved));
    let Some((take, taken)) =
        merge_core::earlier::Earlier::find(&opened.doc, pairs).take_all(&opened.doc)
    else {
        return Ok(0);
    };
    opened.doc.apply(take).map_err(CliError::Reuse)?;
    Ok(taken)
}

/// What `resolve --reuse` reports: the regions it took, or with `dry_run` would take.
fn reuse_line(taken: usize, dry_run: bool) -> String {
    let verb = if dry_run { "would reuse" } else { "reused" };
    let noun = if taken == 1 { "resolution" } else { "resolutions" };
    format!("{verb} {taken} earlier {noun}\n")
}

/// The files `resolve` works on: `path`, relative to `cwd`; without one, every conflicted
/// file of the run's repository `repo`, after the list of them, one per line, relative to the
/// root, on `stdout`. None, after `no conflicted files`, when there are none. `repo` stays
/// open for the steps after.
///
/// # Errors
///
/// [`CliError::Resolve`] when there is no repository or its conflicts cannot be read.
pub fn resolve_targets(
    repo: &mut RunRepository,
    cwd: &Path,
    path: Option<&Path>,
    stdout: &mut impl Write,
) -> Result<Vec<PathBuf>, CliError> {
    if let Some(path) = path {
        return Ok(vec![cwd.join(path)]);
    }
    let listed = resolve::conflicted(repo)?;
    if listed.paths.is_empty() {
        show(stdout, NO_CONFLICTS, ExitCode::Resolved)?;
    }
    for path in &listed.paths {
        show(stdout, &format!("{path}\n"), ExitCode::Resolved)?;
    }
    Ok(listed.paths.iter().map(|path| listed.root.join(path).into_std_path_buf()).collect())
}

/// What `resolve` without a path prints when nothing is conflicted.
const NO_CONFLICTS: &str = "no conflicted files\n";

/// The config file's settings, and the lines it could not use. Each such line is reported on
/// `stderr` and leaves its key as it was, so a merge started by git or jj still runs.
fn read_settings(path: &Path, stderr: &mut impl Write) -> (Settings, Vec<String>) {
    let loaded = settings::load(path);
    let errors: Vec<_> = loaded.errors.iter().map(ToString::to_string).collect();
    for error in &errors {
        report(stderr, &format!("{PROGRAM}: {error}\n"), ExitCode::Resolved);
    }
    (loaded.settings, errors)
}

/// Write `message` to `stderr` with its unusual characters escaped, so text from a file or a
/// repository shows as text and runs no terminal escape sequence (spec §6.1), and give
/// `code`. A stderr that cannot be written leaves only the code: no stream is left to say so.
fn report(stderr: &mut impl Write, message: &str, code: ExitCode) -> ExitCode {
    let _ = stderr.write_all(merge_core::unusual::escaped(message).as_bytes());
    code
}

/// Write `message` to `stdout` escaped as [`report`] escapes it, and give `code`.
///
/// # Errors
///
/// As [`deliver`].
fn show(stdout: &mut impl Write, message: &str, code: ExitCode) -> Result<ExitCode, CliError> {
    deliver(stdout, merge_core::unusual::escaped(message).as_bytes(), code)
}

/// Write `bytes` to `stdout` and flush it, and give `code`. A reader that closed the pipe
/// stopped reading by choice, so `code` stands (spec §6.2).
///
/// # Errors
///
/// [`CliError::Output`] when stdout takes the bytes only in part, or none.
fn deliver(stdout: &mut impl Write, bytes: &[u8], code: ExitCode) -> Result<ExitCode, CliError> {
    match stdout.write_all(bytes).and_then(|()| stdout.flush()) {
        Ok(()) => Ok(code),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(code),
        Err(error) => Err(CliError::Output(error)),
    }
}

/// The code of `result`, or its error reported on `stderr` and [`ExitCode::Error`].
fn or_report(result: Result<ExitCode, CliError>, stderr: &mut impl Write) -> ExitCode {
    result.unwrap_or_else(|e| report(stderr, &format!("{PROGRAM}: {e}\n"), ExitCode::Error))
}

/// Write the automatic merge, with the commands in the file at `commands` applied, and
/// conflict markers for unresolved regions, its line endings made as `ending` says.
///
/// # Errors
///
/// [`CliError`] when the output's directory is missing, an input or the command file cannot be
/// read, an input cannot be decoded, the labels do not fit, a command does not parse or apply,
/// or the output cannot be written.
/// Only the last leaves the output changed, and then only by the atomic write's rules.
pub fn headless(
    merge: &Merge,
    commands: Option<&Path>,
    ending: OutputEnding,
    limit: ByteLimit,
) -> Result<ExitCode, CliError> {
    merge_session::check_output_dir(&merge.output)?;
    let mut document =
        load(&merge.files, merge.options.clone(), merge.labels.clone(), merge.language(), limit)?;
    if let Some(token) = &merge.listed_at {
        replay::check_listing(&document, token, replay::ListedBy::Inspect)?;
    }
    if let Some(path) = commands {
        replay::apply_file(&mut document, path, limit.for_own_files())?;
    }
    let output = encoded(&document, ending, &merge.output)?;
    Ok(output.write(&merge.output).map_err(SessionError::from)?)
}

/// Write `edit`'s OUTPUT: RIGHT with the commands in the file at `commands` applied, each
/// line with its own ending.
///
/// # Errors
///
/// As [`headless`].
fn edit_headless(
    edit: &Edit,
    commands: Option<&Path>,
    cwd: Option<&Path>,
    limit: ByteLimit,
) -> Result<ExitCode, CliError> {
    // Without a working directory, a relative path stays relative.
    let cwd = cwd.unwrap_or(Path::new(""));
    if edit_tree::is_tree(edit, cwd) {
        return edit_tree_headless(edit, commands, limit);
    }
    let Some((mut document, target)) = edit::load(edit, cwd, limit)? else {
        return Ok(ExitCode::Resolved);
    };
    if let Some(path) = commands {
        replay::apply_file(&mut document, path, limit.for_own_files())?;
    }
    let output = encoded(&document, OutputEnding::Keep, &edit.output)?;
    Ok(output.save(&Destination::Selection(target), None)?.code)
}

/// [`edit_headless`] for two trees: each line of the command file names its path.
///
/// # Errors
///
/// [`CliError`] as [`edit_headless`], and when the selection keeps a file where another path
/// needs a directory.
fn edit_tree_headless(
    edit: &Edit,
    commands: Option<&Path>,
    limit: ByteLimit,
) -> Result<ExitCode, CliError> {
    write_tree(&Tree::read(edit.clone(), limit)?, commands, limit)
}

/// The repository `select` works in: that of `cwd` or of the first path given.
fn select_repository(select: &Select, cwd: &Path, discovery: &Discovery) -> RunRepository {
    discovery.of_resolve(cwd, select.paths.first().map(PathBuf::as_path))
}

/// The changes `select` chooses among in its repository, whose token must be `listed_at`, when
/// given. The paths left out, and that nothing is left to choose, go to `stdout`.
///
/// # Errors
///
/// [`CliError::EditTree`] as [`git_select::open`] and [`Selection::check_listing`], and [`CliError::Output`] when `stdout`
/// takes no text.
fn git_selection(
    select: &Select,
    listed_at: Option<&str>,
    cwd: &Path,
    discovery: &Discovery,
    stdout: &mut impl Write,
) -> Result<(Selection, RunRepository), CliError> {
    let mut repo = select_repository(select, cwd, discovery);
    let selection = git_select::open(cwd, select, &mut repo)?;
    if let Some(token) = listed_at {
        selection.check_listing(select.action, token)?;
    }
    for left in &selection.left {
        show(stdout, &format!("{left}\n"), ExitCode::Resolved)?;
    }
    if selection.tree.entries().is_empty() {
        let command = git_select::command(select.action);
        show(stdout, &format!("no changes to {command}\n"), ExitCode::Resolved)?;
    }
    Ok((selection, repo))
}

/// Write the selection `commands` makes in `tree`, every change kept but those they drop.
///
/// # Errors
///
/// As [`edit_tree_headless`].
fn write_tree(
    tree: &Tree,
    commands: Option<&Path>,
    limit: ByteLimit,
) -> Result<ExitCode, CliError> {
    let replayed = commands
        .map(|path| replay::apply_tree_file(tree, path, limit.for_own_files(), limit))
        .transpose()?
        .unwrap_or_default();
    let chosen = replayed
        .iter()
        .map(|(&ix, replayed)| {
            let path = tree.entries()[ix].path();
            Ok((ix, Chosen::Edited(encoded(&replayed.document, OutputEnding::Keep, path)?)))
        })
        .collect::<Result<_, SessionError>>()?;
    tree.write(&chosen)?;
    Ok(ExitCode::Resolved)
}

/// `document`'s output as a save to `path` writes it.
///
/// # Errors
///
/// [`SessionError::Encode`], naming `path`, when the output encoding cannot hold the result.
fn encoded(
    document: &MergeDocument,
    ending: OutputEnding,
    path: &Path,
) -> Result<EncodedOutput, SessionError> {
    EncodedOutput::new(document, ending)
        .map_err(|source| SessionError::Encode { path: path.to_owned(), source })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use merge_core::testing::patch_headers;

    use super::*;

    fn run_args(args: &[&str]) -> (Outcome, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let outcome = run(
            std::iter::once(PROGRAM).chain(args.iter().copied()),
            None,
            &mut out,
            Reader::Program,
            &mut err,
        );
        let text = |b: Vec<u8>| String::from_utf8(b).expect("utf-8");
        (outcome, text(out), text(err))
    }

    /// A stdout that takes `room` bytes, then fails each write with `kind`.
    struct Failing {
        taken: Vec<u8>,
        room: usize,
        kind: io::ErrorKind,
    }

    impl Failing {
        fn new(room: usize, kind: io::ErrorKind) -> Self {
            Self { taken: Vec::new(), room, kind }
        }
    }

    impl Write for Failing {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let n = buf.len().min(self.room - self.taken.len());
            if n == 0 {
                return Err(self.kind.into());
            }
            self.taken.extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Run `args` with stdout `out`, read as `reader`; gives the outcome and stderr.
    fn run_into(args: &[&OsStr], out: &mut Failing, reader: Reader) -> (Outcome, String) {
        let mut err = Vec::new();
        let program = OsStr::new(PROGRAM);
        let outcome =
            run(std::iter::once(program).chain(args.iter().copied()), None, out, reader, &mut err);
        (outcome, String::from_utf8(err).unwrap())
    }

    /// Two files that differ in their one line.
    fn differing() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (left, right) = (dir.path().join("l"), dir.path().join("r"));
        std::fs::write(&left, "a\n").unwrap();
        std::fs::write(&right, "b\n").unwrap();
        (dir, left, right)
    }

    fn no_room_message() -> String {
        format!(
            "triad-merge: cannot write to stdout: {}\n",
            io::Error::from(io::ErrorKind::StorageFull)
        )
    }

    #[test]
    fn a_report_stdout_cannot_take_exits_3_and_says_why() {
        let (_dir, left, right) = differing();
        let mut out = Failing::new(0, io::ErrorKind::StorageFull);
        let args =
            [OsStr::new("diff"), OsStr::new("--inspect"), left.as_os_str(), right.as_os_str()];
        let (outcome, err) = run_into(&args, &mut out, Reader::Program);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(err, no_room_message());
    }

    #[test]
    fn a_patch_cut_short_by_a_full_disk_exits_3_after_the_bytes_written() {
        let (_dir, left, right) = differing();
        let mut out = Failing::new(3, io::ErrorKind::StorageFull);
        let args = [
            OsStr::new("diff"),
            OsStr::new("--inspect"),
            OsStr::new("--unified"),
            left.as_os_str(),
            right.as_os_str(),
        ];
        let (outcome, err) = run_into(&args, &mut out, Reader::Program);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out.taken, b"---");
        assert_eq!(err, no_room_message());
    }

    #[test]
    fn a_patch_whose_reader_stops_keeps_the_diffs_code() {
        let (_dir, left, right) = differing();
        let mut out = Failing::new(3, io::ErrorKind::BrokenPipe);
        let args = [
            OsStr::new("diff"),
            OsStr::new("--inspect"),
            OsStr::new("--unified"),
            left.as_os_str(),
            right.as_os_str(),
        ];
        let (outcome, err) = run_into(&args, &mut out, Reader::Program);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Conflicts));
        assert_eq!(err, "");
    }

    #[test]
    fn help_stdout_cannot_take_exits_3() {
        let mut out = Failing::new(0, io::ErrorKind::StorageFull);
        let (outcome, err) = run_into(&[OsStr::new("--help")], &mut out, Reader::Program);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(err, no_room_message());
    }

    #[test]
    fn a_patch_shown_in_a_terminal_escapes_its_hidden_characters() {
        let dir = tempfile::tempdir().unwrap();
        let (left, right) = (dir.path().join("l"), dir.path().join("r"));
        std::fs::write(&left, "a\r\n").unwrap();
        std::fs::write(&right, "b\u{202E}\r\n").unwrap();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let args = [PROGRAM.as_ref(), "diff".as_ref(), "--inspect".as_ref(), "--unified".as_ref()]
            .into_iter()
            .chain([left.as_os_str(), right.as_os_str()]);
        let outcome = run(args, None, &mut out, Reader::Terminal, &mut err);
        assert!(matches!(outcome, Outcome::Exit(ExitCode::Conflicts)));
        let expected =
            format!("{}@@ -1 +1 @@\n-a\\u000d\n+b\\u202e\\u000d\n", patch_headers(&left, &right));
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }

    #[test]
    fn an_error_shows_the_escape_sequences_of_a_path_as_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = dir.path().join("a\u{1B}[2Jb\u{202E}");
        let base = base.to_str().expect("utf-8");
        let (outcome, out, err) = run_args(&["inspect", base, base, base]);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out, "");
        assert!(err.contains(r"a\u001b[2Jb\u202e"), "{err:?}");
        assert!(!err.contains(['\u{1B}', '\u{202E}']), "{err:?}");
    }

    #[test]
    fn resolve_without_a_working_directory_fails_with_3() {
        let invocation = args::parse([PROGRAM, "resolve", "--headless"]).expect("valid arguments");
        let Invocation::Batch(batch @ Batch::Resolve(_)) = invocation else {
            panic!("a headless resolve, got {invocation:?}");
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let (env, discovery) = (Env::default(), Discovery::default());
        let run = Run { env: &env, discovery: &discovery, reader: Reader::Program };
        let result = batch_form(batch, &Settings::default(), None, run, &mut out, &mut err);
        assert!(matches!(result, Err(CliError::NoWorkingDirectory)), "{result:?}");
        assert_eq!((out, err), (Vec::new(), Vec::new()), "the caller reports the error");

        let invocation = args::parse([PROGRAM, "resolve"]).expect("valid arguments");
        let Invocation::Window(window @ Window::Resolve(_)) = invocation else {
            panic!("a resolve window, got {invocation:?}");
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let settings = Settings::default();
        let outcome = window_form(window, settings, Vec::new(), None, run, &mut out, &mut err);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out, b"");
        assert_eq!(
            String::from_utf8(err).expect("utf-8"),
            "triad-merge: cannot find the working directory\n"
        );
    }

    #[test]
    fn labels_that_do_not_fit_are_an_error() {
        use merge_core::document::{LabelCountError, Labels, MergeOptions};
        use merge_session::invocation::{DiffFlags, MergeFiles, SemanticsFlags};

        let fixture = |f: &str| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/core/clean-merge")
                .join(f)
        };
        let merge = Merge {
            files: MergeFiles {
                base: fixture("base"),
                left: fixture("left"),
                right: fixture("right"),
            },
            output: fixture("never-written"),
            options: MergeOptions::default(),
            flags: DiffFlags::default(),
            semantics: SemanticsFlags::default(),
            labels: Labels::new(vec!["l".to_owned()], vec![]),
            title: None,
            commands: None,
            listed_at: None,
        };
        let error = headless(&merge, None, OutputEnding::Keep, ByteLimit::DEFAULT)
            .expect_err("one label for two sides");
        assert!(
            matches!(
                error,
                CliError::Session(SessionError::Labels(LabelCountError {
                    label_sides: 1,
                    label_bases: 0,
                    sides: 2
                }))
            ),
            "{error:?}"
        );
        assert!(!merge.output.exists());
    }

    #[test]
    fn help_goes_to_stdout_and_exits_0() {
        let (outcome, out, err) = run_args(&["--help"]);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Resolved));
        assert!(out.starts_with("Three-way merge and two-way diff\n"), "{out}");
        assert_eq!(err, "");
    }

    #[test]
    fn a_rejected_argument_goes_to_stderr_and_exits_3() {
        let (outcome, out, err) = run_args(&["--bogus"]);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out, "");
        assert!(err.starts_with("error: unexpected argument '--bogus' found\n"), "{err}");
    }

    #[test]
    fn a_usage_error_names_the_program_and_exits_3() {
        let (outcome, out, err) = run_args(&["b", "l", "r"]);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out, "");
        assert_eq!(err, "triad-merge: a merge needs an output: -o OUTPUT or a fourth file\n");
    }

    #[test]
    fn window_forms_go_back_to_the_binary() {
        let (outcome, out, err) = run_args(&["b", "l", "r", "o"]);
        assert!(
            matches!(&outcome, Outcome::Window(form) if matches!(form.window, Window::Merge(_))),
            "{outcome:?}"
        );
        assert_eq!((out.as_str(), err.as_str()), ("", ""));
        let (outcome, _, _) = run_args(&[]);
        let Outcome::Window(form) = outcome else {
            panic!("an open dialog, got {outcome:?}");
        };
        let WindowForm { window, settings, settings_errors, cwd, repo, listing, journal_dir } =
            *form;
        assert_eq!(window, Window::OpenDialog);
        assert_eq!(settings, Settings::default());
        assert_eq!(settings_errors, Vec::<String>::new());
        assert_eq!(cwd, std::env::current_dir().ok());
        assert_eq!(repo.found(), RunRepository::none().found());
        assert!(listing.is_none(), "the open dialog lists nothing");
        assert_eq!(journal_dir, merge_session::journal_dir());
    }

    /// The stderr line for an output whose directory `dir` is missing.
    fn missing_dir_message(output: &Path, dir: &Path) -> String {
        let source = std::fs::metadata(dir).expect_err("the directory is missing");
        format!("triad-merge: cannot write {}: {}: {source}\n", output.display(), dir.display())
    }

    #[test]
    fn a_merge_window_with_an_output_in_a_missing_directory_exits_3() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let missing = tmp.path().join("missing");
        let output = missing.join("out.txt");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/core/clean-merge");
        let [base, left, right] = ["base", "left", "right"].map(|f| fixture.join(f));
        let args = [&base, &left, &right, &output].map(|p| p.to_str().expect("utf-8 path"));
        let (outcome, out, err) = run_args(&args);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out, "");
        assert_eq!(err, missing_dir_message(&output, &missing));
    }

    #[test]
    fn headless_with_an_output_in_a_missing_directory_exits_3() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let missing = tmp.path().join("missing");
        let output = missing.join("out.txt");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/core/clean-merge");
        let [base, left, right] = ["base", "left", "right"].map(|f| fixture.join(f));
        let args = ["--headless", "-o"]
            .into_iter()
            .chain([&output, &base, &left, &right].map(|p| p.to_str().expect("utf-8 path")))
            .collect::<Vec<_>>();
        let (outcome, out, err) = run_args(&args);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out, "");
        assert_eq!(err, missing_dir_message(&output, &missing));
        assert!(!missing.exists());
    }

    #[test]
    fn a_diff_of_two_directories_opens_the_directory_window() {
        let dir = tempfile::tempdir().expect("tempdir");
        let [left, right] = ["l", "r"].map(|side| dir.path().join(side));
        for side in [&left, &right] {
            std::fs::create_dir(side).expect("dir");
        }
        let [l, r] = [&left, &right].map(|p| p.to_str().expect("utf-8"));
        let (outcome, out, err) = run_args(&["diff", l, r, "--readonly-left"]);
        let Outcome::Window(form) = outcome else {
            panic!("{outcome:?} {err}");
        };
        let Window::DiffDirs(diff) = &form.window else {
            panic!("the directory window, got {:?}", form.window);
        };
        assert_eq!((&diff.left, &diff.right, diff.readonly_left), (&left, &right, true));
        assert_eq!((out.as_str(), err.as_str()), ("", ""));
    }

    #[test]
    fn a_diff_of_a_directory_and_a_file_exits_3() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("f");
        std::fs::write(&file, "x\n").expect("written");
        let [d, f] = [dir.path(), &file].map(|p| p.to_str().expect("utf-8"));
        let (outcome, out, err) = run_args(&["diff", f, d]);
        assert_eq!(outcome.exit_code(), Some(ExitCode::Error));
        assert_eq!(out, "");
        assert_eq!(
            err,
            format!(
                "triad-merge: diff takes two files or two directories: {d} is a directory, {f} is not\n"
            )
        );
    }

    #[test]
    fn a_diff_of_one_file_carries_that_files_repository_to_the_window() {
        let git = vcs_git::testing::Fixture::new();
        let file = git.write("src/a.txt", b"a\n");
        let (outcome, _, err) = run_args(&["diff", file.as_str()]);
        let Outcome::Window(mut form) = outcome else {
            panic!("{outcome:?} {err}");
        };
        let repo = form.repo.require().expect("the file's repository");
        assert_eq!(repo.kind(), vcs::RepoKind::Git);
        assert_eq!(repo.root().as_std_path(), dunce::canonicalize(git.root()).unwrap());
    }

    #[test]
    fn a_window_form_carries_the_settings_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.triad");
        std::fs::write(&path, "font-size = 14\nscroll-sync = false\n").expect("written");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let outcome = run([PROGRAM], Some(&path), &mut out, Reader::Program, &mut err);
        let Outcome::Window(form) = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(
            form.settings,
            Settings { font_size: 14., scroll_sync: false, ..Settings::default() }
        );
    }

    /// `show-config` with `extra` arguments over a config file holding `text`: the exit code,
    /// stdout and stderr.
    fn show_config(text: &str, extra: &[&str]) -> (ExitCode, String, String, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.triad");
        std::fs::write(&path, text).expect("written");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let args = [PROGRAM, "show-config"].into_iter().chain(extra.iter().copied());
        let Outcome::Exit(code) = run(args, Some(&path), &mut out, Reader::Program, &mut err)
        else {
            panic!("show-config opens no window");
        };
        let text = |bytes| String::from_utf8(bytes).expect("UTF-8");
        (code, text(out), text(err), path)
    }

    #[test]
    fn show_config_prints_the_settings_in_effect() {
        let (code, out, err, _) = show_config("font-size = 14\nshow-base-pane = true\n", &[]);
        assert_eq!((code, err.as_str()), (ExitCode::Resolved, ""));
        let expected = settings::render(
            &Settings { font_size: 14., base_pane: true, ..Settings::default() },
            false,
        );
        assert_eq!(out, expected);
        assert!(out.contains("\nfont-size = 14\n"), "{out}");
    }

    #[test]
    fn show_config_default_ignores_the_file_and_docs_adds_descriptions() {
        let (code, out, _, _) = show_config("font-size = 14\n", &["--default"]);
        assert_eq!(code, ExitCode::Resolved);
        assert_eq!(out, settings::render(&Settings::default(), false));
        assert!(out.contains("\nfont-size = 10\n"), "{out}");
        let (_, docs, _, _) = show_config("", &["--default", "--docs"]);
        assert!(docs.starts_with("# Whose merge rules apply"), "{docs}");
    }

    #[test]
    fn show_config_with_a_bad_line_prints_the_rest_and_exits_3() {
        let (code, out, err, path) = show_config("font-size = 14\nnonsense\n", &[]);
        assert_eq!(code, ExitCode::Error);
        assert!(out.contains("\nfont-size = 14\n"), "{out}");
        assert_eq!(err, format!("{PROGRAM}: {}:2: expected `key = value`\n", path.display()));
    }

    #[test]
    fn a_window_form_carries_the_config_file_s_bad_lines_for_the_banner() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.triad");
        std::fs::write(&path, "nonsense\nfont-size = 14\nshade = red\n").expect("written");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let Outcome::Window(form) =
            run([PROGRAM], Some(&path), &mut out, Reader::Program, &mut err)
        else {
            panic!("{}", String::from_utf8_lossy(&err));
        };
        let shown = path.display();
        assert_eq!(
            form.settings_errors,
            vec![
                format!("{shown}:1: expected `key = value`"),
                format!("{shown}:3: unknown setting `shade`"),
            ]
        );
        assert_eq!(form.settings.font_size, 14.);
    }

    #[test]
    fn a_window_form_from_a_clean_config_file_has_no_bad_lines() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let Outcome::Window(form) = run([PROGRAM], None, &mut out, Reader::Program, &mut err)
        else {
            panic!("{}", String::from_utf8_lossy(&err));
        };
        assert_eq!(form.settings_errors, Vec::<String>::new());
    }

    /// The settings the command line takes (spec §6.4): five merge options and the read limit.
    const FLAGS: [&str; 6] = [
        "merge-semantics",
        "same-change",
        "hunk-level",
        "diff-algorithm",
        "ignore-whitespace",
        "max-file-size-mib",
    ];

    #[test]
    fn only_the_merge_options_and_the_read_limit_are_flags() {
        let changed = Settings {
            semantics: merge_config::settings::Choice::Git,
            same_change: Some(merge_core::merge3::SameChange::Keep),
            hunk_level: Some(merge_core::merge3::HunkLevel::Word),
            ..Settings::default()
        };
        for line in settings::render(&changed, false).lines() {
            let (key, value) = line.split_once(" =").expect("a key = value line");
            let flag = format!("--{key}={}", value.trim_start());
            let parsed =
                args::parse_with(os(&[PROGRAM, &flag, "b", "l", "r", "o"]), &Settings::default());
            if FLAGS.contains(&key) {
                assert!(
                    matches!(parsed, Ok(Invocation::Window(Window::Merge(_)))),
                    "{flag}: {parsed:?}"
                );
            } else {
                let Err(ParseError::Clap(error)) = parsed else {
                    panic!("{flag}: {parsed:?}");
                };
                assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument, "{flag}");
            }
        }
    }

    #[test]
    fn the_read_limit_flag_sets_the_windows_limit_in_every_form() {
        let three_mib = ByteLimit::from_mib(3).expect("a limit");
        for args in [
            &["--max-file-size-mib=3", "b", "l", "r", "o"][..],
            &["diff", "--max-file-size-mib", "3", "l", "r"],
        ] {
            let (outcome, _, err) = run_args(args);
            let Outcome::Window(form) = outcome else {
                panic!("{args:?}: {outcome:?} {err}");
            };
            assert_eq!(form.settings.max_file_size, three_mib, "{args:?}");
        }
    }

    #[test]
    fn a_read_limit_flag_under_1_mib_exits_3() {
        for value in ["0", "-1", "1.5", "x"] {
            let flag = format!("--max-file-size-mib={value}");
            let (outcome, out, err) = run_args(&[&flag, "b", "l", "r", "o"]);
            assert_eq!((outcome.exit_code(), out.as_str()), (Some(ExitCode::Error), ""), "{value}");
            assert!(
                err.contains(&format!("invalid value '{value}' for '--max-file-size-mib <MIB>'")),
                "{err}"
            );
        }
    }

    #[test]
    fn the_blame_flag_shows_the_origins_and_its_value_sets_their_id() {
        use merge_config::settings::RevisionId::{self, Change, Commit};
        let shown = |args: &[&str], stored: RevisionId| {
            let stored = Settings { revision_id: stored, ..Settings::default() };
            let (_, settings) =
                args::parse_over(os(&[&[PROGRAM], args].concat()), stored).expect("a window");
            (settings.origin_column, settings.revision_id)
        };
        assert_eq!(shown(&["diff", "l", "r"], Commit), (false, Commit), "no flag");
        // The bare flag keeps the ID of the file, and takes no file for its value.
        assert_eq!(shown(&["diff", "--blame", "a.rs"], Change), (true, Change));
        assert_eq!(shown(&["diff", "--blame", "a.rs"], Commit), (true, Commit));
        assert_eq!(shown(&["diff", "a.rs", "--blame=commit"], Change), (true, Commit));
        assert_eq!(shown(&["--blame=change", "b", "l", "r", "o"], Commit), (true, Change));
        let review = &["converge", "--review", "--listed-at", "x"];
        for form in [
            &["diff"][..],
            &["resolve"],
            &["stack"],
            &["history", "a.rs"],
            &["converge"],
            review,
            &[],
        ] {
            assert_eq!(shown(&[form, &["--blame"]].concat(), Change), (true, Change), "{form:?}");
        }
    }

    #[test]
    fn the_blame_flag_is_refused_without_a_window_that_shows_origins() {
        for form in [
            &["--headless", "b", "l", "r", "o"][..],
            &["diff", "--inspect", "l", "r"],
            &["diff", "--since", "x"],
            &["resolve", "--headless"],
            &["stack", "--list"],
            &["history", "a.rs", "--json"],
            &["converge", "--list"],
            &["converge", "--json"],
            &["converge", "--headless"],
        ] {
            let parsed = args::parse_with(
                os(&[&[PROGRAM], form, &["--blame"]].concat()),
                &Settings::default(),
            );
            assert!(
                matches!(parsed, Err(ParseError::Usage(args::UsageError::BlameWithoutOrigins))),
                "{form:?}: {parsed:?}"
            );
        }
    }

    #[test]
    fn a_command_whose_windows_show_no_origins_does_not_know_the_blame_flag() {
        for form in [
            &["inspect", "b", "l", "r"][..],
            &["edit", "l", "r", "o"],
            &["stage"],
            &["evolog"],
            &["absorb"],
            &["split"],
            &["install", "--jj"],
            &["show-config"],
        ] {
            let parsed = args::parse_with(
                os(&[&[PROGRAM], form, &["--blame"]].concat()),
                &Settings::default(),
            );
            let Err(ParseError::Clap(error)) = parsed else {
                panic!("{form:?}: {parsed:?}");
            };
            assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument, "{form:?}");
        }
    }

    #[test]
    fn a_blame_value_other_than_change_or_commit_exits_3() {
        for value in ["", "x", "Change"] {
            let (outcome, out, err) = run_args(&["diff", &format!("--blame={value}"), "l", "r"]);
            assert_eq!((outcome.exit_code(), out.as_str()), (Some(ExitCode::Error), ""), "{value}");
            assert!(err.contains("--blame"), "{err}");
        }
    }

    #[test]
    fn a_config_key_on_the_command_line_exits_3_and_writes_nothing_to_stdout() {
        let (outcome, out, err) = run_args(&["--font-size=12", "b", "l", "r", "o"]);
        assert_eq!((outcome.exit_code(), out.as_str()), (Some(ExitCode::Error), ""));
        assert!(err.contains("unexpected argument '--font-size'"), "{err}");
    }

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    /// `--review` lists the proposal before its window opens, as `--apply` checks it
    /// (spec §7.5.3, §7.5.6).
    mod review {
        use merge_session::invocation::{
            Absorb, AbsorbReview, Converge, ConvergeChoices, ConvergeReview, Split, SplitReview,
        };
        use merge_session::jj_native::{Goes, HunkChoice, Placement, Stay};

        use super::*;

        /// The window form `window` prepares in `cwd`, without the user's config.
        fn prepared(window: Window, cwd: &Path) -> Result<Option<Prepared>, CliError> {
            let env = Env::default();
            let discovery = Discovery::from_env(&env);
            let run = Run { env: &env, discovery: &discovery, reader: Reader::Program };
            prepare_window(window, &Settings::default(), Some(cwd), run, &mut Vec::new())
        }

        fn split_review(listed_at: String) -> Window {
            let review = SplitReview {
                commits: vec!["Spell out two".to_owned()],
                to: vec![(2, 1)],
                lines: Vec::new(),
                placement: Placement::UnderWorkingCopy,
                listed_at,
                notes: Vec::new(),
                json: false,
            };
            Window::Split(Split { rev: None, paths: Vec::new(), review: Some(review) })
        }

        /// The files on disk against `HEAD` change in `a.txt` and `b.txt`.
        fn git_changed() -> vcs_git::testing::Fixture {
            let fixture = vcs_git::testing::Fixture::new();
            fixture.commit("base", &[("a.txt", b"1\n2\n3\n"), ("b.txt", b"x\n")]);
            fixture.write("a.txt", b"1\nTWO\n3\n");
            fixture.write("b.txt", b"X\n");
            fixture
        }

        fn split_operation(cwd: &Path) -> String {
            let plain = Split { rev: None, paths: Vec::new(), review: None };
            let env = Env::default();
            split_list(&plain, cwd, &Discovery::from_env(&env)).expect("listed").operation
        }

        #[test]
        fn split_review_lists_the_proposal_for_the_window() {
            let fixture = git_changed();
            let cwd = fixture.root().as_std_path();
            let window = split_review(split_operation(cwd));
            let Ok(Some(Prepared { window: shown, listing: Some(listing), .. })) =
                prepared(window.clone(), cwd)
            else {
                panic!("a window with a listing");
            };
            assert_eq!(shown, window);
            let listed = listing.split().expect("the listing of split");
            let to: Vec<_> = listed.changes.iter().map(|c| (c.path.as_str(), c.to)).collect();
            assert_eq!(to, [("a.txt", None), ("b.txt", Some(1))]);
        }

        #[test]
        fn split_review_refuses_files_that_changed_since_the_listing() {
            let fixture = git_changed();
            let cwd = fixture.root().as_std_path();
            let operation = split_operation(cwd);
            fixture.write("b.txt", b"Y\n");
            let Err(error) = prepared(split_review(operation.clone()), cwd) else {
                panic!("a refusal before the window");
            };
            assert_eq!(
                error.to_string(),
                format!(
                    "splitting the working copy: the working copy changed since listing {}; \
                     list the changes again",
                    &operation[..vcs_git::split::SHORT_ID]
                )
            );
        }

        #[test]
        fn split_review_refuses_a_change_that_does_not_exist() {
            let fixture = git_changed();
            let cwd = fixture.root().as_std_path();
            let Window::Split(mut split) = split_review(split_operation(cwd)) else {
                panic!("a split");
            };
            split.review.as_mut().expect("a review").to = vec![(3, 1)];
            let Err(error) = prepared(Window::Split(split), cwd) else {
                panic!("a refusal before the window");
            };
            assert!(error.to_string().ends_with("no change 3; there are 2"), "{error}");
        }

        #[test]
        fn a_note_for_a_change_that_does_not_exist_is_refused_before_the_window() {
            let fixture = git_changed();
            let cwd = fixture.root().as_std_path();
            let Window::Split(mut split) = split_review(split_operation(cwd)) else {
                panic!("a split");
            };
            split.review.as_mut().expect("a review").notes =
                vec![(2, "Shouts".to_owned()), (3, "Gone".to_owned())];
            let Err(error) = prepared(Window::Split(split), cwd) else {
                panic!("a refusal before the window");
            };
            assert_eq!(error.to_string(), "--note 3=…: no change 3; there are 2");
        }

        mod jj_repo {
            use vcs_jj::testing::Fixture;

            use super::*;

            /// `one` writes `a.txt`, `two` on it writes `b.txt`, and the files on disk
            /// change a line of each.
            fn changed() -> Fixture {
                let fixture = Fixture::new();
                let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n")]);
                let two = fixture.commit_merged(&[&one], "two", &[("b.txt", b"x\ny\n")]);
                fixture.check_out(&[&two]);
                fixture.check_out_to_disk();
                std::fs::write(fixture.root().join("a.txt"), b"1\nTWO\n3\n").expect("written");
                std::fs::write(fixture.root().join("b.txt"), b"x\nY\n").expect("written");
                fixture
            }

            fn absorb_review(listed_at: String) -> Window {
                let review = AbsorbReview {
                    choices: vec![HunkChoice::Keep(1), HunkChoice::New { hunk: 2, commit: 1 }],
                    commits: vec!["Shout y".to_owned()],
                    lines: Vec::new(),
                    placement: Placement::UnderWorkingCopy,
                    listed_at,
                    notes: Vec::new(),
                    json: false,
                };
                Window::Absorb(Absorb {
                    paths: Vec::new(),
                    into: None,
                    from: None,
                    review: Some(review),
                })
            }

            fn absorb_operation(cwd: &Path) -> String {
                let plain = Absorb { paths: Vec::new(), into: None, from: None, review: None };
                let env = Env::default();
                absorb_list(&plain, cwd, &Discovery::from_env(&env)).expect("listed").listing
            }

            #[test]
            fn absorb_review_lists_the_proposal_for_the_window() {
                let fixture = changed();
                let cwd = fixture.root().as_std_path();
                let window = absorb_review(absorb_operation(cwd));
                let Ok(Some(Prepared { listing: Some(listing), .. })) = prepared(window, cwd)
                else {
                    panic!("a window with a listing");
                };
                let listed = listing.absorb().expect("the listing of absorb");
                let goes: Vec<_> = listed.hunks.iter().map(|h| h.goes.clone()).collect();
                assert_eq!(goes, [Goes::Stays(Stay::Kept), Goes::New(1)]);
            }

            /// A change whose copies have the descriptions `low` and `top`.
            fn diverged() -> (Fixture, [vcs_jj::testing::Committed; 2]) {
                let fixture = Fixture::new();
                let base = fixture.commit_on(&[], "base", &[("g", b"g\n")]);
                let one = fixture.commit_on(&[&base], "one", &[("g", b"g\n")]);
                let mut copies =
                    fixture.diverge(&one, &[(&[&base], "low", &[]), (&[&base], "top", &[])]);
                let top = copies.remove(1);
                (fixture, [copies.remove(0), top])
            }

            fn converge_review(choices: ConvergeChoices, listed_at: String) -> Window {
                let review = ConvergeReview { choices, listed_at, notes: Vec::new(), json: false };
                Window::Converge(Converge {
                    revsets: Vec::new(),
                    options: merge_core::document::MergeOptions::default(),
                    review: Some(review),
                })
            }

            fn converge_listing(cwd: &Path) -> String {
                let discovery = Discovery::from_env(&Env::default());
                divergences(cwd, &[], &discovery).expect("listed").changes.remove(0).listing
            }

            /// Each choice names its copy by the full commit ID, which the window looks for.
            #[test]
            fn converge_review_names_each_copy_for_the_window() {
                let (fixture, [low, top]) = diverged();
                let cwd = fixture.root().as_std_path();
                let choices = ConvergeChoices {
                    parents_of: Some(low.commit[..10].to_owned()),
                    description_of: Some(format!("{} & description(low)", low.commit)),
                    message: None,
                    author_of: Some(top.commit[..10].to_owned()),
                };
                let window = converge_review(choices, converge_listing(cwd));
                let Ok(Some(Prepared {
                    window: Window::Converge(Converge { review: Some(review), .. }),
                    listing: Some(listing),
                    ..
                })) = prepared(window, cwd)
                else {
                    panic!("a window with a listing");
                };
                assert_eq!(
                    review.choices,
                    ConvergeChoices {
                        parents_of: Some(low.commit.clone()),
                        description_of: Some(low.commit),
                        message: None,
                        author_of: Some(top.commit),
                    }
                );
                assert_eq!(listing.converge().expect("the changes").changes.len(), 1);
            }

            #[test]
            fn converge_review_refuses_a_repository_that_moved_since_the_listing() {
                let (fixture, [low, _]) = diverged();
                let cwd = fixture.root().as_std_path();
                let listed_at = converge_listing(cwd);
                fixture.set_bookmark("topic", &low);
                let window = converge_review(ConvergeChoices::default(), listed_at.clone());
                let Err(error) = prepared(window, cwd) else {
                    panic!("a refusal before the window");
                };
                assert_eq!(
                    error.to_string(),
                    format!(
                        "checking the listing's operation: the repository changed since \
                         operation {}; list the divergent changes again",
                        &listed_at[..vcs_jj::SHORT_ID]
                    )
                );
            }

            /// Spec §7.5.6: `--parallel` refuses a source with children. A proposal with it
            /// does not open a window that would switch the placement.
            #[test]
            fn a_parallel_review_of_a_commit_with_children_is_refused_before_the_window() {
                let fixture = changed();
                let cwd = fixture.root().as_std_path();
                let discovery = Discovery::from_env(&Env::default());
                let source = Some("@-".to_owned());
                let refused = "@- has children; --parallel puts new commits beside a commit \
                               without children: propose another placement";
                let plain = Split { rev: source.clone(), paths: Vec::new(), review: None };
                let listed_at = split_list(&plain, cwd, &discovery).expect("listed").listing;
                let review = SplitReview {
                    commits: vec!["Add b".to_owned()],
                    to: vec![(1, 1)],
                    lines: Vec::new(),
                    placement: Placement::Parallel,
                    listed_at,
                    notes: Vec::new(),
                    json: false,
                };
                let split = Split { rev: source.clone(), paths: Vec::new(), review: Some(review) };
                let Err(error) = prepared(Window::Split(split), cwd) else {
                    panic!("a refusal before the window");
                };
                assert_eq!(error.to_string(), refused);

                let plain =
                    Absorb { paths: Vec::new(), into: None, from: source.clone(), review: None };
                let listed_at = absorb_list(&plain, cwd, &discovery).expect("listed").listing;
                let review = AbsorbReview {
                    choices: vec![HunkChoice::New { hunk: 1, commit: 1 }],
                    commits: vec!["Add b".to_owned()],
                    lines: Vec::new(),
                    placement: Placement::Parallel,
                    listed_at,
                    notes: Vec::new(),
                    json: false,
                };
                let absorb =
                    Absorb { paths: Vec::new(), into: None, from: source, review: Some(review) };
                let Err(error) = prepared(Window::Absorb(absorb), cwd) else {
                    panic!("a refusal before the window");
                };
                assert_eq!(error.to_string(), refused);
            }

            #[test]
            fn absorb_review_refuses_a_repository_that_moved_since_the_listing() {
                let fixture = changed();
                let cwd = fixture.root().as_std_path();
                let operation = absorb_operation(cwd);
                std::fs::write(fixture.root().join("b.txt"), b"x\nZ\n").expect("written");
                let Err(error) = prepared(absorb_review(operation.clone()), cwd) else {
                    panic!("a refusal before the window");
                };
                assert_eq!(
                    error.to_string(),
                    format!(
                        "checking the listing's operation: the repository changed since \
                         operation {}; list the hunks again",
                        &operation[..vcs_jj::SHORT_ID]
                    )
                );
            }
        }
    }
}
