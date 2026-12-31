//! The forms a merge or diff takes, as the command line gives them (spec §6.1), and the ones
//! that open a window.

use std::path::{Path, PathBuf};

use merge_core::diff::{self, DiffOptions};
use merge_core::document::{Labels, MergeOptions};
use merge_core::merge3::{HunkLevel, SameChange};
use merge_syntax::language::Language;

use vcs_git::select::Action;

use crate::jj_native::{ConvergeValue, HunkChoice, LineTo, Placement};

use merge_config::settings::Choice;
use merge_config::settings::Settings;

/// A form that needs a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Window {
    /// No arguments: the open dialog.
    OpenDialog,
    /// The merge window.
    Merge(Merge),
    /// `edit LEFT RIGHT OUTPUT`: the merge window, choosing which changes OUTPUT keeps.
    Edit(Edit),
    /// `stage`, `unstage` and `discard`: the merge window beside git's changed files, choosing
    /// which changes go into the index or stay in the working tree.
    Select { select: Select, proposal: Option<SelectProposal> },
    /// The merge window beside the changed files of a jj commit, choosing which changes go to
    /// another commit or stay.
    SelectParts(SelectParts),
    /// The two-way diff window.
    Diff(Diff),
    /// `diff LEFT_DIR RIGHT_DIR`: the files that differ, each opening in the diff window.
    DiffDirs(Diff),
    /// `diff [--rev REV]`: the working copy's changed files against its parent revision, or
    /// `rev`, each opening in the diff window.
    /// `read_only`: no diff window writes the working-copy file.
    DiffChanges { rev: Option<String>, diff: DiffOptions, title: Option<String>, read_only: bool },
    /// A working-copy file against its parent revision, or `rev`.
    /// `op`: the jj operation whose working-copy commit is the left side, in place of `rev`.
    /// `last_change`: the left side is the parent of the last commit that changed the file.
    /// `read_only`: the window does not write the working-copy file.
    /// `headings`: the names of the sides, left then right, in place of the revision and the path.
    DiffNative {
        path: PathBuf,
        rev: Option<String>,
        op: Option<String>,
        last_change: bool,
        diff: DiffOptions,
        title: Option<String>,
        headings: Option<[String; 2]>,
        read_only: bool,
    },
    /// A conflict read from the repository at the working directory: `path`'s, or the first
    /// conflicted file's.
    Resolve(Resolve),
    /// `stack [REVSET]`: the conflicted jj commits, each conflict opening in the merge window.
    Stack(Stack),
    /// `history PATH`: a file's versions across jj's operation log, each opening in the diff
    /// window against the working-copy file.
    History(History),
    /// `absorb [PATH...]`: the working copy's hunks, each sent to a commit or kept.
    Absorb(Absorb),
    /// `split [PATH...]`: the changes of `@`, each sent to a new commit or kept in `@`.
    Split(Split),
    /// `diff [PATH] --since OLD [-r REV]`: a jj change against an earlier version of
    /// itself, rebased onto the change's parents; without a path, its files in a list.
    DiffSince(DiffSince),
    /// `evolog [-r REV]`: a jj change's versions, each opening `DiffSince` in a list.
    Evolog(Evolog),
    /// `converge [-r REVSET]`: the divergent jj changes, each with the commit that replaces
    /// its copies.
    Converge(Converge),
}

/// `diff [PATH] --since OLD [-r REV]` in a window (spec §7.5.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSince {
    /// One file, relative to the working directory; none for the list of files.
    pub path: Option<PathBuf>,
    /// The earlier version.
    pub since: String,
    /// The commit holding the change; none for `@`.
    pub rev: Option<String>,
    pub diff: DiffOptions,
    pub title: Option<String>,
}

/// `evolog [-r REV]` in a window (spec §7.5.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evolog {
    /// The commit whose change to list; none for `@`.
    pub rev: Option<String>,
    /// List at most this many versions, the newest.
    pub limit: Option<usize>,
}

/// `absorb [PATH...] [--into REVSET]` in a window (spec §7.5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absorb {
    /// Only the hunks under these paths; none for every path.
    pub paths: Vec<PathBuf>,
    /// The commits a hunk may go into; none for `mutable()`.
    pub into: Option<String>,
    /// The revset of the commit to absorb from; none for `@`.
    pub from: Option<String>,
    /// The proposal that `--review` opens the window with; none for a window with the
    /// choices of the listing.
    pub review: Option<AbsorbReview>,
}

/// The choices of `absorb --review`, which the window shows first (spec §7.5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsorbReview {
    pub choices: Vec<HunkChoice>,
    /// The description of each new commit, commit 1 first.
    pub commits: Vec<String>,
    /// Lines of hunks that go into new commits.
    pub lines: Vec<LineTo>,
    pub placement: Placement,
    /// The operation of the listing that the proposal numbers its hunks by.
    pub listed_at: String,
    /// The reason for the choice of each `(change, text)`, change from 1.
    pub notes: Vec<(usize, String)>,
    /// Report each write and Undo of the window as a JSON line.
    pub json: bool,
}

/// `split [PATH...] [-r REV]` in a window (spec §7.5.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// The revset of the commit to split; none for `@`.
    pub rev: Option<String>,
    /// Only the changes under these paths; none for every path.
    pub paths: Vec<PathBuf>,
    /// The proposal that `--review` opens the window with; none for a window where every
    /// change stays.
    pub review: Option<SplitReview>,
}

/// The choices of `split --review`, which the window shows first (spec §7.5.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitReview {
    /// The description of each new commit, commit 1 first.
    pub commits: Vec<String>,
    /// Each `(change, commit)`, both from 1.
    pub to: Vec<(usize, usize)>,
    /// Lines of hunks that go into a commit other than their hunk's.
    pub lines: Vec<LineTo>,
    pub placement: Placement,
    /// The operation of the listing that the proposal numbers its changes by.
    pub listed_at: String,
    /// The reason for the choice of each `(change, text)`, change from 1.
    pub notes: Vec<(usize, String)>,
    /// Report each write and Undo of the window as a JSON line.
    pub json: bool,
}

/// `history PATH` in a window (spec §7.5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    pub path: PathBuf,
    /// List at most this many versions, the newest.
    pub limit: Option<usize>,
}

/// `stack [REVSET]` in a window (spec §7.5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    /// The commits to list; none for `conflicts() & mutable()`.
    pub revset: Option<String>,
    /// The options each conflict merges with; the semantics are settled before the window
    /// opens.
    pub options: MergeOptions,
}

/// `converge [-r REVSET]...` in a window (spec §7.5.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converge {
    /// The search space, joined; empty for jj's `revsets.converge`.
    pub revsets: Vec<String>,
    /// The merge options of the stack window that opens on a conflict of the write. The
    /// semantics are settled before the window opens.
    pub options: MergeOptions,
    /// The proposal that `--review` opens the window with; none for a window with the values
    /// that jj finds.
    pub review: Option<ConvergeReview>,
}

/// The values that a converge takes from the user. Each `*_of` is a revset that names one
/// copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConvergeChoices {
    pub parents_of: Option<String>,
    pub description_of: Option<String>,
    /// The description itself, in place of that of a copy.
    pub message: Option<String>,
    pub author_of: Option<String>,
}

/// The choices of `converge --review`, which the window shows first (spec §7.5.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvergeReview {
    /// Once the window is prepared, each `*_of` is the full commit ID of a copy.
    pub choices: ConvergeChoices,
    /// The token of the change that the proposal is for.
    pub listed_at: String,
    /// The reason for the choice of each `(value, text)`.
    pub notes: Vec<(ConvergeValue, String)>,
    /// Report each write of the window as a JSON line.
    pub json: bool,
}

/// `stage`, `unstage` or `discard`, with `[PATH...]` (spec §7.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Select {
    pub action: Action,
    /// Only the changes at or below these paths; none for every tracked path.
    pub paths: Vec<PathBuf>,
}

/// A choice among the changes of a jj commit (spec §7.5.8). Only a host opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectParts {
    /// The revset of the commit with the changes.
    pub from: String,
    /// The revset of the commit that the kept changes go to. None: the dropped changes leave
    /// the commit.
    pub into: Option<String>,
    /// Only the changes at or below these paths; none for all.
    pub paths: Vec<PathBuf>,
}

/// The changes that `--commands` drops in the window of a [`Select`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectProposal {
    /// The merge commands, each line with its path.
    pub commands: PathBuf,
    /// `--listed-at`: the token of the changes that `--inspect` listed. The commands apply
    /// only to changes with this token.
    pub listed_at: String,
}

/// `edit LEFT RIGHT OUTPUT` (spec §6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// The file before the changes.
    pub left: PathBuf,
    /// The file after them.
    pub right: PathBuf,
    /// The file that takes the changes kept.
    pub output: PathBuf,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeFiles {
    pub base: PathBuf,
    pub left: PathBuf,
    pub right: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub files: MergeFiles,
    pub output: PathBuf,
    pub options: MergeOptions,
    /// The diff flags given, which hold over the settings file for the whole run.
    pub flags: DiffFlags,
    /// `--merge-semantics` and `--same-change`, where given. The run chooses the semantics once,
    /// before the merge opens, and sets them in `options`.
    pub semantics: SemanticsFlags,
    pub labels: Labels,
    pub title: Option<String>,
    /// The merge commands to apply to the automatic merge: before the write without a
    /// window, else in the window, each one step of Undo (spec §6.1).
    pub commands: Option<PathBuf>,
    /// `--listed-at`: the token of the merge that `inspect --json` listed. The commands apply
    /// only to a merge with this token.
    pub listed_at: Option<String>,
}

impl MergeFiles {
    /// The inputs' paths: left, base, right.
    #[must_use]
    pub fn paths(&self) -> [&Path; 3] {
        [&self.left, &self.base, &self.right]
    }

    /// The language of a merge of these files into `output`, titled `title`, as
    /// [`Language::of_run`] finds it.
    #[must_use]
    pub fn language(&self, output: Option<&Path>, title: Option<&str>) -> Option<Language> {
        Language::of_run(self.paths(), output, title)
    }
}

impl Merge {
    /// The language the file names give, as [`Language::of_run`] finds it.
    #[must_use]
    pub fn language(&self) -> Option<Language> {
        self.files.language(Some(&self.output), self.title.as_deref())
    }

    /// The options this merge takes from `settings`: the settings file's, with the command
    /// line's flags and marker length over them (spec §6.4).
    #[must_use]
    pub fn options_with(&self, settings: &Settings) -> MergeOptions {
        self.flags.merge_options(settings, &self.options)
    }
}

/// `--merge-semantics` and `--same-change`, where given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SemanticsFlags {
    pub choice: Option<Choice>,
    pub same_change: Option<SameChange>,
    pub hunk_level: Option<HunkLevel>,
}

/// `--diff-algorithm` and `--ignore-whitespace`, where given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffFlags {
    pub algorithm: Option<diff::Algorithm>,
    pub whitespace: Option<diff::Whitespace>,
}

impl DiffFlags {
    /// `settings` with the flags given applied.
    #[must_use]
    pub fn over(self, settings: &DiffOptions) -> DiffOptions {
        DiffOptions {
            algorithm: self.algorithm.unwrap_or(settings.algorithm),
            whitespace: self.whitespace.unwrap_or(settings.whitespace),
            ..settings.clone()
        }
    }

    /// A merge's options from `settings`, with these flags over them. The marker length,
    /// semantics and same-change rule stay `chosen`'s: they hold for the whole run.
    #[must_use]
    pub fn merge_options(self, settings: &Settings, chosen: &MergeOptions) -> MergeOptions {
        MergeOptions {
            diff: self.over(&settings.diff),
            refine: settings.refine,
            syntax_boundaries: settings.syntax_boundaries,
            ..*chosen
        }
    }
}

/// `resolve [PATH]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolve {
    /// The path given; without one, each conflicted file in turn.
    pub path: Option<PathBuf>,
    /// The file to open first, absolute or relative to the working directory: set before
    /// the window opens.
    pub target: Option<PathBuf>,
    /// With `--headless`: the merge commands applied to each file before it is written.
    pub commands: Option<PathBuf>,
    /// `--listed-at`: the token of the merge that `resolve --inspect` listed. The commands
    /// apply only to a merge with this token.
    pub listed_at: Option<String>,
    pub options: MergeOptions,
    /// The diff flags given, which hold over the settings file for the whole run.
    pub flags: DiffFlags,
    /// As [`Merge::semantics`].
    pub semantics: SemanticsFlags,
    /// `-r`: the jj revision whose commit holds the conflict; none for the working copy.
    pub rev: Option<String>,
    /// `--dry-run`: report what writing into the commit would do, and write nothing.
    pub dry_run: bool,
    /// `--reuse`: take each conflict's newest earlier resolution first (spec §7.5.5).
    pub reuse: bool,
}

impl Resolve {
    /// The revision whose commit `resolve` writes into: `-r`'s. None for a conflict on disk.
    #[must_use]
    pub fn in_commit(&self) -> Option<&str> {
        self.rev.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub left: PathBuf,
    pub right: PathBuf,
    pub diff: DiffOptions,
    pub title: Option<String>,
    pub readonly_left: bool,
    pub readonly_right: bool,
}
