//! The command line of spec §6.1, parsed into an [`Invocation`].

use std::ffi::OsString;
use std::path::PathBuf;

use clap::builder::{PossibleValue, PossibleValuesParser, TypedValueParser};
use clap::{ArgGroup, Parser, Subcommand};
use merge_core::diff::DiffOptions;
use merge_core::document::{Labels, MergeOptions};
use merge_core::patch;
use vcs::RepoKind;

use merge_config::named::Named;
use merge_config::settings::{Algorithm, RevisionId, Settings, Whitespace};
use merge_config::settings::{Choice, HunkLevelArg, SameChangeArg};
use merge_content::ByteLimit;
use merge_session::converge_report::value_name;
use merge_session::git_select::{self, Action};
use merge_session::install::DiffEditor;
use merge_session::invocation::{
    Absorb, AbsorbReview, Converge as ConvergeForm, ConvergeChoices, ConvergeReview, Diff,
    DiffFlags, DiffSince, Edit, Evolog as EvologForm, History, Merge, MergeFiles, Resolve, Select,
    SelectProposal, SemanticsFlags, Split, SplitReview, Stack, Window,
};
use merge_session::jj_native::{ConvergeValue, HunkChoice, LineSide, LineTo, Placement};

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// A form that opens a window.
    Window(Window),
    /// A form that runs and exits without a window.
    Batch(Batch),
    /// Print the settings in effect in the config file's form, or the defaults.
    ShowConfig { defaults: bool, docs: bool },
}

/// A form that runs without a window, its report on stdout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Batch {
    /// The automatic merge, with the commands of `merge` applied, written without a window.
    Headless { merge: Merge },
    /// `edit --headless`: every change kept but those `commands` drop, written without a
    /// window.
    Edit { edit: Edit, commands: Option<PathBuf> },
    /// `stage`, `unstage` or `discard` with `--headless`: every change kept but those
    /// `commands` drop, written without a window. With `listed_at`, only the changes with
    /// that token are written.
    Select { select: Select, commands: Option<PathBuf>, listed_at: Option<String> },
    /// `stage`, `unstage` or `discard` with `--inspect`: print the regions of each changed
    /// path, numbered as `--commands` numbers them; no window.
    SelectInspect { select: Select, json: bool },
    /// `resolve --headless`: each conflicted file's automatic merge, with `commands`
    /// applied, written to its working-tree file.
    Resolve(Resolve),
    /// `resolve PATH --inspect`: print the regions of the conflict at the path, numbered as
    /// `--commands` numbers them; no window.
    ResolveInspect { resolve: Resolve, json: bool },
    /// Print the merge's regions; no output file. `options` are the settings file's with the
    /// flags over them, as a merge's; the semantics come from `merge-semantics` when the run starts.
    /// `output` and `title` are those of the merge that the listing is for: `output` gives the
    /// semantics and both give the language, as in that merge.
    Inspect {
        files: MergeFiles,
        output: Option<PathBuf>,
        title: Option<String>,
        options: MergeOptions,
        semantics: SemanticsFlags,
        json: bool,
    },
    /// Print the two-way regions, or with `unified` their unified diff at that context size;
    /// no window.
    DiffInspect {
        left: PathBuf,
        right: PathBuf,
        diff: DiffOptions,
        json: bool,
        unified: Option<usize>,
    },
    /// `diff --inspect [--rev REV]`: list the files that differ between `rev`, or the parent
    /// revision, and the working copy.
    ChangesInspect { rev: Option<String>, json: bool },
    /// Write the merge and diff tool entries to `vcs`'s user config, or to `config`.
    Install { vcs: RepoKind, diff_editor: DiffEditor, config: Option<PathBuf> },
    /// A jj-native form (spec §7.5).
    Jj(JjBatch),
}

/// A jj-native form that runs without a window (spec §7.5): each refuses a git repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JjBatch {
    /// List the conflicted commits `revset` names, children first.
    Stack { revset: Option<String>, json: bool },
    /// The versions of a file across jj's operation log.
    History { path: PathBuf, limit: Option<usize>, json: bool },
    /// The versions of the change in the commit `rev` names across its evolog.
    Evolog { rev: Option<String>, limit: Option<usize>, json: bool },
    /// List the divergent changes that `revsets` name.
    Divergences { revsets: Vec<String>, json: bool },
    /// Replace the copies of one divergent change with one commit; with `dry_run`, only
    /// report it.
    Converge { revsets: Vec<String>, choices: ConvergeChoices, dry_run: bool, json: bool },
    /// The files that differ between the version `since` names, rebased, and the change in
    /// the commit `rev` names.
    Interdiff { since: String, rev: Option<String>, json: bool },
    /// The hunks of `@`, each with the ancestor it goes into; moved there with
    /// `apply`.
    Absorb {
        paths: Vec<PathBuf>,
        into: Option<String>,
        /// The revset of the commit to absorb from; none for `@`.
        from: Option<String>,
        choices: Vec<HunkChoice>,
        /// The description of each new commit, commit 1 first.
        commits: Vec<String>,
        /// Lines of hunks that go into new commits.
        lines: Vec<LineTo>,
        placement: Placement,
        apply: bool,
        /// The token of the listing; `apply` with `choices` needs it.
        listed_at: Option<String>,
        json: bool,
    },
    /// The changes of the commit `rev` names, `@` without it, listed, and with `apply`
    /// written into new commits.
    Split {
        rev: Option<String>,
        paths: Vec<PathBuf>,
        /// The description of each new commit, commit 1 first.
        commits: Vec<String>,
        /// Each `(change, commit)`, both from 1.
        to: Vec<(usize, usize)>,
        /// Lines of hunks that go into a commit other than their hunk's.
        lines: Vec<LineTo>,
        placement: Placement,
        apply: bool,
        /// The token of the listing; `apply` with `to` needs it.
        listed_at: Option<String>,
        json: bool,
    },
}

/// A command line that parses but asks for no valid form.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UsageError {
    #[error("a merge takes BASE LEFT RIGHT and an output, got {0} files")]
    MergeFiles(usize),
    #[error("give the output once: as -o OUTPUT or as the fourth file")]
    OutputTwice,
    #[error("a merge needs an output: -o OUTPUT or a fourth file")]
    NoOutput,
    #[error("--headless needs BASE LEFT RIGHT and an output")]
    HeadlessWithoutFiles,
    #[error("diff takes LEFT RIGHT, one PATH, or no file, got {0} files")]
    DiffFiles(usize),
    #[error("--rev does not apply to diff LEFT RIGHT")]
    RevWithTwoFiles,
    #[error("--op applies only to diff PATH")]
    OpWithTwoFiles,
    #[error("--last-change applies only to diff PATH")]
    LastChangeWithoutPath,
    #[error("--since does not apply to diff LEFT RIGHT")]
    SinceWithTwoFiles,
    #[error("--readonly-left and --readonly-right need a file")]
    ReadonlyWithoutTwoFiles,
    #[error("--inspect needs LEFT RIGHT")]
    InspectNative,
    #[error("--unified needs diff --inspect LEFT RIGHT")]
    UnifiedWithoutTwoFiles,
    #[error("--commands applies to one file: give resolve a PATH")]
    CommandsWithoutPath,
    #[error(
        "resolve --commands in the window needs --listed-at TOKEN, the listing that resolve \
         --inspect printed"
    )]
    CommandsWithoutListing,
    #[error(
        "--commands in the window needs --listed-at TOKEN, the listing that inspect --json \
         printed"
    )]
    MergeCommandsWithoutListing,
    #[error(
        "{command} --commands in the window needs --listed-at TOKEN, the listing that \
         {command} --inspect printed"
    )]
    SelectionWithoutListing { command: &'static str },
    #[error("--move and --keep with --apply need --listed-at TOKEN, the token the listing printed")]
    ChoicesWithoutListing,
    #[error("--to with --apply needs --listed-at TOKEN, the token the listing printed")]
    ToWithoutListing,
    #[error("split --apply needs one -m MESSAGE or more, one for each new commit")]
    SplitWithoutCommits,
    #[error("--review needs --listed-at TOKEN, the token the listing printed")]
    ReviewWithoutListing,
    #[error("split --review needs one -m MESSAGE or more, one for each new commit")]
    ReviewWithoutCommits,
    #[error("--note shows in the window of --review: add --review")]
    NoteWithoutReview,
    #[error(
        "--blame needs a window that shows line origins: it does not apply with --headless, \
         --inspect, --list, --json or --since"
    )]
    BlameWithoutOrigins,
}

/// Parse the arguments, program name first, over the default settings.
///
/// # Errors
///
/// As [`parse_with`].
pub fn parse<I, T>(args: I) -> Result<Invocation, ParseError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    parse_with(args, &Settings::default())
}

/// Parse the arguments, program name first. Flags override `settings` (spec §6.4).
///
/// # Errors
///
/// [`clap::Error`] for arguments clap rejects, including `--help` and `--version`, whose
/// message is the help text. [`UsageError`] for a combination that matches no form.
pub fn parse_with<I, T>(args: I, settings: &Settings) -> Result<Invocation, ParseError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    // A copy of a few hundred bytes, for callers that keep their settings.
    parse_over(args, settings.clone()).map(|(invocation, _)| invocation)
}

/// [`parse_with`], and `settings` with the read limit and blame flags applied.
///
/// # Errors
///
/// As [`parse_with`].
pub(crate) fn parse_over<I, T>(
    args: I,
    settings: Settings,
) -> Result<(Invocation, Settings), ParseError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = Cli::try_parse_from(args)?;
    let blame = cli.blame();
    let settings = Settings {
        max_file_size: cli.max_file_size.unwrap_or(settings.max_file_size),
        origin_column: blame.is_some() || settings.origin_column,
        revision_id: blame.flatten().unwrap_or(settings.revision_id),
        ..settings
    };
    let invocation = cli.invocation(&settings).map_err(ParseError::Usage)?;
    if blame.is_some() && !shows_origins(&invocation) {
        return Err(ParseError::Usage(UsageError::BlameWithoutOrigins));
    }
    Ok((invocation, settings))
}

/// Whether `invocation`, of a command that takes `--blame`, opens a window that shows line
/// origins (spec §7.3): the report forms open none, and `diff --since` compares two commits,
/// which show none.
fn shows_origins(invocation: &Invocation) -> bool {
    matches!(invocation, Invocation::Window(window) if !matches!(window, Window::DiffSince(_)))
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error(transparent)]
    Clap(#[from] clap::Error),
    #[error(transparent)]
    Usage(UsageError),
}

/// Most positional files a form takes: the git form's BASE LEFT RIGHT OUTPUT.
const MAX_MERGE_FILES: usize = 4;
const MERGE_INPUTS: usize = 3;
const MIN_MARKER_LENGTH: usize = 1;
/// The longest conflict marker. Each conflict's output holds four markers of this length.
const MAX_MARKER_LENGTH: usize = 65_536;

/// A conflict marker length: a whole number from [`MIN_MARKER_LENGTH`] to [`MAX_MARKER_LENGTH`].
/// `--note N=TEXT`: the number of a change, from 1, and the reason for its choice.
fn change_note(value: &str) -> Result<(usize, String), String> {
    let expected = || "expected N=TEXT, with N from 1".to_owned();
    let (change, text) = value.split_once('=').ok_or_else(expected)?;
    let change = change.parse::<usize>().ok().filter(|&n| n > 0).ok_or_else(expected)?;
    if text.is_empty() {
        return Err(expected());
    }
    Ok((change, text.to_owned()))
}

/// `converge --note VALUE=TEXT`: a value of the solution, and the reason for its choice.
fn value_note(note: &str) -> Result<(ConvergeValue, String), String> {
    note.split_once('=')
        .filter(|(_, text)| !text.is_empty())
        .and_then(|(name, text)| {
            let value = ConvergeValue::ALL.into_iter().find(|&value| value_name(value) == name)?;
            Some((value, text.to_owned()))
        })
        .ok_or_else(|| {
            "expected VALUE=TEXT, with VALUE one of parents, description, author".to_owned()
        })
}

/// `--move N=REV`: a hunk's number and a revision.
fn hunk_move(value: &str) -> Result<(usize, String), String> {
    let (hunk, rev) = value.split_once('=').ok_or_else(|| "expected N=REV".to_owned())?;
    if rev.is_empty() {
        return Err("expected N=REV".to_owned());
    }
    let hunk = hunk.parse::<usize>().map_err(|error| error.to_string())?;
    Ok((hunk, rev.to_owned()))
}

/// What `absorb` names on its command line, before the choices are built.
struct AbsorbChoices {
    paths: Vec<PathBuf>,
    into: Option<String>,
    from: Option<String>,
    moves: Vec<(usize, String)>,
    keeps: Vec<usize>,
    messages: Vec<String>,
    to: Vec<ToChoice>,
    parallel: bool,
    notes: Vec<(usize, String)>,
}

/// How `absorb` and `split` run: in a window, in a window with a proposal, or as a batch.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RouteMode {
    Window,
    Review,
    Batch { apply: bool },
}

impl RouteMode {
    fn new(review: bool, batch: bool, apply: bool) -> Self {
        match (review, batch) {
            (true, _) => Self::Review,
            (false, true) => Self::Batch { apply },
            (false, false) => Self::Window,
        }
    }

    fn apply(self) -> bool {
        self == Self::Batch { apply: true }
    }
}

/// The placement that `--parallel` asks for.
fn placement(parallel: bool) -> Placement {
    if parallel { Placement::Parallel } else { Placement::UnderWorkingCopy }
}

/// `absorb`: the window with nothing chosen and no `batch` flag, the window with a proposal
/// under `--review`, else the batch run.
fn absorb_invocation(
    choices: AbsorbChoices,
    mode: RouteMode,
    listed_at: Option<String>,
    json: bool,
) -> Result<Invocation, UsageError> {
    let AbsorbChoices { paths, into, from, moves, keeps, messages, to, parallel, notes } = choices;
    if mode != RouteMode::Review && !notes.is_empty() {
        return Err(UsageError::NoteWithoutReview);
    }
    let chosen = !(moves.is_empty() && keeps.is_empty() && to.is_empty());
    let (to, lines) = divide(to);
    if mode == RouteMode::Window && !chosen && messages.is_empty() {
        return Ok(Invocation::Window(Window::Absorb(Absorb { paths, into, from, review: None })));
    }
    if mode.apply() && listed_at.is_none() && chosen {
        return Err(UsageError::ChoicesWithoutListing);
    }
    let choices = moves
        .into_iter()
        .map(|(hunk, rev)| HunkChoice::Move { hunk, rev })
        .chain(to.into_iter().map(|(hunk, commit)| HunkChoice::New { hunk, commit }))
        .chain(keeps.into_iter().map(HunkChoice::Keep))
        .collect();
    if mode == RouteMode::Review {
        let listed_at = listed_at.ok_or(UsageError::ReviewWithoutListing)?;
        let review = AbsorbReview {
            choices,
            commits: messages,
            lines,
            placement: placement(parallel),
            listed_at,
            notes,
            json,
        };
        return Ok(Invocation::Window(Window::Absorb(Absorb {
            paths,
            into,
            from,
            review: Some(review),
        })));
    }
    Ok(Invocation::Batch(Batch::Jj(JjBatch::Absorb {
        paths,
        into,
        from,
        choices,
        commits: messages,
        lines,
        placement: placement(parallel),
        apply: mode.apply(),
        listed_at,
        json,
    })))
}

/// What `split` names on its command line, before the choices are built.
struct SplitChoices {
    messages: Vec<String>,
    to: Vec<ToChoice>,
    parallel: bool,
    notes: Vec<(usize, String)>,
}

/// `split`: the window with nothing chosen and no `batch` flag, the window with a proposal
/// under `--review`, else the batch run.
fn split_invocation(
    (rev, paths): (Option<String>, Vec<PathBuf>),
    SplitChoices { messages, to, parallel, notes }: SplitChoices,
    mode: RouteMode,
    listed_at: Option<String>,
    json: bool,
) -> Result<Invocation, UsageError> {
    if mode != RouteMode::Review && !notes.is_empty() {
        return Err(UsageError::NoteWithoutReview);
    }
    if mode == RouteMode::Window && messages.is_empty() && to.is_empty() {
        return Ok(Invocation::Window(Window::Split(Split { rev, paths, review: None })));
    }
    let (to, lines) = divide(to);
    if mode == RouteMode::Review {
        let listed_at = listed_at.ok_or(UsageError::ReviewWithoutListing)?;
        if messages.is_empty() {
            return Err(UsageError::ReviewWithoutCommits);
        }
        let review = SplitReview {
            commits: messages,
            to,
            lines,
            placement: placement(parallel),
            listed_at,
            notes,
            json,
        };
        return Ok(Invocation::Window(Window::Split(Split { rev, paths, review: Some(review) })));
    }
    let apply = mode.apply();
    if apply && messages.is_empty() {
        return Err(UsageError::SplitWithoutCommits);
    }
    if apply && listed_at.is_none() && !(to.is_empty() && lines.is_empty()) {
        return Err(UsageError::ToWithoutListing);
    }
    Ok(Invocation::Batch(Batch::Jj(JjBatch::Split {
        rev,
        paths,
        commits: messages,
        to,
        lines,
        placement: placement(parallel),
        apply,
        listed_at,
        json,
    })))
}

/// `split --to N=K` and `absorb --to N=K`: change N into new commit K.
fn change_to(value: &str) -> Result<(usize, usize), String> {
    let expected = || "expected N=K, two numbers".to_owned();
    let (change, commit) = value.split_once('=').ok_or_else(expected)?;
    Ok((change.parse().map_err(|_| expected())?, commit.parse().map_err(|_| expected())?))
}

/// One `split --to` or `absorb --to`: a change, or lines of a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ToChoice {
    Change(usize, usize),
    Lines(LineTo),
}

/// The choices of changes of `--to`, then its choices of lines.
fn divide(choices: Vec<ToChoice>) -> (Vec<(usize, usize)>, Vec<LineTo>) {
    let mut lines = Vec::new();
    let to = choices
        .into_iter()
        .filter_map(|choice| match choice {
            ToChoice::Change(change, commit) => Some((change, commit)),
            ToChoice::Lines(choice) => {
                lines.push(choice);
                None
            }
        })
        .collect();
    (to, lines)
}

/// `--to N=K`, `N:+A-B=K` or `N:-A-B=K`: lines from 1, `-B` optional.
fn to_choice(value: &str) -> Result<ToChoice, String> {
    let expected = || "expected N=K, N:+A-B=K or N:-A-B=K, with lines from 1".to_owned();
    let Some((change, rest)) = value.split_once(':') else {
        return change_to(value).map(|(change, commit)| ToChoice::Change(change, commit));
    };
    let (lines, commit) = rest.split_once('=').ok_or_else(expected)?;
    let number = |text: &str| text.parse::<usize>().ok().filter(|n| *n >= 1).ok_or_else(expected);
    let (side, lines) = match lines.split_at_checked(1).ok_or_else(expected)? {
        ("+", lines) => (LineSide::Added, lines),
        ("-", lines) => (LineSide::Removed, lines),
        _ => return Err(expected()),
    };
    let (first, last) = match lines.split_once('-') {
        Some((first, last)) => (number(first)?, number(last)?),
        None => (number(lines)?, number(lines)?),
    };
    if last < first {
        return Err(expected());
    }
    Ok(ToChoice::Lines(LineTo {
        change: number(change)?,
        side,
        lines: first - 1..last,
        commit: commit.parse().map_err(|_| expected())?,
    }))
}

/// `--max-file-size-mib`: a whole number of MiB from 1.
fn file_size_mib(value: &str) -> Result<ByteLimit, String> {
    value
        .parse()
        .ok()
        .and_then(ByteLimit::from_mib)
        .ok_or_else(|| "expected a whole number of MiB from 1".to_owned())
}

fn marker_length(value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(n) if n < MIN_MARKER_LENGTH => Err(format!("must be at least {MIN_MARKER_LENGTH}")),
        Ok(n) if n > MAX_MARKER_LENGTH => Err(format!("must be at most {MAX_MARKER_LENGTH}")),
        Ok(n) => Ok(n),
        Err(error) => Err(error.to_string()),
    }
}

/// A parser of `T`'s values by name, case-sensitive, each listed in help with its doc comment
/// less the closing full stop, as clap shows a doc comment.
#[expect(clippy::expect_used, reason = "invariant: clap passes on only the names it was given")]
fn named<T: Named + Send + Sync>() -> impl TypedValueParser<Value = T> {
    let values = T::VARIANTS.iter().map(|&value| {
        let possible = PossibleValue::new(value.name());
        match value.help() {
            Some(help) => possible.help(help.strip_suffix('.').unwrap_or(help)),
            None => possible,
        }
    });
    PossibleValuesParser::new(values)
        .map(|name| T::from_name(&name).expect("clap accepts only the names `T` lists"))
}

/// The help text's note on the config file.
const SETTINGS_HELP: &str = "--diff-algorithm, --ignore-whitespace, --merge-semantics, \
--same-change, --hunk-level, --max-file-size-mib and --blame override the config file for one \
run. \
`triad-merge show-config --docs` lists every setting.";

#[derive(Debug, Parser)]
#[command(
    name = "triad-merge",
    version,
    about = "Three-way merge and two-way diff",
    args_conflicts_with_subcommands = true,
    after_help = SETTINGS_HELP
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Write the automatic merge without opening a window.
    #[arg(long)]
    headless: bool,
    /// BASE LEFT RIGHT, and OUTPUT in the positional form git uses.
    #[arg(value_name = "FILE", num_args = 0..=MAX_MERGE_FILES)]
    files: Vec<PathBuf>,
    #[arg(short, long, value_name = "OUTPUT")]
    output: Option<PathBuf>,
    /// Apply the merge commands in FILE, one JSON object per line: before the output is
    /// written with --headless, else in the window, each one step of Undo.
    #[arg(long, value_name = "FILE")]
    commands: Option<PathBuf>,
    /// With --commands: the listing that inspect --json printed for the same files and flags.
    /// The commands apply only to the merge of that listing. The window must have it.
    #[arg(long, value_name = "TOKEN", requires = "commands")]
    listed_at: Option<String>,
    #[command(flatten)]
    diff: DiffArgs,
    #[command(flatten)]
    semantics: SemanticsArgs,
    #[command(flatten)]
    blame: BlameArgs,
    /// Conflict marker length. Markers grow past marker-like input lines.
    #[arg(long, value_name = "N", value_parser = marker_length)]
    marker_length: Option<usize>,
    /// Window title.
    #[arg(long)]
    title: Option<String>,
    #[arg(long, value_name = "L")]
    label_left: Option<String>,
    #[arg(long, value_name = "R")]
    label_right: Option<String>,
    #[arg(long, value_name = "B")]
    label_base: Option<String>,
    /// The most MiB read from one file, pipe or repository blob.
    #[arg(
        long = "max-file-size-mib",
        global = true,
        value_name = "MIB",
        value_parser = file_size_mib
    )]
    max_file_size: Option<ByteLimit>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the merge's regions and kinds. Writes no output.
    Inspect {
        #[arg(value_name = "FILE", num_args = MERGE_INPUTS, required = true)]
        files: Vec<PathBuf>,
        /// The output of the merge that takes the listing. Its name can give the language, and
        /// its repository the semantics. Nothing is written to it.
        #[arg(short, long, value_name = "OUTPUT")]
        output: Option<PathBuf>,
        /// The title of the merge that takes the listing. Its name can give the language.
        #[arg(long)]
        title: Option<String>,
        #[command(flatten)]
        diff: DiffArgs,
        #[command(flatten)]
        semantics: SemanticsArgs,
        #[arg(long)]
        json: bool,
    },
    /// The versions of PATH in `@` across jj's operation log, newest
    /// first, in a window to compare and restore them from (jj only).
    History {
        #[arg(value_name = "PATH")]
        path: PathBuf,
        /// List at most N versions, the newest.
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
        /// Print the list instead of opening the window.
        #[arg(long)]
        list: bool,
        /// Print the list as JSON instead of opening the window.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        blame: BlameArgs,
    },
    /// The versions of a change across jj's evolog, newest first (jj only).
    Evolog {
        /// The commit whose change to list; default `@`.
        #[arg(short = 'r', long = "revision", value_name = "REV")]
        rev: Option<String>,
        /// List at most N versions, the newest.
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
        /// Print the list instead of opening the window.
        #[arg(long)]
        list: bool,
        /// Print the list as JSON instead of opening the window.
        #[arg(long)]
        json: bool,
    },
    /// The divergent changes, and one commit in place of the copies of one (jj only).
    Converge(ConvergeCli),
    /// The hunks of `@`, each with the commit that wrote its lines, in a window to
    /// send them there; or listed, and moved with --apply (jj only).
    #[command(group(ArgGroup::new("write").args(["apply", "review"])))]
    Absorb {
        /// Only the hunks under these paths.
        #[arg(value_name = "PATH")]
        paths: Vec<PathBuf>,
        /// The commits a hunk may go into; default `mutable()`, among `@`'s
        /// ancestors.
        #[arg(long, value_name = "REVSET")]
        into: Option<String>,
        /// The commit to absorb from; default `@`. `-f` and `--from` are jj's names for it.
        #[arg(
            short = 'r',
            long = "revision",
            short_alias = 'f',
            alias = "from",
            value_name = "REV"
        )]
        from: Option<String>,
        /// Send hunk N into the commit REV names.
        #[arg(long = "move", value_name = "N=REV", value_parser = hunk_move)]
        moves: Vec<(usize, String)>,
        /// Keep hunk N in `@`.
        #[arg(long = "keep", value_name = "N")]
        keeps: Vec<usize>,
        /// The description of a new commit under `@`: the first -m is commit 1, the next
        /// commit 2.
        #[arg(short = 'm', long = "message", value_name = "MESSAGE")]
        messages: Vec<String>,
        /// Send change N into new commit K, or with N:+A-B=K and N:-A-B=K lines A to B
        /// of hunk N, added in `@` or removed from its parents, from 1.
        #[arg(long = "to", value_name = "N=K", value_parser = to_choice)]
        to: Vec<ToChoice>,
        /// Put each new commit on the parents of `@`, beside it, in place of under it.
        #[arg(long, requires = "write")]
        parallel: bool,
        /// Move the hunks; without it, only list them.
        #[arg(long)]
        apply: bool,
        /// Open the window with these choices already made, for the user to examine.
        #[arg(long, conflicts_with = "list")]
        review: bool,
        /// Show TEXT as the reason for the choice of change N, in the window of --review.
        #[arg(long = "note", value_name = "N=TEXT", value_parser = change_note)]
        notes: Vec<(usize, String)>,
        /// Print the list instead of opening the window.
        #[arg(long)]
        list: bool,
        /// The token the listing printed: --apply and --review refuse when the changes differ
        /// from that listing, so hunk numbers mean what the listing showed.
        #[arg(long, value_name = "TOKEN", requires = "write")]
        listed_at: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Divide the changes of a commit between new commits, in a window or with
    /// --apply; in git, the changes of the working tree.
    #[command(group(ArgGroup::new("write").args(["apply", "review"])))]
    Split {
        /// Only the changes under these paths.
        #[arg(value_name = "PATH")]
        paths: Vec<PathBuf>,
        /// The commit to split; default `@`.
        #[arg(short = 'r', long = "revision", value_name = "REV")]
        rev: Option<String>,
        /// The description of a new commit: the first -m is commit 1, the next commit 2.
        #[arg(short = 'm', long = "message", value_name = "MESSAGE")]
        messages: Vec<String>,
        /// Send change N into commit K. N:+A-B=K sends the added lines A to B of hunk N, by
        /// their line numbers in the source's file, and N:-A-B=K its removed lines, by their
        /// numbers in the parents' file. -B is optional.
        #[arg(long = "to", value_name = "N=K", value_parser = to_choice)]
        to: Vec<ToChoice>,
        /// Put each new commit beside the commit split, on its parents, in place of under it.
        #[arg(long, requires = "write")]
        parallel: bool,
        /// Write the commits without a window.
        #[arg(long)]
        apply: bool,
        /// Open the window with these choices already made, for the user to examine.
        #[arg(long, conflicts_with = "list")]
        review: bool,
        /// Show TEXT as the reason for the choice of change N, in the window of --review.
        #[arg(long = "note", value_name = "N=TEXT", value_parser = change_note)]
        notes: Vec<(usize, String)>,
        /// Print the list in place of the window.
        #[arg(long)]
        list: bool,
        /// The token the listing printed: --apply and --review refuse when the changes differ
        /// from that listing, so change numbers mean what the listing showed.
        #[arg(long, value_name = "TOKEN", requires = "write")]
        listed_at: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Two-way diff: LEFT RIGHT, or PATH against its parent revision.
    Diff(DiffCli),
    /// Choose which changes between LEFT and RIGHT to keep in OUTPUT, as jj runs a diff editor.
    Edit(EditCli),
    /// Choose which changes in the working tree go into the index, down to single lines
    /// (git only).
    #[command(mut_arg("paths", |paths| paths.help(STAGE_PATHS_HELP)))]
    Stage(SelectCli),
    /// Choose which staged changes stay in the index (git only).
    Unstage(SelectCli),
    /// Choose which unstaged changes stay in the working tree; the rest is lost (git only).
    Discard(SelectCli),
    /// Resolve a conflicted file from the repository; with no PATH, the first of them.
    Resolve(ResolveCli),
    /// Register triad as git's or jj's merge and diff tool.
    Install(InstallCli),
    /// The conflicted commits, children first, in a window to resolve them in (jj only).
    Stack {
        /// The commits to list; default `conflicts() & mutable()`.
        #[arg(value_name = "REVSET")]
        revset: Option<String>,
        /// Print the list instead of opening the window.
        #[arg(long)]
        list: bool,
        /// Print the list as JSON instead of opening the window.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        blame: BlameArgs,
    },
    /// Print the settings in effect, in the config file's form.
    ShowConfig {
        /// Print the defaults instead.
        #[arg(long = "default")]
        defaults: bool,
        /// Put each setting's description above it.
        #[arg(long)]
        docs: bool,
    },
}

#[derive(Debug, clap::Args)]
struct EditCli {
    /// The file or directory before the changes.
    #[arg(value_name = "LEFT")]
    left: PathBuf,
    /// The file or directory after the changes.
    #[arg(value_name = "RIGHT")]
    right: PathBuf,
    /// The file or directory to write: RIGHT without the changes dropped.
    #[arg(value_name = "OUTPUT")]
    output: PathBuf,
    /// Write OUTPUT without opening a window.
    #[arg(long)]
    headless: bool,
    /// With --headless: apply the merge commands in FILE, one JSON object per line, before
    /// writing OUTPUT.
    #[arg(long, value_name = "FILE", requires = "headless")]
    commands: Option<PathBuf>,
    /// Window title.
    #[arg(long)]
    title: Option<String>,
}

impl EditCli {
    fn invocation(self) -> Invocation {
        let Self { left, right, output, headless, commands, title } = self;
        let edit = Edit { left, right, output, title };
        if headless {
            Invocation::Batch(Batch::Edit { edit, commands })
        } else {
            Invocation::Window(Window::Edit(edit))
        }
    }
}

/// `stage`'s help for its paths, which also list the untracked files there.
const STAGE_PATHS_HELP: &str =
    "Only the changes at or below these paths, and the untracked files there";

#[derive(Debug, clap::Args)]
struct SelectCli {
    /// Only the changes at or below these paths.
    #[arg(value_name = "PATH")]
    paths: Vec<PathBuf>,
    /// Keep every change without opening a window.
    #[arg(long)]
    headless: bool,
    /// Apply the merge commands in FILE, one JSON object per line, each naming its path:
    /// before the write with --headless, else in the window, each one step of Undo.
    #[arg(long, value_name = "FILE")]
    commands: Option<PathBuf>,
    /// With --commands: the listing that --inspect printed. The commands apply only to the
    /// changes of that listing. The window must have it.
    #[arg(long, value_name = "TOKEN", requires = "commands")]
    listed_at: Option<String>,
    /// Print the regions of each changed path, numbered as --commands numbers them; open no
    /// window.
    #[arg(long, conflicts_with_all = ["headless", "commands"])]
    inspect: bool,
    /// With --inspect: print the regions as JSON.
    #[arg(long, requires = "inspect")]
    json: bool,
}

impl SelectCli {
    fn invocation(self, action: Action) -> Result<Invocation, UsageError> {
        let Self { paths, headless, commands, listed_at, inspect, json } = self;
        let select = Select { action, paths };
        if inspect {
            return Ok(Invocation::Batch(Batch::SelectInspect { select, json }));
        }
        if headless {
            return Ok(Invocation::Batch(Batch::Select { select, commands, listed_at }));
        }
        let proposal = commands
            .map(|commands| {
                let command = git_select::command(action);
                let listed_at = listed_at.ok_or(UsageError::SelectionWithoutListing { command })?;
                Ok(SelectProposal { commands, listed_at })
            })
            .transpose()?;
        Ok(Invocation::Window(Window::Select { select, proposal }))
    }
}

#[derive(Debug, clap::Args)]
#[expect(clippy::struct_excessive_bools, reason = "each bool is a command-line flag")]
#[command(group(ArgGroup::new("dry_run_target").multiple(true).args(["revision", "reuse"])))]
struct ResolveCli {
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,
    /// Write the automatic merge to the working-tree file without opening a window.
    #[arg(long)]
    headless: bool,
    /// With a PATH: apply the merge commands in FILE, one JSON object per line: before the
    /// write with --headless, else in the window, each one step of Undo.
    #[arg(long, value_name = "FILE")]
    commands: Option<PathBuf>,
    /// With --commands: the listing that resolve PATH --inspect printed. The commands apply
    /// only to the merge of that listing. The window must have it.
    #[arg(long, value_name = "TOKEN", requires = "commands")]
    listed_at: Option<String>,
    /// Resolve PATH in the commit REV names, without checking it out (jj only).
    #[arg(short = 'r', long = "revision", value_name = "REV", requires = "path")]
    revision: Option<String>,
    /// With --headless, and --revision or --reuse: report what the save would do; write
    /// nothing.
    #[arg(long, requires = "headless", requires = "dry_run_target")]
    dry_run: bool,
    /// With --headless and a PATH: take each conflict's newest earlier resolution from the
    /// change's evolog, before any --commands (jj only).
    #[arg(long, requires_all = ["headless", "path"])]
    reuse: bool,
    /// Print the regions of the conflict at PATH, numbered as --commands numbers them; open
    /// no window.
    #[arg(long, requires = "path", conflicts_with_all = ["headless", "commands", "reuse", "dry_run"])]
    inspect: bool,
    /// With --inspect: print the regions as JSON.
    #[arg(long, requires = "inspect")]
    json: bool,
    #[command(flatten)]
    diff: DiffArgs,
    #[command(flatten)]
    semantics: SemanticsArgs,
    #[command(flatten)]
    blame: BlameArgs,
    /// Conflict marker length. Markers grow past marker-like input lines.
    #[arg(long, value_name = "N", value_parser = marker_length)]
    marker_length: Option<usize>,
}

impl ResolveCli {
    fn invocation(self, settings: &Settings) -> Result<Invocation, UsageError> {
        if self.commands.is_some() && self.path.is_none() {
            return Err(UsageError::CommandsWithoutPath);
        }
        if self.commands.is_some() && !self.headless && self.listed_at.is_none() {
            return Err(UsageError::CommandsWithoutListing);
        }
        let flags = self.diff.flags();
        let chosen = MergeOptions {
            marker_length: self.marker_length.unwrap_or(MergeOptions::default().marker_length),
            ..MergeOptions::default()
        };
        let resolve = Resolve {
            path: self.path,
            target: None,
            commands: self.commands,
            listed_at: self.listed_at,
            options: flags.merge_options(settings, &chosen),
            flags,
            semantics: self.semantics.flags(),
            rev: self.revision,
            dry_run: self.dry_run,
            reuse: self.reuse,
        };
        Ok(if self.inspect {
            Invocation::Batch(Batch::ResolveInspect { resolve, json: self.json })
        } else if self.headless {
            Invocation::Batch(Batch::Resolve(resolve))
        } else {
            Invocation::Window(Window::Resolve(resolve))
        })
    }
}

#[derive(Debug, clap::Args)]
#[expect(clippy::struct_excessive_bools, reason = "each bool is a command-line flag")]
#[command(group(ArgGroup::new("write").args(["headless", "review"])))]
struct ConvergeCli {
    /// The search space for divergent changes; default jj's `revsets.converge`. More than
    /// one -r joins the revsets.
    #[arg(short = 'r', long = "revision", value_name = "REVSET")]
    revsets: Vec<String>,
    /// Print each divergent change with its copies.
    #[arg(long, conflicts_with = "write")]
    list: bool,
    /// Write the solution of one change without a window.
    #[arg(long)]
    headless: bool,
    /// Open the window with these choices already made, for the user to examine.
    #[arg(long)]
    review: bool,
    /// With --headless: report what the converge would do; write nothing.
    #[arg(long, requires = "headless", conflicts_with_all = ["list", "review"])]
    dry_run: bool,
    /// With --headless or --review: take the parents of the copy COPY names.
    #[arg(long, value_name = "COPY", requires = "write", conflicts_with = "list")]
    parents_of: Option<String>,
    /// With --headless or --review: take the description of the copy COPY names.
    #[arg(long, value_name = "COPY", requires = "write", conflicts_with = "list")]
    description_of: Option<String>,
    /// With --headless or --review: the description of the solution.
    #[arg(
        short = 'm',
        long = "message",
        value_name = "MESSAGE",
        requires = "write",
        conflicts_with_all = ["description_of", "list"]
    )]
    message: Option<String>,
    /// With --headless or --review: take the author of the copy COPY names.
    #[arg(long, value_name = "COPY", requires = "write", conflicts_with = "list")]
    author_of: Option<String>,
    /// Show TEXT as the reason for the choice of VALUE, in the window of --review. VALUE is
    /// parents, description or author.
    #[arg(long = "note", value_name = "VALUE=TEXT", value_parser = value_note)]
    notes: Vec<(ConvergeValue, String)>,
    /// The token that the list printed for the change: --review refuses when the repository or
    /// the copies differ from that list.
    #[arg(
        long,
        value_name = "TOKEN",
        requires = "review",
        conflicts_with_all = ["headless", "list"]
    )]
    listed_at: Option<String>,
    /// Print the list or the report as JSON. With --review, print each write as one line.
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    blame: BlameArgs,
}

impl ConvergeCli {
    /// The window without `--list`, `--headless` and `--json`, the window with a proposal
    /// under `--review`, else the batch form.
    fn invocation(self, settings: &Settings) -> Result<Invocation, UsageError> {
        let Self { revsets, list, headless, review, dry_run, json, .. } = self;
        let Self { parents_of, description_of, message, author_of, notes, listed_at, .. } = self;
        if !review && !notes.is_empty() {
            return Err(UsageError::NoteWithoutReview);
        }
        let choices = ConvergeChoices { parents_of, description_of, message, author_of };
        if headless {
            return Ok(Invocation::Batch(Batch::Jj(JjBatch::Converge {
                revsets,
                choices,
                dry_run,
                json,
            })));
        }
        if !review && (list || json) {
            return Ok(Invocation::Batch(Batch::Jj(JjBatch::Divergences { revsets, json })));
        }
        let review = review
            .then(|| {
                let listed_at = listed_at.ok_or(UsageError::ReviewWithoutListing)?;
                Ok(ConvergeReview { choices, listed_at, notes, json })
            })
            .transpose()?;
        let options = DiffFlags::default().merge_options(settings, &MergeOptions::default());
        Ok(Invocation::Window(Window::Converge(ConvergeForm { revsets, options, review })))
    }
}

#[derive(Debug, clap::Args)]
#[command(group(ArgGroup::new("vcs").required(true)))]
struct InstallCli {
    /// Write to git's global config.
    #[arg(long, group = "vcs")]
    git: bool,
    /// Write to jj's user config.
    #[arg(long, group = "vcs")]
    jj: bool,
    /// Make triad jj's diff editor too: `jj split`, `jj squash -i` and the like then open it.
    #[arg(long, conflicts_with = "git")]
    diff_editor: bool,
    /// Write to this file instead of the user's config.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
}

impl InstallCli {
    fn invocation(self) -> Invocation {
        let InstallCli { git, jj, diff_editor, config } = self;
        debug_assert!(git != jj, "clap requires exactly one VCS");
        let vcs = if jj { RepoKind::Jj } else { RepoKind::Git };
        let diff_editor = if diff_editor { DiffEditor::Triad } else { DiffEditor::Unchanged };
        Invocation::Batch(Batch::Install { vcs, diff_editor, config })
    }
}

#[derive(Debug, clap::Args)]
#[expect(clippy::struct_excessive_bools, reason = "each bool is a command-line flag")]
struct DiffCli {
    #[arg(value_name = "FILE", num_args = 1..)]
    files: Vec<PathBuf>,
    /// The revision to compare PATH with.
    #[arg(long)]
    rev: Option<String>,
    /// Compare PATH with its version in `@` at jj operation OP (jj only).
    #[arg(long, value_name = "OP", conflicts_with_all = ["rev", "inspect"])]
    op: Option<String>,
    /// Compare PATH with its version before the last commit that changed it; `@` in jj and the
    /// working tree in git do not count.
    #[arg(long, conflicts_with_all = ["rev", "op", "since", "inspect"])]
    last_change: bool,
    /// Compare the change with its earlier version OLD, rebased onto the change's parents
    /// (jj only).
    #[arg(
        long,
        value_name = "OLD",
        conflicts_with_all = ["rev", "op", "readonly_left", "readonly_right"]
    )]
    since: Option<String>,
    /// With --since: the commit holding the change; default `@`.
    #[arg(short = 'r', long = "revision", value_name = "REV", requires = "since")]
    revision: Option<String>,
    /// Print the regions; no window.
    #[arg(long, conflicts_with_all = ["title", "readonly_left", "readonly_right"])]
    inspect: bool,
    #[arg(long, requires = "inspect")]
    json: bool,
    /// Print a unified diff with N lines of context, 3 without N.
    #[arg(
        long,
        value_name = "N",
        num_args = 0..=1,
        require_equals = true,
        requires = "inspect",
        conflicts_with = "json"
    )]
    #[expect(
        clippy::option_option,
        reason = "clap's form of a flag whose value is optional: absent, bare, or with N"
    )]
    unified: Option<Option<usize>>,
    #[command(flatten)]
    diff: DiffArgs,
    #[command(flatten)]
    blame: BlameArgs,
    #[arg(long)]
    title: Option<String>,
    #[arg(long)]
    readonly_left: bool,
    #[arg(long)]
    readonly_right: bool,
}

/// Without a flag, the setting holds: histogram and no whitespace ignored by default.
#[derive(Debug, Clone, Copy, clap::Args)]
struct DiffArgs {
    #[arg(long = "diff-algorithm", value_parser = named::<Algorithm>(), value_name = "A")]
    algorithm: Option<Algorithm>,
    #[arg(long = "ignore-whitespace", value_parser = named::<Whitespace>(), value_name = "W")]
    whitespace: Option<Whitespace>,
}

/// Without the flag, the settings hold. Without a value, the ID of the settings holds.
#[derive(Debug, Clone, Copy, clap::Args)]
struct BlameArgs {
    /// Show the commit that wrote each line, by its jj change ID or its commit ID; without a
    /// value, by the ID the config file sets.
    #[arg(
        long,
        value_name = "ID",
        num_args = 0..=1,
        require_equals = true,
        value_parser = named::<RevisionId>()
    )]
    #[expect(
        clippy::option_option,
        reason = "clap's form of a flag whose value is optional: absent, bare, or with an ID"
    )]
    blame: Option<Option<RevisionId>>,
}

/// Without a flag, the setting holds: `auto`, and jj's config or `accept` for the same change.
#[derive(Debug, Clone, Copy, clap::Args)]
struct SemanticsArgs {
    /// Merge as git or jj does; `auto` follows the repository.
    #[arg(long = "merge-semantics", value_parser = named::<Choice>(), value_name = "S")]
    semantics: Option<Choice>,
    /// Whether a change every side made resolves (`accept`) or stays a conflict (`keep`).
    #[arg(long, value_parser = named::<SameChangeArg>(), value_name = "C")]
    same_change: Option<SameChangeArg>,
    /// Merge conflicts word by word (`word`), keeping each unless every word resolves.
    #[arg(long, value_parser = named::<HunkLevelArg>(), value_name = "H")]
    hunk_level: Option<HunkLevelArg>,
}

impl SemanticsArgs {
    fn flags(self) -> SemanticsFlags {
        SemanticsFlags {
            choice: self.semantics,
            same_change: self.same_change.map(Into::into),
            hunk_level: self.hunk_level.map(Into::into),
        }
    }
}

impl DiffArgs {
    fn flags(self) -> DiffFlags {
        DiffFlags {
            algorithm: self.algorithm.map(Into::into),
            whitespace: self.whitespace.map(Into::into),
        }
    }

    /// `settings` with the flags given applied.
    fn over(self, settings: &DiffOptions) -> DiffOptions {
        self.flags().over(settings)
    }
}

impl Cli {
    /// `--blame` of the form given; none for a command that does not take it.
    #[expect(clippy::option_option, reason = "as `BlameArgs::blame`")]
    fn blame(&self) -> Option<Option<RevisionId>> {
        let args = match &self.command {
            None => self.blame,
            Some(Command::Diff(diff)) => diff.blame,
            Some(Command::Resolve(resolve)) => resolve.blame,
            Some(Command::Converge(converge)) => converge.blame,
            Some(Command::Stack { blame, .. } | Command::History { blame, .. }) => *blame,
            Some(_) => return None,
        };
        args.blame
    }

    fn invocation(self, settings: &Settings) -> Result<Invocation, UsageError> {
        match self.command {
            Some(Command::Inspect { files, output, title, diff, semantics, json }) => {
                let [base, left, right] = <[PathBuf; MERGE_INPUTS]>::try_from(files)
                    .map_err(|files| UsageError::MergeFiles(files.len()))?;
                Ok(Invocation::Batch(Batch::Inspect {
                    files: MergeFiles { base, left, right },
                    output,
                    title,
                    options: diff.flags().merge_options(settings, &MergeOptions::default()),
                    semantics: semantics.flags(),
                    json,
                }))
            }
            Some(Command::Diff(diff)) => diff.invocation(settings),
            Some(Command::Edit(edit)) => Ok(edit.invocation()),
            Some(Command::Stage(select)) => select.invocation(Action::Stage),
            Some(Command::Unstage(select)) => select.invocation(Action::Unstage),
            Some(Command::Discard(select)) => select.invocation(Action::Discard),
            Some(Command::Resolve(resolve)) => resolve.invocation(settings),
            Some(Command::Install(install)) => Ok(install.invocation()),
            Some(Command::Stack { revset, list, json, blame: _ }) => Ok(if list || json {
                Invocation::Batch(Batch::Jj(JjBatch::Stack { revset, json }))
            } else {
                let options =
                    DiffFlags::default().merge_options(settings, &MergeOptions::default());
                Invocation::Window(Window::Stack(Stack { revset, options }))
            }),
            Some(Command::Absorb {
                paths,
                into,
                from,
                moves,
                keeps,
                messages,
                to,
                parallel,
                apply,
                review,
                notes,
                list,
                listed_at,
                json,
            }) => absorb_invocation(
                AbsorbChoices { paths, into, from, moves, keeps, messages, to, parallel, notes },
                RouteMode::new(review, list || json || apply, apply),
                listed_at,
                json,
            ),
            Some(Command::Split {
                paths,
                rev,
                messages,
                to,
                parallel,
                apply,
                review,
                notes,
                list,
                listed_at,
                json,
            }) => split_invocation(
                (rev, paths),
                SplitChoices { messages, to, parallel, notes },
                RouteMode::new(review, list || json || apply, apply),
                listed_at,
                json,
            ),
            Some(Command::Evolog { rev, limit, list, json }) => Ok(if list || json {
                Invocation::Batch(Batch::Jj(JjBatch::Evolog { rev, limit, json }))
            } else {
                Invocation::Window(Window::Evolog(EvologForm { rev, limit }))
            }),
            Some(Command::Converge(converge)) => converge.invocation(settings),
            Some(Command::History { path, limit, list, json, blame: _ }) => Ok(if list || json {
                Invocation::Batch(Batch::Jj(JjBatch::History { path, limit, json }))
            } else {
                Invocation::Window(Window::History(History { path, limit }))
            }),
            Some(Command::ShowConfig { defaults, docs }) => {
                Ok(Invocation::ShowConfig { defaults, docs })
            }
            None => self.merge(settings),
        }
    }

    fn merge(self, settings: &Settings) -> Result<Invocation, UsageError> {
        let count = self.files.len();
        let mut files = self.files.into_iter();
        let (base, left, right, fourth) =
            match (files.next(), files.next(), files.next(), files.next(), files.next()) {
                (None, ..) if self.headless => return Err(UsageError::HeadlessWithoutFiles),
                (None, ..) => return Ok(Invocation::Window(Window::OpenDialog)),
                (Some(base), Some(left), Some(right), fourth, None) => (base, left, right, fourth),
                _ => return Err(UsageError::MergeFiles(count)),
            };
        let output = match (fourth, self.output) {
            (Some(_), Some(_)) => return Err(UsageError::OutputTwice),
            (Some(output), None) | (None, Some(output)) => output,
            (None, None) => return Err(UsageError::NoOutput),
        };
        let label = |l: &Option<String>| l.clone().unwrap_or_default();
        let mut merge = Merge {
            files: MergeFiles { base, left, right },
            output,
            options: MergeOptions {
                marker_length: self.marker_length.unwrap_or(MergeOptions::default().marker_length),
                ..MergeOptions::default()
            },
            flags: self.diff.flags(),
            semantics: self.semantics.flags(),
            labels: Labels::three_way(
                &label(&self.label_left),
                &label(&self.label_base),
                &label(&self.label_right),
            ),
            title: self.title,
            commands: self.commands,
            listed_at: self.listed_at,
        };
        if merge.commands.is_some() && !self.headless && merge.listed_at.is_none() {
            return Err(UsageError::MergeCommandsWithoutListing);
        }
        merge.options = merge.options_with(settings);
        Ok(if self.headless {
            Invocation::Batch(Batch::Headless { merge })
        } else {
            Invocation::Window(Window::Merge(merge))
        })
    }
}

impl DiffCli {
    fn invocation(self, settings: &Settings) -> Result<Invocation, UsageError> {
        let count = self.files.len();
        if self.last_change && count != 1 {
            return Err(UsageError::LastChangeWithoutPath);
        }
        let mut files = self.files.into_iter();
        let paths = (files.next(), files.next(), files.next());
        let unified = self.unified.map(|n| n.unwrap_or(patch::DEFAULT_CONTEXT));
        if let Some(since) = self.since {
            return match (paths, self.inspect) {
                (_, _) if unified.is_some() => Err(UsageError::UnifiedWithoutTwoFiles),
                ((None, None, None), true) => {
                    Ok(Invocation::Batch(Batch::Jj(JjBatch::Interdiff {
                        since,
                        rev: self.revision,
                        json: self.json,
                    })))
                }
                ((Some(_), None, None), true) => Err(UsageError::InspectNative),
                ((path, None, None), false) => {
                    Ok(Invocation::Window(Window::DiffSince(DiffSince {
                        path,
                        since,
                        rev: self.revision,
                        diff: self.diff.over(&settings.two_way()),
                        title: self.title,
                    })))
                }
                ((Some(_), Some(_), None), _) => Err(UsageError::SinceWithTwoFiles),
                _ => Err(UsageError::DiffFiles(count)),
            };
        }
        match (paths, self.rev, self.inspect) {
            ((None, None, None), _, _) if unified.is_some() => {
                Err(UsageError::UnifiedWithoutTwoFiles)
            }
            ((None, None, None), _, _) if self.readonly_left || self.readonly_right => {
                Err(UsageError::ReadonlyWithoutTwoFiles)
            }
            ((None, None, None), _, _) if self.op.is_some() => Err(UsageError::OpWithTwoFiles),
            ((None, None, None), rev, true) => {
                Ok(Invocation::Batch(Batch::ChangesInspect { rev, json: self.json }))
            }
            ((None, None, None), rev, false) => Ok(Invocation::Window(Window::DiffChanges {
                rev,
                diff: self.diff.over(&settings.two_way()),
                title: self.title,
                read_only: false,
            })),
            ((Some(_), None, None), _, true) => Err(UsageError::InspectNative),
            ((Some(path), None, None), rev, false) => Ok(Invocation::Window(Window::DiffNative {
                path,
                rev,
                op: self.op,
                last_change: self.last_change,
                diff: self.diff.over(&settings.two_way()),
                title: self.title,
                headings: None,
                read_only: false,
            })),
            ((Some(_), Some(_), None), Some(_), _) => Err(UsageError::RevWithTwoFiles),
            ((Some(_), Some(_), _), None, _) if self.op.is_some() => {
                Err(UsageError::OpWithTwoFiles)
            }
            ((Some(left), Some(right), None), None, inspect) => Ok(if inspect {
                Invocation::Batch(Batch::DiffInspect {
                    left,
                    right,
                    diff: self.diff.over(&settings.two_way()),
                    json: self.json,
                    unified,
                })
            } else {
                Invocation::Window(Window::Diff(Diff {
                    left,
                    right,
                    diff: self.diff.over(&settings.two_way()),
                    title: self.title,
                    readonly_left: self.readonly_left,
                    readonly_right: self.readonly_right,
                }))
            }),
            _ => Err(UsageError::DiffFiles(count)),
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;
    use merge_core::diff::{self, LineEndingRule};
    use merge_core::merge3::{HunkLevel, Refine, SameChange};

    use super::*;
    use merge_config::settings::Settings;

    fn parsed(args: &[&str]) -> Result<Invocation, ParseError> {
        parse(std::iter::once("triad-merge").chain(args.iter().copied()))
    }

    fn ok(args: &[&str]) -> Invocation {
        parsed(args).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    }

    fn usage(args: &[&str]) -> UsageError {
        match parsed(args) {
            Err(ParseError::Usage(e)) => e,
            other => panic!("{args:?}: expected a usage error, got {other:?}"),
        }
    }

    fn clap_kind(args: &[&str]) -> ErrorKind {
        match parsed(args) {
            Err(ParseError::Clap(e)) => e.kind(),
            other => panic!("{args:?}: expected a clap error, got {other:?}"),
        }
    }

    fn files() -> MergeFiles {
        MergeFiles { base: "b".into(), left: "l".into(), right: "r".into() }
    }

    #[test]
    fn edit_takes_three_files_and_opens_a_window_unless_headless() {
        let edit = Edit {
            left: "l".into(),
            right: "r".into(),
            output: "o".into(),
            title: Some("t".to_owned()),
        };
        assert_eq!(
            ok(&["edit", "l", "r", "o", "--title", "t"]),
            Invocation::Window(Window::Edit(edit.clone()))
        );
        assert_eq!(
            ok(&["edit", "l", "r", "o", "--title", "t", "--headless", "--commands", "c"]),
            Invocation::Batch(Batch::Edit { edit, commands: Some("c".into()) })
        );
        let rejected = |args: &[&str]| match parsed(args) {
            Err(ParseError::Clap(error)) => error.kind(),
            other => panic!("clap refuses {args:?}: {other:?}"),
        };
        assert_eq!(rejected(&["edit", "l", "r"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(
            rejected(&["edit", "l", "r", "o", "--commands", "c"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn settings_options_keep_the_runs_semantics_same_change_and_marker_length() {
        let chosen = MergeOptions {
            semantics: merge_core::merge3::Semantics::Jj,
            same_change: SameChange::Keep,
            marker_length: 11,
            ..MergeOptions::default()
        };
        let settings = Settings { refine: Refine::Off, ..Settings::default() };
        let options = DiffFlags::default().merge_options(&settings, &chosen);
        assert_eq!(options, MergeOptions { refine: Refine::Off, ..chosen });
    }

    fn merge(output: &str) -> Merge {
        Merge {
            files: files(),
            output: output.into(),
            options: MergeOptions::default(),
            flags: DiffFlags::default(),
            semantics: SemanticsFlags::default(),
            labels: Labels::three_way("", "", ""),
            title: None,
            commands: None,
            listed_at: None,
        }
    }

    #[test]
    fn the_shortest_marker_length_is_one() {
        let Invocation::Window(Window::Merge(merge)) =
            ok(&["b", "l", "r", "o", "--marker-length", "1"])
        else {
            panic!("a merge");
        };
        assert_eq!(merge.options.marker_length, 1);
    }

    #[test]
    fn the_longest_marker_length_is_accepted() {
        let Invocation::Window(Window::Merge(merge)) =
            ok(&["b", "l", "r", "o", "--marker-length", "65536"])
        else {
            panic!("a merge");
        };
        assert_eq!(merge.options.marker_length, 65_536);
    }

    #[test]
    fn a_marker_length_above_the_longest_is_refused() {
        for value in ["65537", &usize::MAX.to_string()] {
            let error = marker_length(value).expect_err("too long");
            assert_eq!(error, "must be at most 65536");
        }
    }

    #[test]
    fn no_arguments_open_the_dialog() {
        assert_eq!(ok(&[]), Invocation::Window(Window::OpenDialog));
    }

    #[test]
    fn the_positional_git_form_and_the_output_flag_give_the_same_merge() {
        assert_eq!(ok(&["b", "l", "r", "o"]), Invocation::Window(Window::Merge(merge("o"))));
        assert_eq!(ok(&["b", "l", "r", "-o", "o"]), Invocation::Window(Window::Merge(merge("o"))));
        assert_eq!(
            ok(&["b", "l", "r", "--output", "o"]),
            Invocation::Window(Window::Merge(merge("o")))
        );
    }

    #[test]
    fn headless_takes_either_output_form() {
        assert_eq!(ok(&["--headless", "b", "l", "r", "-o", "o"]), headless("o", None));
        assert_eq!(ok(&["b", "l", "r", "o", "--headless"]), headless("o", None));
    }

    fn headless(output: &str, commands: Option<&str>) -> Invocation {
        Invocation::Batch(Batch::Headless {
            merge: Merge { commands: commands.map(PathBuf::from), ..merge(output) },
        })
    }

    #[test]
    fn headless_takes_a_command_file() {
        assert_eq!(
            ok(&["--headless", "b", "l", "r", "-o", "o", "--commands", "c"]),
            headless("o", Some("c"))
        );
        assert_eq!(
            ok(&["--commands=c", "b", "l", "r", "o", "--headless"]),
            headless("o", Some("c"))
        );
    }

    /// Spec §6.1: without --headless, the merge window opens with the commands applied.
    #[test]
    fn a_command_file_opens_the_window_with_its_commands() {
        assert_eq!(
            ok(&["b", "l", "r", "o", "--commands", "c", "--listed-at", "t"]),
            Invocation::Window(Window::Merge(Merge {
                commands: Some(PathBuf::from("c")),
                listed_at: Some("t".to_owned()),
                ..merge("o")
            }))
        );
        assert_eq!(
            usage(&["b", "l", "r", "o", "--commands", "c"]),
            UsageError::MergeCommandsWithoutListing
        );
        assert_eq!(
            clap_kind(&["b", "l", "r", "o", "--listed-at", "t"]),
            ErrorKind::MissingRequiredArgument
        );
        assert_eq!(
            clap_kind(&["inspect", "b", "l", "r", "--commands", "c"]),
            ErrorKind::UnknownArgument
        );
    }

    #[test]
    fn merge_options_labels_and_title_are_read() {
        let args = [
            "b",
            "l",
            "r",
            "-o",
            "o",
            "--diff-algorithm",
            "myers-minimal",
            "--ignore-whitespace",
            "amount",
            "--marker-length",
            "9",
            "--title",
            "T",
            "--label-left",
            "ours",
            "--label-base",
            "anc",
            "--label-right",
            "theirs",
        ];
        let expected = Merge {
            options: MergeOptions {
                diff: DiffOptions {
                    algorithm: diff::Algorithm::MyersMinimal,
                    whitespace: diff::Whitespace::Amount,
                    ..DiffOptions::default()
                },
                refine: Refine::Ends,
                marker_length: 9,
                ..MergeOptions::default()
            },
            flags: DiffFlags {
                algorithm: Some(diff::Algorithm::MyersMinimal),
                whitespace: Some(diff::Whitespace::Amount),
            },
            labels: Labels::three_way("ours", "anc", "theirs"),
            title: Some("T".to_owned()),
            ..merge("o")
        };
        assert_eq!(ok(&args), Invocation::Window(Window::Merge(expected)));
    }

    #[test]
    fn every_algorithm_and_whitespace_mode_maps_to_the_core() {
        let options = |flag: &str, value: &str| match ok(&["inspect", "b", "l", "r", flag, value]) {
            Invocation::Batch(Batch::Inspect { options, .. }) => options.diff,
            other => panic!("{other:?}"),
        };
        for (value, algorithm) in [
            ("histogram", diff::Algorithm::Histogram),
            ("myers", diff::Algorithm::Myers),
            ("myers-minimal", diff::Algorithm::MyersMinimal),
        ] {
            assert_eq!(options("--diff-algorithm", value).algorithm, algorithm);
        }
        for (value, whitespace) in [
            ("none", diff::Whitespace::None),
            ("trailing", diff::Whitespace::Trailing),
            ("amount", diff::Whitespace::Amount),
            ("all", diff::Whitespace::All),
        ] {
            assert_eq!(options("--ignore-whitespace", value).whitespace, whitespace);
        }
    }

    #[test]
    fn malformed_merges_are_usage_errors() {
        assert_eq!(usage(&["b", "l"]), UsageError::MergeFiles(2));
        assert_eq!(usage(&["b"]), UsageError::MergeFiles(1));
        assert_eq!(usage(&["b", "l", "r"]), UsageError::NoOutput);
        assert_eq!(usage(&["b", "l", "r", "o", "-o", "p"]), UsageError::OutputTwice);
        assert_eq!(usage(&["--headless"]), UsageError::HeadlessWithoutFiles);
    }

    /// Option names given up for clearer ones, without aliases, each with a value its new
    /// name takes.
    const RETIRED_FLAGS: &[(&str, &str)] =
        &[("--algorithm", "myers"), ("--whitespace", "all"), ("--semantics", "jj")];

    #[test]
    fn a_retired_option_name_is_an_unknown_argument() {
        for (retired, value) in RETIRED_FLAGS {
            for form in
                [&["b", "l", "r", "o"][..], &["inspect", "b", "l", "r"], &["diff", "l", "r"]]
            {
                let args = [form, &[retired, value]].concat();
                assert_eq!(clap_kind(&args), ErrorKind::UnknownArgument, "{args:?}");
            }
        }
    }

    #[test]
    fn rejected_values_are_clap_errors() {
        assert_eq!(clap_kind(&["b", "l", "r", "o", "p"]), ErrorKind::TooManyValues);
        for bad in ["0", "-1", "x", ""] {
            let flag = format!("--marker-length={bad}");
            assert_eq!(
                clap_kind(&["b", "l", "r", "o", &flag]),
                ErrorKind::ValueValidation,
                "{bad:?}"
            );
        }
        assert_eq!(
            clap_kind(&["b", "l", "r", "o", "--diff-algorithm", "patience"]),
            ErrorKind::InvalidValue
        );
        assert_eq!(clap_kind(&["inspect", "b", "l"]), ErrorKind::WrongNumberOfValues);
        assert_eq!(clap_kind(&["--bogus"]), ErrorKind::UnknownArgument);
        assert_eq!(clap_kind(&["--help"]), ErrorKind::DisplayHelp);
        assert_eq!(clap_kind(&["--version"]), ErrorKind::DisplayVersion);
    }

    #[test]
    fn inspect_takes_three_files() {
        assert_eq!(
            ok(&["inspect", "b", "l", "r", "--json"]),
            Invocation::Batch(Batch::Inspect {
                files: files(),
                output: None,
                title: None,
                options: MergeOptions { refine: Refine::Ends, ..MergeOptions::default() },
                semantics: SemanticsFlags::default(),
                json: true,
            })
        );
        assert_eq!(
            ok(&["inspect", "b", "l", "r", "-o", "o.rs", "--title", "t.py"]),
            Invocation::Batch(Batch::Inspect {
                files: files(),
                output: Some(PathBuf::from("o.rs")),
                title: Some("t.py".to_owned()),
                options: MergeOptions { refine: Refine::Ends, ..MergeOptions::default() },
                semantics: SemanticsFlags::default(),
                json: false,
            })
        );
    }

    #[test]
    fn diff_forms() {
        assert_eq!(
            ok(&[
                "diff",
                "l",
                "r",
                "--readonly-left",
                "--title",
                "T",
                "--ignore-whitespace",
                "all"
            ]),
            Invocation::Window(Window::Diff(Diff {
                left: "l".into(),
                right: "r".into(),
                diff: DiffOptions {
                    whitespace: diff::Whitespace::All,
                    ..Settings::default().two_way()
                },
                title: Some("T".to_owned()),
                readonly_left: true,
                readonly_right: false,
            }))
        );
        assert_eq!(
            ok(&["diff", "src/a.rs", "--rev", "main"]),
            Invocation::Window(Window::DiffNative {
                path: "src/a.rs".into(),
                rev: Some("main".to_owned()),
                op: None,
                last_change: false,
                diff: Settings::default().two_way(),
                title: None,
                headings: None,
                read_only: false,
            })
        );
        assert_eq!(
            ok(&["diff", "src/a.rs"]),
            Invocation::Window(Window::DiffNative {
                path: "src/a.rs".into(),
                rev: None,
                op: None,
                last_change: false,
                diff: Settings::default().two_way(),
                title: None,
                headings: None,
                read_only: false,
            })
        );
        assert_eq!(
            ok(&["diff", "src/a.rs", "--ignore-whitespace", "amount", "--title", "T"]),
            Invocation::Window(Window::DiffNative {
                path: "src/a.rs".into(),
                rev: None,
                op: None,
                last_change: false,
                diff: DiffOptions {
                    whitespace: diff::Whitespace::Amount,
                    ..Settings::default().two_way()
                },
                title: Some("T".to_owned()),
                headings: None,
                read_only: false,
            })
        );
        assert_eq!(
            ok(&["diff", "--inspect", "l", "r", "--json"]),
            Invocation::Batch(Batch::DiffInspect {
                left: "l".into(),
                right: "r".into(),
                diff: Settings::default().two_way(),
                json: true,
                unified: None,
            })
        );
    }

    fn unified_of(args: &[&str]) -> Option<usize> {
        match ok(args) {
            Invocation::Batch(Batch::DiffInspect { unified, json: false, .. }) => unified,
            other => panic!("{args:?}: {other:?}"),
        }
    }

    /// git's default context is 3 lines (spec §6.1).
    #[test]
    fn unified_takes_an_optional_context_size_after_an_equals_sign() {
        assert_eq!(unified_of(&["diff", "--inspect", "l", "r"]), None);
        assert_eq!(unified_of(&["diff", "--inspect", "l", "r", "--unified"]), Some(3));
        assert_eq!(unified_of(&["diff", "--inspect", "--unified", "l", "r"]), Some(3));
        assert_eq!(unified_of(&["diff", "--inspect", "l", "r", "--unified=0"]), Some(0));
        assert_eq!(unified_of(&["diff", "--inspect", "l", "r", "--unified=12"]), Some(12));
        // Without `=`, a number is a file.
        assert_eq!(
            usage(&["diff", "--inspect", "l", "r", "--unified", "5"]),
            UsageError::DiffFiles(3)
        );
        assert_eq!(
            clap_kind(&["diff", "--inspect", "l", "r", "--unified=x"]),
            ErrorKind::ValueValidation
        );
        assert_eq!(
            clap_kind(&["diff", "--inspect", "l", "r", "--unified=-1"]),
            ErrorKind::ValueValidation
        );
    }

    #[test]
    fn unified_needs_inspect_and_two_files_and_no_json() {
        assert_eq!(clap_kind(&["diff", "l", "r", "--unified"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(
            clap_kind(&["diff", "--inspect", "l", "r", "--unified", "--json"]),
            ErrorKind::ArgumentConflict
        );
        assert_eq!(usage(&["diff", "--inspect", "--unified"]), UsageError::UnifiedWithoutTwoFiles);
        assert_eq!(usage(&["diff", "--inspect", "l", "--unified"]), UsageError::InspectNative);
        assert_eq!(
            usage(&["diff", "--inspect", "l", "r", "--unified", "--rev", "x"]),
            UsageError::RevWithTwoFiles
        );
    }

    #[test]
    fn malformed_diffs_are_rejected() {
        assert_eq!(usage(&["diff", "a", "b", "c"]), UsageError::DiffFiles(3));
        assert_eq!(usage(&["diff", "a", "b", "--rev", "x"]), UsageError::RevWithTwoFiles);
        assert_eq!(
            usage(&["diff", "--inspect", "a", "b", "--rev", "x"]),
            UsageError::RevWithTwoFiles
        );
        assert_eq!(usage(&["diff", "--inspect", "a"]), UsageError::InspectNative);
        assert_eq!(clap_kind(&["diff", "a", "b", "--json"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(
            clap_kind(&["diff", "--inspect", "a", "b", "--readonly-left"]),
            ErrorKind::ArgumentConflict
        );
        assert_eq!(usage(&["diff", "--op", "x"]), UsageError::OpWithTwoFiles);
    }

    #[test]
    fn diff_without_a_path_lists_the_working_copy_s_changes() {
        assert_eq!(
            ok(&["diff"]),
            Invocation::Window(Window::DiffChanges {
                rev: None,
                diff: Settings::default().two_way(),
                title: None,
                read_only: false,
            })
        );
        assert_eq!(
            ok(&["diff", "--rev", "main", "--title", "T", "--ignore-whitespace", "all"]),
            Invocation::Window(Window::DiffChanges {
                rev: Some("main".to_owned()),
                diff: DiffOptions {
                    whitespace: diff::Whitespace::All,
                    ..Settings::default().two_way()
                },
                title: Some("T".to_owned()),
                read_only: false,
            })
        );
        assert_eq!(
            ok(&["diff", "--inspect", "--rev", "main", "--json"]),
            Invocation::Batch(Batch::ChangesInspect { rev: Some("main".to_owned()), json: true })
        );
        assert_eq!(
            ok(&["diff", "--inspect"]),
            Invocation::Batch(Batch::ChangesInspect { rev: None, json: false })
        );
        assert_eq!(usage(&["diff", "--readonly-left"]), UsageError::ReadonlyWithoutTwoFiles);
        assert_eq!(usage(&["diff", "--readonly-right"]), UsageError::ReadonlyWithoutTwoFiles);
    }

    #[test]
    fn a_named_value_is_matched_case_sensitively() {
        for value in ["Myers", "MYERS", "myers_minimal"] {
            assert_eq!(
                clap_kind(&["b", "l", "r", "o", "--diff-algorithm", value]),
                ErrorKind::InvalidValue,
                "{value}"
            );
        }
        assert_eq!(
            clap_kind(&["b", "l", "r", "o", "--merge-semantics", "JJ"]),
            ErrorKind::InvalidValue
        );
    }

    #[test]
    fn help_lists_each_flags_values_and_their_help() {
        let ParseError::Clap(help) = parsed(&["--help"]).expect_err("help") else {
            panic!("clap prints help");
        };
        let text = help.render().to_string();
        for listed in [
            "auto: The caller's VCS, found from the paths\n",
            "myers-minimal",
            "trailing",
            "accept",
            "word",
        ] {
            assert!(text.contains(listed), "{listed} in {text}");
        }
    }

    #[test]
    fn only_stage_says_its_paths_list_untracked_files() {
        let help = |command: &str| {
            let ParseError::Clap(help) = parsed(&[command, "--help"]).expect_err("help") else {
                panic!("clap prints help");
            };
            help.render().to_string()
        };
        assert!(
            help("stage").contains(
                "Only the changes at or below these paths, and the untracked files there"
            ),
            "{}",
            help("stage")
        );
        for command in ["unstage", "discard"] {
            let text = help(command);
            assert!(text.contains("Only the changes at or below these paths"), "{text}");
            assert!(!text.contains("untracked"), "{text}");
        }
    }

    /// Spec §7.6: a proposal opens in the window only with the listing that it numbers.
    #[test]
    fn a_selection_takes_a_proposal_with_its_listing() {
        let select = |action| Select { action, paths: vec!["p".into()] };
        for (command, action) in
            [("stage", Action::Stage), ("unstage", Action::Unstage), ("discard", Action::Discard)]
        {
            assert_eq!(
                ok(&[command, "p", "--commands", "f", "--listed-at", "t"]),
                Invocation::Window(Window::Select {
                    select: select(action),
                    proposal: Some(SelectProposal { commands: "f".into(), listed_at: "t".into() }),
                })
            );
            assert_eq!(
                ok(&[command, "p", "--headless", "--commands", "f", "--listed-at", "t"]),
                Invocation::Batch(Batch::Select {
                    select: select(action),
                    commands: Some("f".into()),
                    listed_at: Some("t".into()),
                })
            );
            assert_eq!(
                ok(&[command, "p", "--inspect", "--json"]),
                Invocation::Batch(Batch::SelectInspect { select: select(action), json: true })
            );
            assert_eq!(
                usage(&[command, "--commands", "f"]).to_string(),
                format!(
                    "{command} --commands in the window needs --listed-at TOKEN, the listing \
                     that {command} --inspect printed"
                )
            );
        }
    }

    #[test]
    fn the_flags_of_a_selection_that_do_not_go_together_are_refused() {
        for (args, kind) in [
            (&["stage", "--listed-at", "t"][..], ErrorKind::MissingRequiredArgument),
            (&["stage", "--json"], ErrorKind::MissingRequiredArgument),
            (&["stage", "--inspect", "--headless"], ErrorKind::ArgumentConflict),
            (&["stage", "--inspect", "--commands", "f"], ErrorKind::ArgumentConflict),
        ] {
            assert_eq!(clap_kind(args), kind, "{args:?}");
        }
    }

    #[test]
    fn help_points_at_the_config_file() {
        let ParseError::Clap(help) = parsed(&["--help"]).expect_err("help") else {
            panic!("clap prints help");
        };
        assert!(
            help.render().to_string().contains(
                "--diff-algorithm, --ignore-whitespace, --merge-semantics, --same-change, \
--hunk-level, --max-file-size-mib and --blame override the config file for one run."
            ),
            "{}",
            help.render()
        );
    }

    #[test]
    fn show_config_takes_default_and_docs() {
        assert_eq!(ok(&["show-config"]), Invocation::ShowConfig { defaults: false, docs: false });
        assert_eq!(
            ok(&["show-config", "--default", "--docs"]),
            Invocation::ShowConfig { defaults: true, docs: true }
        );
        assert_eq!(clap_kind(&["show-config", "--nonsense"]), ErrorKind::UnknownArgument);
    }

    #[test]
    fn install_names_the_vcs_and_optionally_the_config_file() {
        assert_eq!(
            ok(&["install", "--git"]),
            Invocation::Batch(Batch::Install {
                vcs: RepoKind::Git,
                diff_editor: DiffEditor::Unchanged,
                config: None
            })
        );
        assert_eq!(
            ok(&["install", "--git", "--config", "c.toml"]),
            Invocation::Batch(Batch::Install {
                vcs: RepoKind::Git,
                diff_editor: DiffEditor::Unchanged,
                config: Some("c.toml".into())
            })
        );
        assert_eq!(
            ok(&["install", "--jj"]),
            Invocation::Batch(Batch::Install {
                vcs: RepoKind::Jj,
                diff_editor: DiffEditor::Unchanged,
                config: None
            })
        );
        assert_eq!(
            ok(&["install", "--jj", "--diff-editor"]),
            Invocation::Batch(Batch::Install {
                vcs: RepoKind::Jj,
                diff_editor: DiffEditor::Triad,
                config: None
            })
        );
        assert_eq!(clap_kind(&["install", "--git", "--diff-editor"]), ErrorKind::ArgumentConflict);
        assert_eq!(clap_kind(&["install", "--diff-editor"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(clap_kind(&["install", "--git", "--jj"]), ErrorKind::ArgumentConflict);
        assert_eq!(clap_kind(&["install"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(clap_kind(&["install", "--git", "extra"]), ErrorKind::UnknownArgument);
    }

    #[test]
    fn resolve_takes_an_optional_path_and_the_merge_flags() {
        assert_eq!(
            ok(&["resolve"]),
            Invocation::Window(Window::Resolve(Resolve {
                path: None,
                target: None,
                commands: None,
                listed_at: None,
                options: MergeOptions::default(),
                flags: DiffFlags::default(),
                semantics: SemanticsFlags::default(),
                rev: None,
                dry_run: false,
                reuse: false,
            }))
        );
        let args = [
            "resolve",
            "src/a.rs",
            "--ignore-whitespace",
            "amount",
            "--merge-semantics",
            "git",
            "--same-change",
            "keep",
            "--hunk-level",
            "word",
            "--marker-length",
            "9",
        ];
        assert_eq!(
            ok(&args),
            Invocation::Window(Window::Resolve(Resolve {
                path: Some("src/a.rs".into()),
                target: None,
                commands: None,
                listed_at: None,
                options: MergeOptions {
                    diff: DiffOptions {
                        whitespace: diff::Whitespace::Amount,
                        ..DiffOptions::default()
                    },
                    marker_length: 9,
                    ..MergeOptions::default()
                },
                flags: DiffFlags { algorithm: None, whitespace: Some(diff::Whitespace::Amount) },
                semantics: SemanticsFlags {
                    choice: Some(Choice::Git),
                    same_change: Some(SameChange::Keep),
                    hunk_level: Some(HunkLevel::Word),
                },
                rev: None,
                dry_run: false,
                reuse: false,
            }))
        );
    }

    #[test]
    fn resolve_in_a_revision_needs_a_path_and_a_dry_run_needs_headless() {
        let Invocation::Batch(Batch::Resolve(resolve)) =
            ok(&["resolve", "a.txt", "-r", "kx", "--headless", "--dry-run"])
        else {
            panic!("a headless resolve");
        };
        assert_eq!((resolve.rev.as_deref(), resolve.dry_run), (Some("kx"), true));
        let Invocation::Window(Window::Resolve(resolve)) =
            ok(&["resolve", "a.txt", "--revision", "kx"])
        else {
            panic!("a resolve window");
        };
        assert_eq!((resolve.rev.as_deref(), resolve.dry_run), (Some("kx"), false));
        assert_eq!(clap_kind(&["resolve", "-r", "kx"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(
            clap_kind(&["resolve", "a.txt", "-r", "kx", "--dry-run"]),
            ErrorKind::MissingRequiredArgument
        );
        assert_eq!(
            clap_kind(&["resolve", "a.txt", "--headless", "--dry-run"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn history_takes_a_path_and_diff_takes_an_operation_in_place_of_a_revision() {
        assert_eq!(
            ok(&["history", "a.txt", "--json"]),
            Invocation::Batch(Batch::Jj(JjBatch::History {
                path: "a.txt".into(),
                limit: None,
                json: true
            }))
        );
        assert_eq!(
            ok(&["history", "a.txt", "--list", "--limit", "5"]),
            Invocation::Batch(Batch::Jj(JjBatch::History {
                path: "a.txt".into(),
                limit: Some(5),
                json: false
            }))
        );
        assert_eq!(
            ok(&["history", "a.txt", "--list", "--json"]),
            Invocation::Batch(Batch::Jj(JjBatch::History {
                path: "a.txt".into(),
                limit: None,
                json: true
            }))
        );
        assert_eq!(clap_kind(&["history", "a.txt", "--limit", "x"]), ErrorKind::ValueValidation);
        assert_eq!(clap_kind(&["history"]), ErrorKind::MissingRequiredArgument);
        let Invocation::Window(Window::DiffNative { rev, op, .. }) =
            ok(&["diff", "a.txt", "--op", "abc"])
        else {
            panic!("a native diff");
        };
        assert_eq!((rev, op.as_deref()), (None, Some("abc")));
        assert_eq!(
            clap_kind(&["diff", "a.txt", "--op", "abc", "--rev", "x"]),
            ErrorKind::ArgumentConflict
        );
        assert_eq!(usage(&["diff", "l", "r", "--op", "abc"]), UsageError::OpWithTwoFiles);
    }

    #[test]
    fn last_change_applies_to_one_path_and_takes_no_other_revision() {
        for args in [["diff", "--last-change", "a.rs"], ["diff", "a.rs", "--last-change"]] {
            assert_eq!(
                ok(&args),
                Invocation::Window(Window::DiffNative {
                    path: "a.rs".into(),
                    rev: None,
                    op: None,
                    last_change: true,
                    diff: Settings::default().two_way(),
                    title: None,
                    headings: None,
                    read_only: false,
                })
            );
        }
        for other in [&["--rev", "x"][..], &["--op", "x"], &["--since", "x"], &["--inspect"]] {
            assert_eq!(
                clap_kind(&[&["diff", "a.rs", "--last-change"], other].concat()),
                ErrorKind::ArgumentConflict,
                "{other:?}"
            );
        }
        for files in [&[][..], &["l", "r"], &["a", "b", "c"]] {
            assert_eq!(
                usage(&[&["diff", "--last-change"], files].concat()),
                UsageError::LastChangeWithoutPath,
                "{files:?}"
            );
        }
    }

    #[test]
    fn absorb_to_takes_lines_of_a_hunk() {
        assert_eq!(
            ok(&["absorb", "-m", "A", "--keep", "1", "--to", "1:+2=1", "--to", "1:-1-2=1"]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb {
                paths: vec![],
                into: None,
                from: None,
                choices: vec![HunkChoice::Keep(1)],
                commits: vec!["A".to_owned()],
                lines: vec![
                    LineTo { change: 1, side: LineSide::Added, lines: 1..2, commit: 1 },
                    LineTo { change: 1, side: LineSide::Removed, lines: 0..2, commit: 1 },
                ],
                placement: Placement::UnderWorkingCopy,
                apply: false,
                listed_at: None,
                json: false,
            }))
        );
        assert_eq!(
            usage(&["absorb", "-m", "x", "--to", "1:+1=1", "--apply"]),
            UsageError::ChoicesWithoutListing
        );
    }

    #[test]
    fn absorb_parallel_places_the_new_commits_beside_at_and_needs_apply() {
        assert_eq!(
            ok(&[
                "absorb",
                "-m",
                "A",
                "--to",
                "1=1",
                "--parallel",
                "--apply",
                "--listed-at",
                "abc"
            ]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb {
                paths: vec![],
                into: None,
                from: None,
                choices: vec![HunkChoice::New { hunk: 1, commit: 1 }],
                commits: vec!["A".to_owned()],
                lines: vec![],
                placement: Placement::Parallel,
                apply: true,
                listed_at: Some("abc".to_owned()),
                json: false,
            }))
        );
        assert_eq!(clap_kind(&["absorb", "--parallel"]), ErrorKind::MissingRequiredArgument);
    }

    #[test]
    fn absorb_revision_names_the_source_in_the_window_and_the_batch() {
        assert_eq!(
            ok(&["absorb", "--revision", "@-"]),
            Invocation::Window(Window::Absorb(Absorb {
                paths: vec![],
                into: None,
                from: Some("@-".to_owned()),
                review: None,
            }))
        );
        assert!(matches!(
            ok(&["absorb", "-r", "xyz", "--list"]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb { from: Some(rev), .. })) if rev == "xyz"
        ));
    }

    #[test]
    fn absorb_takes_the_source_option_of_jj_absorb_as_a_second_name() {
        for args in [["absorb", "-f", "@-"], ["absorb", "--from", "@-"]] {
            assert_eq!(
                ok(&args),
                Invocation::Window(Window::Absorb(Absorb {
                    paths: vec![],
                    into: None,
                    from: Some("@-".to_owned()),
                    review: None,
                }))
            );
        }
    }

    #[test]
    fn absorb_without_choices_opens_the_window() {
        assert_eq!(
            ok(&["absorb"]),
            Invocation::Window(Window::Absorb(Absorb {
                paths: vec![],
                into: None,
                from: None,
                review: None
            }))
        );
        assert_eq!(
            ok(&["absorb", "a.txt", "--into", "@-"]),
            Invocation::Window(Window::Absorb(Absorb {
                paths: vec!["a.txt".into()],
                into: Some("@-".to_owned()),
                from: None,
                review: None,
            }))
        );
    }

    #[test]
    fn absorb_takes_paths_a_revset_and_its_choices_moves_first() {
        assert_eq!(
            ok(&[
                "absorb",
                "a.txt",
                "src",
                "--into",
                "mutable()",
                "--keep",
                "3",
                "--move",
                "1=kx",
                "--apply",
                "--listed-at",
                "abc",
                "--json"
            ]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb {
                paths: vec!["a.txt".into(), "src".into()],
                into: Some("mutable()".to_owned()),
                from: None,
                choices: vec![
                    HunkChoice::Move { hunk: 1, rev: "kx".to_owned() },
                    HunkChoice::Keep(3)
                ],
                commits: vec![],
                lines: vec![],
                placement: Placement::UnderWorkingCopy,
                apply: true,
                listed_at: Some("abc".to_owned()),
                json: true,
            }))
        );
        assert_eq!(usage(&["absorb", "--keep", "1", "--apply"]), UsageError::ChoicesWithoutListing);
        assert_eq!(
            usage(&["absorb", "-m", "x", "--to", "1=1", "--apply"]),
            UsageError::ChoicesWithoutListing
        );
        assert_eq!(
            ok(&["absorb", "-m", "one", "--message", "two", "--to", "2=1", "--move", "1=kx"]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb {
                paths: vec![],
                into: None,
                from: None,
                choices: vec![
                    HunkChoice::Move { hunk: 1, rev: "kx".to_owned() },
                    HunkChoice::New { hunk: 2, commit: 1 },
                ],
                commits: vec!["one".to_owned(), "two".to_owned()],
                lines: vec![],
                placement: Placement::UnderWorkingCopy,
                apply: false,
                listed_at: None,
                json: false,
            }))
        );
        assert!(matches!(
            ok(&["absorb", "-m", "one"]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb { apply: false, .. }))
        ));
        assert_eq!(clap_kind(&["absorb", "--to", "1"]), ErrorKind::ValueValidation);
        assert_eq!(
            usage(&["absorb", "--move", "1=kx", "--apply"]),
            UsageError::ChoicesWithoutListing
        );
        assert_eq!(
            clap_kind(&["absorb", "--listed-at", "abc"]),
            ErrorKind::MissingRequiredArgument
        );
        assert!(matches!(
            ok(&["absorb", "--keep", "1"]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb { apply: false, listed_at: None, .. }))
        ));
        assert!(matches!(
            ok(&["absorb", "--apply"]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb { apply: true, listed_at: None, .. }))
        ));
        assert_eq!(
            ok(&["absorb", "--list"]),
            Invocation::Batch(Batch::Jj(JjBatch::Absorb {
                paths: vec![],
                into: None,
                from: None,
                choices: vec![],
                commits: vec![],
                lines: vec![],
                placement: Placement::UnderWorkingCopy,
                apply: false,
                listed_at: None,
                json: false
            }))
        );
        for bad in ["1", "x=kx", "1="] {
            assert_eq!(clap_kind(&["absorb", "--move", bad]), ErrorKind::ValueValidation, "{bad}");
        }
    }

    #[test]
    fn split_takes_paths_descriptions_and_choices() {
        assert_eq!(
            ok(&[
                "split",
                "a.txt",
                "-r",
                "@-",
                "-m",
                "one",
                "--message",
                "two",
                "--to",
                "1=1",
                "--to",
                "3=2",
                "--to",
                "2:+4-6=1",
                "--to",
                "2:-3=2",
                "--parallel",
                "--apply",
                "--listed-at",
                "abc",
                "--json"
            ]),
            Invocation::Batch(Batch::Jj(JjBatch::Split {
                rev: Some("@-".to_owned()),
                paths: vec!["a.txt".into()],
                commits: vec!["one".to_owned(), "two".to_owned()],
                to: vec![(1, 1), (3, 2)],
                lines: vec![
                    LineTo { change: 2, side: LineSide::Added, lines: 3..6, commit: 1 },
                    LineTo { change: 2, side: LineSide::Removed, lines: 2..3, commit: 2 },
                ],
                placement: Placement::Parallel,
                apply: true,
                listed_at: Some("abc".to_owned()),
                json: true,
            }))
        );
        assert_eq!(
            ok(&["split", "--list"]),
            Invocation::Batch(Batch::Jj(JjBatch::Split {
                rev: None,
                paths: vec![],
                commits: vec![],
                to: vec![],
                lines: vec![],
                placement: Placement::UnderWorkingCopy,
                apply: false,
                listed_at: None,
                json: false,
            }))
        );
        assert_eq!(
            usage(&["split", "-m", "one", "--to", "1=1", "--apply"]),
            UsageError::ToWithoutListing
        );
        assert_eq!(
            usage(&["split", "-m", "one", "--to", "1:+2=1", "--apply"]),
            UsageError::ToWithoutListing
        );
        assert_eq!(usage(&["split", "--apply"]), UsageError::SplitWithoutCommits);
        assert_eq!(
            ok(&["split"]),
            Invocation::Window(Window::Split(Split { rev: None, paths: vec![], review: None }))
        );
        assert_eq!(
            ok(&["split", "a.txt", "--revision", "xyz"]),
            Invocation::Window(Window::Split(Split {
                rev: Some("xyz".to_owned()),
                paths: vec!["a.txt".into()],
                review: None,
            }))
        );
        for bare in [&["split", "--parallel"][..], &["split", "--listed-at", "abc"]] {
            assert_eq!(clap_kind(bare), ErrorKind::MissingRequiredArgument, "{bare:?}");
        }
        for bad in [
            "1", "x=1", "1=x", "1=", "=1", "1:2=1", "1:+=1", "1:+0=1", "1:+3-2=1", "1:+2-=1",
            "1:*2=1", "1:+x=1", ":+2=1",
        ] {
            assert_eq!(clap_kind(&["split", "--to", bad]), ErrorKind::ValueValidation, "{bad}");
        }
    }

    #[test]
    fn split_review_opens_the_window_with_the_proposal() {
        assert_eq!(
            ok(&[
                "split",
                "a.txt",
                "-m",
                "one",
                "-m",
                "two",
                "--to",
                "1=1",
                "--to",
                "2:+3-4=2",
                "--parallel",
                "--review",
                "--listed-at",
                "abc",
                "--json",
            ]),
            Invocation::Window(Window::Split(Split {
                rev: None,
                paths: vec!["a.txt".into()],
                review: Some(SplitReview {
                    commits: vec!["one".to_owned(), "two".to_owned()],
                    to: vec![(1, 1)],
                    lines: vec![LineTo {
                        change: 2,
                        side: LineSide::Added,
                        lines: 2..4,
                        commit: 2
                    }],
                    placement: Placement::Parallel,
                    listed_at: "abc".to_owned(),
                    notes: vec![],
                    json: true,
                }),
            }))
        );
        assert_eq!(usage(&["split", "-m", "one", "--review"]), UsageError::ReviewWithoutListing);
        assert_eq!(
            usage(&["split", "--review", "--listed-at", "abc"]),
            UsageError::ReviewWithoutCommits
        );
        for other in ["--apply", "--list"] {
            let args = ["split", "-m", "one", "--review", "--listed-at", "abc", other];
            assert_eq!(clap_kind(&args), ErrorKind::ArgumentConflict, "{other}");
        }
    }

    #[test]
    fn review_takes_a_reason_for_each_change() {
        let notes = vec![(1, "Because x".to_owned()), (3, "a = b".to_owned())];
        let Invocation::Window(Window::Split(Split { review: Some(review), .. })) = ok(&[
            "split",
            "-m",
            "one",
            "--note",
            "1=Because x",
            "--note",
            "3=a = b",
            "--review",
            "--listed-at",
            "abc",
        ]) else {
            panic!("the split window with a proposal");
        };
        assert_eq!(review.notes, notes);
        let Invocation::Window(Window::Absorb(Absorb { review: Some(review), .. })) = ok(&[
            "absorb",
            "--note",
            "1=Because x",
            "--note",
            "3=a = b",
            "--review",
            "--listed-at",
            "abc",
        ]) else {
            panic!("the absorb window with a proposal");
        };
        assert_eq!(review.notes, notes);
        for command in ["split", "absorb"] {
            for without in [&["--apply"][..], &[]] {
                let args = [&[command, "-m", "one", "--note", "1=x"][..], without].concat();
                assert_eq!(usage(&args), UsageError::NoteWithoutReview, "{args:?}");
            }
            for bad in ["1", "x=a", "=a", "0=a", "1="] {
                assert_eq!(
                    clap_kind(&[command, "--note", bad, "--review", "--listed-at", "abc"]),
                    ErrorKind::ValueValidation,
                    "{command} {bad}"
                );
            }
        }
    }

    #[test]
    fn absorb_review_opens_the_window_with_the_proposal() {
        assert_eq!(
            ok(&[
                "absorb",
                "--move",
                "1=xyz",
                "--keep",
                "2",
                "-m",
                "one",
                "--to",
                "3=1",
                "--to",
                "4:-2=1",
                "--review",
                "--listed-at",
                "abc",
            ]),
            Invocation::Window(Window::Absorb(Absorb {
                paths: vec![],
                into: None,
                from: None,
                review: Some(AbsorbReview {
                    choices: vec![
                        HunkChoice::Move { hunk: 1, rev: "xyz".to_owned() },
                        HunkChoice::New { hunk: 3, commit: 1 },
                        HunkChoice::Keep(2),
                    ],
                    commits: vec!["one".to_owned()],
                    lines: vec![LineTo {
                        change: 4,
                        side: LineSide::Removed,
                        lines: 1..2,
                        commit: 1
                    }],
                    placement: Placement::UnderWorkingCopy,
                    listed_at: "abc".to_owned(),
                    notes: vec![],
                    json: false,
                }),
            }))
        );
        let Invocation::Window(Window::Absorb(Absorb { review: Some(review), .. })) =
            ok(&["absorb", "--parallel", "--review", "--listed-at", "abc"])
        else {
            panic!("the absorb window with a proposal");
        };
        assert_eq!(review.placement, Placement::Parallel);
        assert_eq!(usage(&["absorb", "--keep", "1", "--review"]), UsageError::ReviewWithoutListing);
        for other in ["--apply", "--list"] {
            let args = ["absorb", "--review", "--listed-at", "abc", other];
            assert_eq!(clap_kind(&args), ErrorKind::ArgumentConflict, "{other}");
        }
        assert_eq!(
            clap_kind(&["absorb", "--listed-at", "abc"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn stack_opens_a_window_on_an_optional_revset() {
        let Invocation::Window(Window::Stack(stack)) = ok(&["stack"]) else {
            panic!("the stack window");
        };
        assert_eq!(stack.revset, None);
        let Invocation::Window(Window::Stack(stack)) = ok(&["stack", "::@"]) else {
            panic!("the stack window");
        };
        assert_eq!(stack.revset.as_deref(), Some("::@"));
        assert_eq!(clap_kind(&["stack", "a", "b"]), ErrorKind::UnknownArgument);
    }

    #[test]
    fn resolve_reuse_needs_headless_and_a_path_and_allows_a_dry_run() {
        let Invocation::Batch(Batch::Resolve(resolve)) =
            ok(&["resolve", "a.txt", "--reuse", "--headless", "--dry-run"])
        else {
            panic!("a headless resolve");
        };
        assert_eq!((resolve.reuse, resolve.dry_run, resolve.rev), (true, true, None));
        assert_eq!(clap_kind(&["resolve", "a.txt", "--reuse"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(
            clap_kind(&["resolve", "--reuse", "--headless"]),
            ErrorKind::MissingRequiredArgument
        );
        assert_eq!(
            clap_kind(&["resolve", "a.txt", "--headless", "--dry-run"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn converge_joins_revsets_and_takes_its_choices_with_headless_only() {
        assert_eq!(
            ok(&["converge", "--list", "-r", "a", "-r", "b"]),
            Invocation::Batch(Batch::Jj(JjBatch::Divergences {
                revsets: vec!["a".to_owned(), "b".to_owned()],
                json: false
            }))
        );
        let flags = ["--parents-of", "p", "--description-of", "d", "--author-of", "a"];
        assert_eq!(
            ok(&[&["converge", "--headless", "--dry-run", "--json"][..], &flags].concat()),
            Invocation::Batch(Batch::Jj(JjBatch::Converge {
                revsets: Vec::new(),
                choices: ConvergeChoices {
                    parents_of: Some("p".to_owned()),
                    description_of: Some("d".to_owned()),
                    message: None,
                    author_of: Some("a".to_owned()),
                },
                dry_run: true,
                json: true
            }))
        );
        for alone in [&flags[..2], &flags[2..4], &flags[4..], &["-m", "x"], &["--dry-run"]] {
            for (form, refusal) in [
                (&["converge", "--list"][..], ErrorKind::ArgumentConflict),
                (&["converge", "--json"], ErrorKind::MissingRequiredArgument),
                (&["converge"], ErrorKind::MissingRequiredArgument),
            ] {
                assert_eq!(clap_kind(&[form, alone].concat()), refusal, "{form:?} {alone:?}");
            }
        }
        for both in [&["-m", "x", "--description-of", "d"][..], &["--list"]] {
            assert_eq!(
                clap_kind(&[&["converge", "--headless"][..], both].concat()),
                ErrorKind::ArgumentConflict,
                "{both:?}"
            );
        }
    }

    #[test]
    fn converge_review_opens_the_window_with_the_proposal() {
        let review = ["converge", "-r", "x", "--review", "--listed-at", "abc"];
        let with = |more: &[&str]| {
            let Invocation::Window(Window::Converge(converge)) = ok(&[&review, more].concat())
            else {
                panic!("the converge window");
            };
            assert_eq!(converge.revsets, ["x"]);
            converge.review.expect("a proposal")
        };
        assert_eq!(
            with(&[
                "--parents-of",
                "p",
                "--description-of",
                "d",
                "--author-of",
                "a",
                "--note",
                "parents=Newer = better",
                "--note",
                "author=The first",
                "--json",
            ]),
            ConvergeReview {
                choices: ConvergeChoices {
                    parents_of: Some("p".to_owned()),
                    description_of: Some("d".to_owned()),
                    message: None,
                    author_of: Some("a".to_owned()),
                },
                listed_at: "abc".to_owned(),
                notes: vec![
                    (ConvergeValue::Parents, "Newer = better".to_owned()),
                    (ConvergeValue::Author, "The first".to_owned()),
                ],
                json: true,
            }
        );
        let message = with(&["-m", "text", "--note", "description=Shorter"]);
        assert_eq!(message.choices.message.as_deref(), Some("text"));
        assert_eq!(message.notes, [(ConvergeValue::Description, "Shorter".to_owned())]);
        assert!(!message.json);
    }

    #[test]
    fn converge_review_refuses_a_bad_combination() {
        assert_eq!(usage(&["converge", "--review"]), UsageError::ReviewWithoutListing);
        let review = ["converge", "--review", "--listed-at", "abc"];
        for other in [
            &["--headless"][..],
            &["--list"],
            &["--dry-run"],
            &["-m", "x", "--description-of", "d"],
        ] {
            let args = [&review, other].concat();
            assert_eq!(clap_kind(&args), ErrorKind::ArgumentConflict, "{other:?}");
        }
        for bad in ["1=x", "parents", "parents=", "=x"] {
            let args = [&review[..], &["--note", bad]].concat();
            assert_eq!(clap_kind(&args), ErrorKind::ValueValidation, "{bad}");
        }
        for form in [&["converge"][..], &["converge", "--headless"], &["converge", "--json"]] {
            let args = [form, &["--note", "parents=x"]].concat();
            assert_eq!(usage(&args), UsageError::NoteWithoutReview, "{form:?}");
        }
        // clap drops a `requires` whose target conflicts with a flag that is present.
        for form in ["--headless", "--list"] {
            let args = ["converge", form, "--listed-at", "abc"];
            assert_eq!(clap_kind(&args), ErrorKind::ArgumentConflict, "{form}");
        }
        assert_eq!(
            clap_kind(&["converge", "--listed-at", "abc"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn converge_opens_a_window_without_list_headless_or_json() {
        let Invocation::Window(Window::Converge(converge)) = ok(&["converge", "-r", "a"]) else {
            panic!("the converge window");
        };
        assert_eq!((converge.revsets, converge.review), (vec!["a".to_owned()], None));
    }

    #[test]
    fn evolog_opens_a_window_without_list_or_json() {
        assert_eq!(
            ok(&["evolog"]),
            Invocation::Window(Window::Evolog(EvologForm { rev: None, limit: None }))
        );
        assert_eq!(
            ok(&["evolog", "-r", "x", "--limit", "3"]),
            Invocation::Window(Window::Evolog(EvologForm {
                rev: Some("x".to_owned()),
                limit: Some(3)
            }))
        );
    }

    #[test]
    fn diff_since_opens_the_directory_window_or_with_a_path_the_diff_window() {
        let since = |path: Option<&str>, rev: Option<&str>| {
            Invocation::Window(Window::DiffSince(DiffSince {
                path: path.map(Into::into),
                since: "old".to_owned(),
                rev: rev.map(str::to_owned),
                diff: Settings::default().two_way(),
                title: None,
            }))
        };
        assert_eq!(ok(&["diff", "--since", "old"]), since(None, None));
        assert_eq!(ok(&["diff", "--since", "old", "-r", "x"]), since(None, Some("x")));
        assert_eq!(ok(&["diff", "a.txt", "--since", "old"]), since(Some("a.txt"), None));
    }

    #[test]
    fn diff_since_refuses_two_files_a_listed_path_and_a_revision_without_it() {
        assert_eq!(usage(&["diff", "a", "b", "--since", "old"]), UsageError::SinceWithTwoFiles);
        assert_eq!(usage(&["diff", "a", "--since", "old", "--inspect"]), UsageError::InspectNative);
        assert_eq!(clap_kind(&["diff", "-r", "x"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(
            clap_kind(&["diff", "--since", "old", "--rev", "x"]),
            ErrorKind::ArgumentConflict
        );
    }

    #[test]
    fn history_opens_a_window_without_list_or_json() {
        assert_eq!(
            ok(&["history", "a.txt"]),
            Invocation::Window(Window::History(History { path: "a.txt".into(), limit: None }))
        );
        assert_eq!(
            ok(&["history", "a.txt", "--limit", "5"]),
            Invocation::Window(Window::History(History { path: "a.txt".into(), limit: Some(5) }))
        );
    }

    #[test]
    fn stack_prints_its_list_with_list_or_json() {
        assert_eq!(
            ok(&["stack", "--list"]),
            Invocation::Batch(Batch::Jj(JjBatch::Stack { revset: None, json: false }))
        );
        assert_eq!(
            ok(&["stack", "::@", "--json"]),
            Invocation::Batch(Batch::Jj(JjBatch::Stack {
                revset: Some("::@".to_owned()),
                json: true
            }))
        );
        assert_eq!(
            ok(&["stack", "--list", "--json"]),
            Invocation::Batch(Batch::Jj(JjBatch::Stack { revset: None, json: true }))
        );
    }

    #[test]
    fn resolve_runs_headless_with_commands_for_one_path() {
        let Invocation::Batch(Batch::Resolve(resolve)) =
            ok(&["resolve", "a.txt", "--headless", "--commands", "c.jsonl"])
        else {
            panic!("a headless resolve");
        };
        assert_eq!(resolve.commands, Some(PathBuf::from("c.jsonl")));
        let Invocation::Window(Window::Resolve(_)) = ok(&["resolve", "a.txt"]) else {
            panic!("a resolve window");
        };
        assert_eq!(
            usage(&["resolve", "--headless", "--commands", "c.jsonl"]),
            UsageError::CommandsWithoutPath
        );
        assert_eq!(usage(&["resolve", "--commands", "c.jsonl"]), UsageError::CommandsWithoutPath);
    }

    /// Spec §7.4: the window applies the commands only to the merge that `--inspect` listed.
    #[test]
    fn resolve_commands_in_the_window_need_the_token_of_the_inspect() {
        assert_eq!(
            usage(&["resolve", "a.txt", "--commands", "c.jsonl"]),
            UsageError::CommandsWithoutListing
        );
        let Invocation::Window(Window::Resolve(resolve)) =
            ok(&["resolve", "a.txt", "--commands", "c.jsonl", "--listed-at", "t"])
        else {
            panic!("a resolve window with commands");
        };
        assert_eq!(
            (resolve.commands, resolve.listed_at),
            (Some(PathBuf::from("c.jsonl")), Some("t".to_owned()))
        );
        let Invocation::Batch(Batch::Resolve(resolve)) =
            ok(&["resolve", "a.txt", "--headless", "--commands", "c.jsonl", "--listed-at", "t"])
        else {
            panic!("a headless resolve");
        };
        assert_eq!(resolve.listed_at.as_deref(), Some("t"));
        assert_eq!(
            clap_kind(&["resolve", "a.txt", "--listed-at", "t"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn resolve_inspect_prints_the_regions_of_one_path() {
        let Invocation::Batch(Batch::ResolveInspect { resolve, json: true }) =
            ok(&["resolve", "a.txt", "--inspect", "--json"])
        else {
            panic!("a resolve inspect with JSON");
        };
        assert_eq!((resolve.path, resolve.rev), (Some(PathBuf::from("a.txt")), None));
        let Invocation::Batch(Batch::ResolveInspect { resolve, json: false }) =
            ok(&["resolve", "a.txt", "-r", "x", "--inspect"])
        else {
            panic!("a resolve inspect in a commit");
        };
        assert_eq!(resolve.rev.as_deref(), Some("x"));
        assert_eq!(clap_kind(&["resolve", "--inspect"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(clap_kind(&["resolve", "a.txt", "--json"]), ErrorKind::MissingRequiredArgument);
        for other in [
            &["--headless"][..],
            &["--commands", "c.jsonl"],
            &["--headless", "--reuse"],
            &["--headless", "-r", "x", "--dry-run"],
        ] {
            let args = [&["resolve", "a.txt", "--inspect"][..], other].concat();
            assert_eq!(clap_kind(&args), ErrorKind::ArgumentConflict, "{other:?}");
        }
    }

    #[test]
    fn resolve_takes_one_path_and_its_options_from_the_settings() {
        assert_eq!(clap_kind(&["resolve", "a", "b"]), ErrorKind::UnknownArgument);
        assert_eq!(clap_kind(&["resolve", "--marker-length", "0"]), ErrorKind::ValueValidation);
        let Invocation::Window(Window::Resolve(resolve)) = with(&configured(), &["resolve"]) else {
            panic!("a resolve");
        };
        assert_eq!(resolve.options.diff, configured().diff);
        assert_eq!(resolve.options.refine, configured().refine);
    }

    #[test]
    fn a_subcommand_name_after_a_merge_flag_is_a_file() {
        let Invocation::Batch(Batch::Headless { merge, .. }) =
            ok(&["--headless", "inspect", "b", "l", "r"])
        else {
            panic!("a headless merge");
        };
        assert_eq!(merge.files.base, PathBuf::from("inspect"));
        assert_eq!(merge.output, PathBuf::from("r"));
    }

    /// Trailing whitespace, Myers, no refinement, syntax boundaries: none of them the
    /// defaults.
    fn configured() -> Settings {
        Settings {
            diff: DiffOptions {
                algorithm: diff::Algorithm::Myers,
                whitespace: diff::Whitespace::Trailing,
                ..DiffOptions::default()
            },
            refine: Refine::Off,
            syntax_boundaries: true,
            ..Settings::default()
        }
    }

    fn with(settings: &Settings, args: &[&str]) -> Invocation {
        parse_with(std::iter::once("triad-merge").chain(args.iter().copied()), settings)
            .unwrap_or_else(|e| panic!("{args:?}: {e}"))
    }

    #[test]
    fn the_settings_give_the_diff_options_without_flags() {
        let settings = configured();
        let Invocation::Window(Window::Merge(merge)) = with(&settings, &["b", "l", "r", "o"])
        else {
            panic!("a merge");
        };
        assert_eq!(merge.options.diff, settings.diff);
        assert_eq!(merge.options.refine, Refine::Off);
        assert!(merge.options.syntax_boundaries);
        let Invocation::Window(Window::Diff(d)) = with(&settings, &["diff", "l", "r"]) else {
            panic!("a diff");
        };
        assert_eq!(d.diff, settings.two_way());
        let Invocation::Batch(Batch::Inspect { options, .. }) =
            with(&settings, &["inspect", "b", "l", "r"])
        else {
            panic!("inspect");
        };
        assert_eq!(options.diff, settings.diff);
        assert_eq!(options.refine, settings.refine);
        assert!(options.syntax_boundaries);
        let Invocation::Batch(Batch::DiffInspect { diff, .. }) =
            with(&settings, &["diff", "--inspect", "l", "r"])
        else {
            panic!("diff --inspect");
        };
        assert_eq!(diff, settings.two_way());
    }

    #[test]
    fn two_way_diffs_ignore_line_endings_and_merges_compare_them_by_default() {
        let settings = Settings::default();
        let rule = |invocation| match invocation {
            Invocation::Window(Window::Merge(merge)) => merge.options.diff.line_endings,
            Invocation::Batch(Batch::Inspect { options, .. }) => options.diff.line_endings,
            Invocation::Batch(Batch::DiffInspect { diff, .. })
            | Invocation::Window(
                Window::DiffNative { diff, .. } | Window::Diff(Diff { diff, .. }),
            ) => diff.line_endings,
            other => panic!("{other:?}"),
        };
        let merges = [&["b", "l", "r", "o"][..], &["inspect", "b", "l", "r"]];
        for args in merges {
            assert_eq!(rule(with(&settings, args)), LineEndingRule::Compare, "{args:?}");
        }
        let diffs = [&["diff", "l", "r"][..], &["diff", "--inspect", "l", "r"], &["diff", "path"]];
        for args in diffs {
            assert_eq!(rule(with(&settings, args)), LineEndingRule::Ignore, "{args:?}");
        }
        let flipped = Settings {
            diff: DiffOptions { line_endings: LineEndingRule::Ignore, ..DiffOptions::default() },
            diff_line_endings: LineEndingRule::Compare,
            ..Settings::default()
        };
        let merge = with(&flipped, &["b", "l", "r", "o"]);
        assert_eq!(rule(merge), LineEndingRule::Ignore);
        assert_eq!(rule(with(&flipped, &["diff", "l", "r"])), LineEndingRule::Compare);
    }

    #[test]
    fn a_changed_settings_file_keeps_the_flags_and_marker_length() {
        let Invocation::Window(Window::Merge(merge)) = with(
            &Settings::default(),
            &["b", "l", "r", "o", "--ignore-whitespace", "all", "--marker-length", "9"],
        ) else {
            panic!("a merge");
        };
        assert_eq!(
            merge.options_with(&configured()),
            MergeOptions {
                diff: DiffOptions {
                    algorithm: diff::Algorithm::Myers,
                    whitespace: diff::Whitespace::All,
                    ..DiffOptions::default()
                },
                refine: Refine::Off,
                syntax_boundaries: true,
                marker_length: 9,
                ..MergeOptions::default()
            }
        );
        let Invocation::Window(Window::Merge(plain)) =
            with(&Settings::default(), &["b", "l", "r", "o"])
        else {
            panic!("a merge");
        };
        assert_eq!(
            plain.options_with(&configured()),
            MergeOptions {
                diff: configured().diff,
                refine: Refine::Off,
                syntax_boundaries: true,
                ..MergeOptions::default()
            }
        );
    }

    #[test]
    fn flags_override_the_settings_one_at_a_time() {
        let settings = configured();
        let Invocation::Window(Window::Merge(merge)) =
            with(&settings, &["b", "l", "r", "o", "--ignore-whitespace", "none"])
        else {
            panic!("a merge");
        };
        assert_eq!(merge.options.diff.whitespace, diff::Whitespace::None);
        assert_eq!(merge.options.diff.algorithm, diff::Algorithm::Myers, "kept");
        let Invocation::Window(Window::Diff(d)) =
            with(&settings, &["diff", "l", "r", "--diff-algorithm", "histogram"])
        else {
            panic!("a diff");
        };
        assert_eq!(d.diff.algorithm, diff::Algorithm::Histogram);
        assert_eq!(d.diff.whitespace, diff::Whitespace::Trailing, "kept");
    }
}
