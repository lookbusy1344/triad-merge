//! Every string the window shows, in one place (spec §6.5). Each function names a message of
//! the catalogues in `locales/` and formats it in the run's language through [`crate::i18n`].
//! Product names, file and VCS ids, encodings, line endings and arrows stay in code: they
//! read the same in every language.

use std::borrow::Cow;
use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::SharedString;
use merge_core::diff::{
    BlankLineRule, CaseRule, Comparison, DiffOptions, LineEndingRule, Whitespace,
};
use merge_core::diff2::Side;
use merge_core::document::Kept;
use merge_core::index::RegionIx;
use merge_core::merge3::{HunkLevel, Semantics, Source};
use merge_core::text::{Encoding, LineEnding};
use merge_session::ExitCode;
use merge_session::backend;
use merge_session::diff_tool;
use merge_session::dir_diff::{Change, ChangedFile, Content};
use merge_session::edit;
use merge_session::edit_tree;
use merge_session::git_select::{Action, Left, Skipped};
use merge_session::jj_native::{
    AbsorbHunk, Absorbed, ChangeKind, ChangeVersion, CommitEffect, ConvergeAuthor, ConvergeValue,
    ConvergedAll, Destination, DivergentChange, DivergentCopy, FileVersion, Goes, Outside,
    OutsideReason, Placement, Rewrite, SHORT_ID, Split, SplitChange, StackCommit, StackPath, Stay,
    Undoable, VersionState,
};
use merge_session::native::{LeftAt, Revision};
use merge_session::recovery::Off;
use merge_view::nav::Sides;
use merge_view::origin::WORKING_COPY_MARK;
use merge_view::status::{Divergence, Role, Status};
use vcs::{ChangeInfo, IdKind, RepoKind};

use crate::choice::{Choice, MenuAction};
use crate::i18n::{self, Locale, t};
use crate::id_chip::{CopyIds, FullId, ShortId};
use crate::local_offset;
use crate::open_dialog::{Mode, Slot};
use crate::pick_list::{self, Part, Row, Shown};
use crate::route_view;
use crate::toolbar::{BadgeForm, Tool};

/// One function per message without arguments, named for it.
macro_rules! texts {
    ($($(#[$doc:meta])* $name:ident = $id:literal;)+) => {
        $(
            $(#[$doc])*
            pub(crate) fn $name() -> SharedString {
                t!($id)
            }
        )+
    };
}

pub(crate) const APP_NAME: &str = "triad";
/// The prefix of every message on stderr, as `merge-cli` writes them.
pub(crate) const PROGRAM: &str = "triad-merge";
/// The prefix of the measurement lines on stderr (DESIGN.md §A6.7).
pub(crate) const MEASURE: &str = "triad-merge measure";
/// Between the items of a status bar, a badge or a list row.
const ITEMS: &str = " · ";

/// [`visible`] for a text of several lines, which stay lines.
pub(crate) fn visible_lines(text: &str) -> SharedString {
    text.lines().map(merge_core::unusual::escaped).collect::<Vec<_>>().join("\n").into()
}

/// `text` from a file, a path or a repository as the chrome shows it: each unusual character
/// as its escape, `\u202e`, as terminal output writes it (spec §5). A text without one is
/// shared, not copied.
pub(crate) fn visible(text: &SharedString) -> SharedString {
    match merge_core::unusual::escaped(text) {
        Cow::Borrowed(_) => text.clone(),
        Cow::Owned(escaped) => escaped.into(),
    }
}

/// `path` as a window shows it: with the separator of the platform. Paths have `/` between
/// their components in the code, in JSON and in patches. A file name on Windows cannot hold `/`.
#[must_use]
pub fn shown_path(path: &str) -> Cow<'_, str> {
    if MAIN_SEPARATOR != '/' && path.contains('/') {
        Cow::Owned(path.replace('/', MAIN_SEPARATOR_STR))
    } else {
        Cow::Borrowed(path)
    }
}

texts! {
    /// The About window's title and its menu item.
    about_title = "about-title";
    /// The About window's line under the version.
    description = "about-description";
    /// The About window's line under the description.
    vcs_support = "about-vcs-support";
    result_title = "result-title";
    toolbar = "merge-toolbar";
    diff_toolbar = "diff-toolbar";
    /// The accessible label of the merge window's aligned input lines.
    input_lines = "input-lines";
    go_to_line_field = "go-to-line-field";
    /// An input pane's count when the result's search matches nothing in it (spec §6.3).
    no_matches = "no-matches";
    /// The settings banner's close button.
    close = "close";
    copy_message = "copy-message";
}

/// The About window's version line.
pub(crate) fn version() -> SharedString {
    t!("about-version", version = env!("CARGO_PKG_VERSION")).into()
}

/// The About window's line naming the source of the build. `script/build-id` sets both
/// variables for release builds; rustc rebuilds the crate when they change.
pub(crate) fn build_of_this_binary() -> Option<SharedString> {
    let profile = if cfg!(debug_assertions) { Profile::Debug } else { Profile::Release };
    build(option_env!("TRIAD_COMMIT"), option_env!("TRIAD_CHANGE"), profile)
}

/// The commit, then the jj change; an empty value counts as none. Without a commit, a release
/// build has no line and a debug build shows the null ids, so the window keeps its release
/// layout.
pub(crate) fn build(
    commit: Option<&str>,
    change: Option<&str>,
    profile: Profile,
) -> Option<SharedString> {
    let line = |commit: &str, change: Option<&str>| match change {
        Some(change) => t!("about-build-commit-change", commit = commit, change = change).into(),
        None => t!("about-build-commit", commit = commit).into(),
    };
    match (commit.filter(|id| !id.is_empty()), profile) {
        (Some(commit), _) => Some(line(commit, change.filter(|id| !id.is_empty()))),
        (None, Profile::Debug) => Some(line(NULL_COMMIT, Some(ROOT_CHANGE))),
        (None, Profile::Release) => None,
    }
}

/// git's null object id, cut to the build line's 8 characters.
const NULL_COMMIT: &str = "00000000";
/// jj's root change id, cut to the build line's 8 characters.
const ROOT_CHANGE: &str = "zzzzzzzz";

/// The build profile, which decides whether a build without a commit shows placeholder ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Profile {
    Debug,
    Release,
}

/// The merge window's banner after another program changed OUTPUT, named `name` (spec §6.3).
pub(crate) fn output_changed_banner(name: &str) -> String {
    t!("output-changed-banner", name = name)
}

/// The settings banner's accessible label: what it is, then its errors.
pub(crate) fn settings_errors_label(errors: &str) -> String {
    t!("settings-errors", errors = errors.replace('\n', "; ").as_str())
}

/// The confirmations and alerts of Save & Exit and Cancel (spec §6.2). The first answer
/// of each goes ahead.
pub(crate) mod prompt {
    use gpui_kit::{PromptButton, SharedString};
    use merge_core::merge3::Semantics;

    use crate::i18n::t;

    texts! {
        save_unresolved = "prompt-save-unresolved";
        save_with_conflicts = "prompt-save-with-conflicts";
        keep_editing = "prompt-keep-editing";
        save_and_exit = "menu-save-and-exit";
        discard_detail = "prompt-discard-detail";
        discard = "prompt-discard";
        cannot_write = "prompt-cannot-write";
        cannot_record = "prompt-cannot-record";
        no_output = "prompt-no-output";
        quit = "prompt-quit";
        try_again = "prompt-try-again";
        save_copy_as = "menu-save-copy-as";
        restore_session = "prompt-restore-session";
        restore_detail = "prompt-restore-detail";
        restore = "prompt-restore";
        start_over = "prompt-start-over";
        cannot_restore = "prompt-cannot-restore";
        save_changes = "prompt-save-changes";
        close_choices = "prompt-close-choices";
        close_choices_detail = "prompt-close-choices-detail";
        /// The question before other parents drop the files the user fixed.
        drop_fixes = "prompt-drop-fixes";
        drop_fixes_detail = "prompt-drop-fixes-detail";
        converge_conflicts_detail = "prompt-converge-conflicts-detail";
        refresh_choices = "prompt-refresh-choices";
        refresh_choices_detail = "prompt-refresh-choices-detail";
        save = "menu-save";
        cannot_save = "prompt-cannot-save";
        cannot_open = "prompt-cannot-open";
        ok = "prompt-ok";
        changed_detail = "prompt-changed-detail";
        reload = "prompt-reload";
        keep_mine = "prompt-keep-mine";
        output_changed_detail = "prompt-output-changed-detail";
        working_copy_stale = "prompt-working-copy-stale";
        working_copy_stale_detail = "prompt-working-copy-stale-detail";
        index_left_alone = "prompt-index-left-alone";
        index_left_alone_detail = "prompt-index-left-alone-detail";
        cannot_update_working_copy = "prompt-cannot-update-working-copy";
        update_working_copy = "prompt-update-working-copy";
        not_now = "prompt-not-now";
    }

    /// The button that closes an alert. It takes the platform's role of OK.
    pub(crate) fn ok_button() -> PromptButton {
        PromptButton::ok(ok())
    }

    /// The button labelled `label`. Escape presses the answer that keeps the user's work:
    /// Keep Editing, Keep Mine or Cancel.
    pub(crate) fn button(label: SharedString) -> PromptButton {
        let keeps_work = [keep_editing(), keep_mine(), super::menu::cancel()].contains(&label);
        if keeps_work { PromptButton::cancel(label) } else { PromptButton::new(label) }
    }

    /// The question before a save into a jj commit that changes the conflicts of
    /// `descendants` of its descendants (spec §7.5.1).
    pub(crate) fn descendants_changed(descendants: usize) -> String {
        t!("prompt-descendants-changed", count = descendants)
    }

    /// The question when a file with unsaved edits changes on disk.
    pub(crate) fn changed_on_disk(name: &str) -> String {
        t!("prompt-changed-on-disk", name = name)
    }

    /// What saving with `unresolved` conflicts left does. Under git, `git mergetool` then
    /// puts back its own file, and the recovery journal holds the work (spec §6.2).
    pub(crate) fn save_unresolved_detail(unresolved: usize, semantics: Semantics) -> String {
        match semantics {
            Semantics::Git => t!("prompt-unresolved-detail-git", count = unresolved),
            Semantics::Jj => t!("prompt-unresolved-detail", count = unresolved),
        }
    }
}

/// Each descendant's change ID and its conflicted paths before and after a rewrite, one line
/// each, as `resolve -r --headless` reports them: `abc12345: a.txt, b.txt -> none`.
pub(crate) fn descendant_effects<'a>(
    effects: impl IntoIterator<Item = &'a CommitEffect>,
) -> String {
    effects
        .into_iter()
        .map(|effect| {
            let change = effect.change.id(IdKind::Change);
            format!("{change}: {} -> {}", path_list(&effect.before), path_list(&effect.after))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `paths` joined by commas, or the word for none.
fn path_list(paths: &[impl AsRef<str>]) -> String {
    if paths.is_empty() {
        t!("no-paths").to_string()
    } else {
        paths.iter().map(|path| shown_path(path.as_ref())).collect::<Vec<_>>().join(", ")
    }
}

texts! {
    /// The stack window's title (spec §7.5.1).
    stack_title = "stack-title";
    stack_empty = "stack-empty";
    history_empty = "history-empty";
    /// The evolog window's note for a version that differs in nothing (spec §7.5.4).
    evolog_no_difference = "evolog-no-difference";
    /// The accessible name of an ID chip's right-click menu, and its items (spec §6.5).
    id_menu = "id-menu";
    copy_change_id = "copy-change-id";
    copy_commit_id = "copy-commit-id";
    copy_operation_id = "copy-operation-id";
    /// The stack and history windows' button that lists again.
    refresh = "refresh";
    /// The stack window's button that previews a save.
    stack_preview_button = "stack-preview";
    preview_running = "preview-running";
}

/// The ID of `kind` of the commit `change`, on a chip whose menu copies IDs that the VCS accepts.
fn id_part(change: &ChangeInfo, divergence: Option<vcs::Divergence>, kind: IdKind) -> Part {
    let full = Some(FullId::of_commit(change, divergence));
    Part::Id(kind, ShortId { full, ..ShortId::of(change, kind) })
}

/// The IDs that name a change's commit in a window: the change's, which a rewrite keeps, and
/// the commit's too when the change is divergent.
fn change_ids(change: &ChangeInfo, divergence: Option<vcs::Divergence>) -> Vec<Part> {
    let commit = divergence.map(|_| IdKind::Commit);
    let part = |kind| id_part(change, divergence, kind);
    [IdKind::Change].into_iter().chain(commit).map(part).collect()
}

/// A listed commit's heading: its change and summary, and its commit ID when the change is
/// divergent or the commit is hidden. The tooltip holds both IDs in full.
pub(crate) fn stack_commit(commit: &StackCommit) -> Row {
    let divergence = if commit.hidden { Some(vcs::Divergence::Hidden) } else { commit.divergence };
    let row = Row {
        hover: Some(stack_commit_tooltip(commit).into()),
        ..described(&commit.change, divergence)
    };
    if commit.working_copy { marked_working_copy(row) } else { row }
}

/// A commit's IDs and its summary, or that it has none.
fn described(change: &ChangeInfo, divergence: Option<vcs::Divergence>) -> Row {
    Row {
        lead: change_ids(change, divergence),
        text: change.summary.clone().map_or_else(|| t!("no-description"), SharedString::from),
        placeholder: change.summary.is_none(),
        ..Row::default()
    }
}

/// `row`, the working-copy commit's, under jj's `@`, which its accessible name says in words.
fn marked_working_copy(row: Row) -> Row {
    let label = format!("{} {}", t!("working-copy"), row.label()).into();
    let mark = Some(SharedString::new_static(WORKING_COPY_MARK));
    Row { label: Some(label), mark, ..row }
}

/// A listed commit's tooltip: its full change and commit IDs, the time `jj log` shows, and
/// the whole description.
pub(crate) fn stack_commit_tooltip(commit: &StackCommit) -> String {
    commit_tooltip(&commit.change_id, &commit.id, commit.time, &commit.description)
}

fn commit_tooltip(
    change_id: &str,
    id: &vcs::CommitId,
    time: vcs::Timestamp,
    description: &str,
) -> String {
    let description = description.trim_end();
    let ids = t!(
        "commit-tooltip",
        change = change_id,
        commit = id.as_str(),
        date = local_offset().show(time).as_str(),
    );
    if description.is_empty() {
        format!("{ids}\n\n{}", t!("no-description"))
    } else {
        format!("{ids}\n\n{description}")
    }
}

/// The hover card of the commit `origin`, which tells if its change is divergent or it is hidden.
pub(crate) fn origin_hover(origin: &vcs::LineOrigin) -> String {
    let state = if origin.hidden {
        Some(t!("origin-hidden"))
    } else {
        origin.divergence.map(|_| t!("origin-divergent"))
    };
    merge_view::origin::hover_text(origin, local_offset(), state.as_deref())
}

/// The accessible name of a listed file, named `file`, that is in conflict.
pub(crate) fn conflicted_file(file: &str) -> String {
    format!("{file}, {}", t!("status-conflicted"))
}

/// `file`, a row of a listed file, in conflict. An `inherited` conflict has nothing to do here.
pub(crate) fn conflicted_row(file: Row, inherited: bool) -> Row {
    let label = conflicted_file(&file.label());
    let mark = inherited.then(|| t!("inherited"));
    let label = mark.iter().fold(label, |label, mark| format!("{label} {mark}"));
    Row {
        status: Some(pick_list::Status::Conflict),
        label: Some(label.into()),
        trail: mark.or(file.trail),
        quiet: inherited || file.quiet,
        ..file
    }
}

/// A listed path, conflicted. An inherited conflict names the one commit where it arises.
pub(crate) fn stack_path(path: &StackPath) -> Row {
    Row {
        status: Some(pick_list::Status::Conflict),
        text: shown_path(path.path.as_str()).into_owned().into(),
        shown: Shown::Path,
        trail: path.inherited().then(|| match path.arises.as_deref() {
            Some(origin) => t!("inherited-from", origin = origin).into(),
            None => t!("inherited"),
        }),
        quiet: path.untouched,
        ..Row::default()
    }
}

/// The pill over an inherited conflict in the result (spec §5).
pub(crate) fn inherited_pill() -> SharedString {
    t!("inherited-pill")
}

/// What the merge window says over `path` in `change`, whose conflict arises in the listed
/// commit or change `origin`.
pub(crate) fn stack_inherited(path: &str, change: &str, origin: &str) -> String {
    t!("stack-inherited", path = &*shown_path(path), change = change, origin = origin)
}

/// [`stack_inherited`] for a hidden `origin`. A resolution cannot go into a hidden commit, so
/// the text gives only where the conflict arises.
pub(crate) fn stack_inherited_hidden(path: &str, change: &str, origin: &str) -> String {
    t!("stack-inherited-hidden", path = &*shown_path(path), change = change, origin = origin)
}

/// The heading of the commits under the files of the split and absorb windows. It names
/// them changes, as the rows show their change IDs.
pub(crate) fn commits_summary(commits: usize) -> String {
    t!("count-changes", count = commits)
}

/// The stack window's summary: the conflicted commits listed.
pub(crate) fn stack_summary(commits: usize) -> String {
    t!("count-commits", count = commits)
}

/// What the stack window says after the merge window on `path` in `change` finished with
/// `code`; nothing after a cancel.
pub(crate) fn stack_note(code: ExitCode, path: &str, change: &str) -> Option<String> {
    let path = &*shown_path(path);
    match code {
        ExitCode::Resolved => Some(t!("stack-resolved", path = path, change = change)),
        ExitCode::Conflicts => Some(t!("stack-saved-conflicts", path = path, change = change)),
        ExitCode::Cancelled => None,
        ExitCode::Error => Some(t!("stack-error", path = path, change = change)),
    }
}

/// What saving the open merge window would do: whether the path resolves, and each
/// descendant's conflicts before and after.
pub(crate) fn stack_preview(rewrite: &Rewrite) -> String {
    let change = rewrite.target.id(IdKind::Change);
    let outcome = if rewrite.resolved {
        t!("preview-resolves", change = change)
    } else {
        t!("preview-keeps", change = change)
    };
    if rewrite.rewritten.is_empty() {
        format!("{outcome}\n{}", t!("preview-no-rebase"))
    } else {
        format!("{outcome}\n{}", descendant_effects(&rewrite.rewritten))
    }
}

/// A status icon's tooltip: the state in one word.
pub(crate) fn status_tooltip(status: pick_list::Status) -> SharedString {
    match status {
        pick_list::Status::Added => t!("status-added"),
        pick_list::Status::Modified => t!("status-modified"),
        pick_list::Status::Deleted => t!("status-deleted"),
        pick_list::Status::Renamed => t!("status-moved"),
        pick_list::Status::Copied => t!("status-copied"),
        pick_list::Status::Conflict => t!("status-conflicted"),
    }
}

texts! {
    /// The directory window's title without `--title` (spec §6.1).
    dirs_title = "dirs-title";
    dirs_empty = "dirs-empty";
}

/// A listed file: how it changed as an icon, its path, and in the trail a rename's old path
/// and what the file holds when it is no text: an image, or why it does not open. Its
/// accessible name says the change in words.
pub(crate) fn dir_file(file: &ChangedFile) -> Row {
    let from = file.from().unwrap_or_default();
    let from = shown_path(&from);
    let (status, change) = match &file.change {
        Change::Added => (pick_list::Status::Added, t!("file-added").to_string()),
        Change::Deleted => (pick_list::Status::Deleted, t!("file-deleted").to_string()),
        Change::Modified => (pick_list::Status::Modified, t!("file-modified").to_string()),
        Change::Renamed { .. } => (pick_list::Status::Renamed, t!("file-renamed", from = &*from)),
        Change::Copied { .. } => (pick_list::Status::Copied, t!("file-copied", from = &*from)),
    };
    // A copy shows the added icon, so its trail names the copy.
    let shown_from = match &file.change {
        Change::Renamed { .. } => Some(t!("file-from", from = &*from)),
        Change::Copied { .. } => Some(change.clone()),
        Change::Added | Change::Deleted | Change::Modified => None,
    };
    let kind = match file.content {
        Content::Text => None,
        Content::Image => Some(t!("file-image")),
        Content::Undecodable => Some(t!("file-undecodable")),
        Content::Binary => Some(t!("file-binary")),
        Content::Special => Some(t!("file-special")),
    };
    let path = shown_path(&file.display_path()).into_owned();
    let label = match &kind {
        Some(kind) => t!("file-label-why", path = path.as_str(), change = &change, why = kind),
        None => t!("file-label", path = path.as_str(), change = &change),
    };
    let trail = [shown_from.as_deref(), kind.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    let shown = if file.change == Change::Deleted { Shown::Deleted } else { Shown::Path };
    Row {
        status: Some(status),
        text: path.into(),
        shown,
        trail: (!trail.is_empty()).then(|| trail.into()),
        label: Some(label.into()),
        ..Row::default()
    }
}

/// The directory window's summary: the files listed and, for a repository's changes, the
/// revision they are compared with.
pub(crate) fn dirs_summary(files: usize, against: Option<&str>) -> String {
    let files = t!("count-files", count = files);
    match against {
        Some(rev) => t!("dirs-against", files = &files, rev = rev),
        None => files,
    }
}

/// The history window's title (spec §7.5.2).
pub(crate) fn history_title(path: &str) -> String {
    t!("history-title", path = &*shown_path(path))
}

/// A listed version: the operation where it appeared, the local time, the description, and a mark when the path holds no file there.
pub(crate) fn history_version(version: &FileVersion) -> Row {
    let mark = match version.state {
        VersionState::File => None,
        VersionState::Conflict => Some(t!("version-conflict")),
        VersionState::Absent => Some(t!("version-absent")),
        VersionState::Other => Some(t!("version-other")),
    };
    Row {
        lead: vec![Part::Operation(operation_id(&version.operation)), shown_time(version.time)],
        text: version.description.clone().into(),
        trail: mark,
        ..Row::default()
    }
}

/// Operation `full`'s chip: its first [`SHORT_ID`] characters, and a menu that copies it.
fn operation_id(full: &str) -> ShortId {
    let short = full.get(..SHORT_ID).unwrap_or(full);
    ShortId {
        text: short.to_owned().into(),
        unique: None,
        full: Some(FullId::Operation(full.to_owned().into())),
    }
}

/// An operation's time, as the history and evolog windows list it.
fn shown_time(time: vcs::Timestamp) -> Part {
    Part::Plain(local_offset().show(time).into())
}

/// The history window's summary: the versions listed.
pub(crate) fn history_summary(versions: usize) -> String {
    t!("count-versions", count = versions)
}

/// The evolog window's title (spec §7.5.4).
pub(crate) fn evolog_title(change: &str) -> String {
    t!("evolog-title", change = change)
}

/// A listed version of a change: the commit and the local time its operation ended, then the operation's description, and `(conflict)` when the version holds
/// a conflict. A version without an operation shows `-`.
/// Where a version in the evolog window stands against the change's current version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The current version, the top row; `working_copy` when the change is jj's `@`.
    Current { working_copy: bool },
    /// It differs from the current version in no file.
    Unchanged,
    /// It differs, or the check has not landed.
    Other,
}

/// The mark of the current version of an evolog: jj's `@` when it is the working copy.
pub(crate) fn current_version_mark(working_copy: bool) -> SharedString {
    if working_copy { SharedString::new_static(WORKING_COPY_MARK) } else { t!("version-current") }
}

pub(crate) fn evolog_version(version: &ChangeVersion, standing: Standing) -> Row {
    let commit = ShortId {
        text: version.short_commit().to_owned().into(),
        unique: Some(version.unique),
        full: Some(FullId::Revision {
            change: None,
            commit: version.commit.as_str().to_owned().into(),
        }),
    };
    let (time, text) = match &version.operation {
        Some(op) => (Some(shown_time(op.time)), op.description.clone()),
        None => (None, NO_OPERATION.to_owned()),
    };
    let unchanged = standing == Standing::Unchanged;
    let trail = match (version.conflicted, unchanged) {
        (true, true) => Some(t!("version-conflict-no-changes")),
        (true, false) => Some(t!("version-conflict")),
        (false, true) => Some(t!("version-no-changes")),
        (false, false) => None,
    };
    let row = Row {
        lead: [Part::Id(IdKind::Commit, commit)].into_iter().chain(time).collect(),
        text: text.into(),
        trail,
        quiet: unchanged,
        ..Row::default()
    };
    match standing {
        Standing::Current { working_copy: true } => marked_working_copy(row),
        Standing::Current { working_copy: false } => {
            let label = format!("{} {}", t!("version-current"), row.label()).into();
            Row { label: Some(label), mark: Some(current_version_mark(false)), ..row }
        }
        Standing::Unchanged | Standing::Other => row,
    }
}

/// What `evolog --list` prints in place of a missing operation.
const NO_OPERATION: &str = "-";

texts! {
    /// The line in the evolog window's files before a version is selected.
    evolog_select_version = "evolog-select-version";
}

/// The directory window's title for `diff --since` (spec §7.5.4).
pub(crate) fn interdiff_title(change: &str, since: &str) -> String {
    t!("interdiff-title", change = change, short = since)
}

/// The directory window's summary for `diff --since`: the files listed.
pub(crate) fn interdiff_summary(files: usize, since: &str) -> String {
    let files = t!("count-files", count = files);
    t!("dirs-since", files = &files, short = since)
}

/// A `diff --since` pane's title: the change at a version, rebased onto the change's parents
/// when `rebased`.
pub(crate) fn interdiff_side(change: &str, at: &str, rebased: bool) -> String {
    if rebased {
        t!("interdiff-rebased", change = change, short = at)
    } else {
        t!("interdiff-version", change = change, short = at)
    }
}

texts! {
    /// The converge window's title (spec §7.5.7).
    converge_title = "converge-title";
    /// The button that writes the solution of the one change.
    converge_write = "converge-write";
    converge_empty = "converge-empty";
    /// The tooltip of the button for the parents of a copy that descends from another.
    converge_parents_descend = "converge-parents-descend";
    converge_parents_first = "converge-parents-first";
    /// The accessible name of the solution's description field.
    converge_field = "converge-field";
    /// The text in that field while it is empty and jj finds no description.
    converge_field_prompt = "converge-field-prompt";
    converge_previewing = "converge-previewing";
    converge_moved = "converge-moved";
    converge_choice_gone = "converge-choice-gone";
    /// The warning after a refresh that drops the files the user fixed.
    converge_fixes_gone = "converge-fixes-gone";
    converge_no_difference = "converge-no-difference";
    converge_conflicted = "status-conflicted";
    converge_merged = "converge-merged";
    /// The footer while there is no preview.
    converge_no_result = "converge-no-result";
    /// The heading of the copies.
    converge_copies_heading = "converge-copies-heading";
    /// What to do about a stale working copy, after a write.
    working_copy_stale = "working-copy-stale";
}

/// The converge window's summary: the divergent changes listed.
pub(crate) fn converge_summary(changes: usize) -> String {
    t!("converge-changes", count = changes)
}

/// The heading of the selected divergent change: its change ID, the first line of the
/// `description` of its solution and its number of copies. Without a description, the text is
/// that of its row.
pub(crate) fn divergent_heading(
    change: &DivergentChange,
    description: Option<&str>,
    conflicts: Conflicts,
) -> Row {
    let row = divergent_row(change, conflicts, false);
    let title = description.and_then(|text| text.lines().next());
    match title.filter(|title| !title.is_empty()) {
        Some(title) => Row { text: title.to_owned().into(), placeholder: false, ..row },
        None if description.is_some() => {
            Row { text: t!("no-description"), placeholder: true, ..row }
        }
        None => row,
    }
}

/// The conflicted files of the solution of a change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Conflicts {
    /// Those that the user fixes in the change.
    pub own: usize,
    /// Those that a fix in a change below resolves.
    pub inherited: usize,
}

/// A change: its summary, the `conflicts` of its solution, a note when the solution
/// `drops_description` of a copy, and its number of copies. The inherited conflicts count only
/// where the change has no other, as the user has nothing to do for them.
pub(crate) fn divergent_row(
    change: &DivergentChange,
    conflicts: Conflicts,
    drops_description: bool,
) -> Row {
    let conflict = match conflicts {
        Conflicts { own: 0, inherited: 0 } => None,
        Conflicts { own: 0, inherited } => Some(t!("count-inherited-conflicts", count = inherited)),
        Conflicts { own, .. } => Some(t!("count-conflicts", count = own)),
    };
    let trail_status = (conflicts.own > 0).then_some(pick_list::Status::Conflict);
    let differ = drops_description.then(|| t!("converge-descriptions-differ").to_string());
    let copies = Some(t!("converge-copies", count = change.copies.len()));
    let trail: Vec<String> = [conflict, differ, copies].into_iter().flatten().collect();
    let trail = trail.join(ITEMS);
    let row = change.copies.first().map(|first| described(&first.change, None));
    Row { trail_status, trail: Some(trail.into()), ..row.unwrap_or_default() }
}

/// The ID of `commit`, on its chip.
pub(crate) fn commit_part(commit: &ChangeInfo) -> Part {
    Part::Id(IdKind::Commit, ShortId::of(commit, IdKind::Commit))
}

/// A commit of a divergent change: the number that jj gives it, `/0`, its ID and its summary.
fn numbered_commit(commit: &ChangeInfo, offset: usize) -> Row {
    let CopyIds { number, commit: id, .. } = CopyIds::of(commit, offset);
    let lead = vec![Part::Id(IdKind::Change, number), Part::Id(IdKind::Commit, id)];
    Row { lead, ..described(commit, None) }
}

/// A copy of the selected change: its number, its commit, its bookmarks, its summary and its
/// age at `now`, with `@` for the working-copy commit. The tooltip is that of a commit in the stack window.
pub(crate) fn divergent_copy(copy: &DivergentCopy, now: SystemTime) -> Row {
    let mut row = numbered_commit(&copy.change, copy.offset);
    row.lead.extend(copy.bookmarks.iter().map(|name| Part::Plain(name.clone().into())));
    let change_id = copy.change.full.change.as_deref().unwrap_or_default();
    let hover = commit_tooltip(change_id, &copy.id, copy.time, &copy.description);
    let row = Row {
        trail: (!copy.conflicts.is_empty()).then(|| t!("version-conflict")),
        goes: vec![Part::Plain(age(copy.time, now))],
        hover: Some(hover.into()),
        ..row
    };
    if copy.working_copy { marked_working_copy(row) } else { row }
}

/// A copy that the revset leaves out, and why.
pub(crate) fn divergent_outside(outside: &Outside) -> Row {
    let reason = match outside.reason {
        OutsideReason::Immutable => t!("converge-immutable"),
        OutsideReason::Revset => t!("converge-not-in-revset"),
    };
    Row { trail: Some(reason), quiet: true, ..numbered_commit(&outside.commit, outside.offset) }
}

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// From this age, a time shows as its date.
const DATED: u64 = 30 * DAY;

/// How long before `now` the time `time` is, `20 minutes ago`, or its date from [`DATED`]. A
/// time after `now`, as another computer's clock can give, is `just now`.
fn age(time: vcs::Timestamp, now: SystemTime) -> SharedString {
    let now = now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let then = u64::try_from(time.seconds).unwrap_or(0);
    let count = |unit: u64| usize::try_from(now.saturating_sub(then) / unit).unwrap_or(usize::MAX);
    match now.saturating_sub(then) {
        0..MINUTE => t!("converge-age-now"),
        MINUTE..HOUR => t!("converge-age-minutes", count = count(MINUTE)).into(),
        HOUR..DAY => t!("converge-age-hours", count = count(HOUR)).into(),
        DAY..DATED => t!("converge-age-days", count = count(DAY)).into(),
        _ => {
            let shown = local_offset().show(time);
            shown.split_once(' ').map_or(shown.as_str(), |(date, _)| date).to_owned().into()
        }
    }
}

/// What a value of the solution shows in place of a choice: that all of the `copies` have it.
pub(crate) fn converge_same(copies: usize) -> Part {
    const BOTH: usize = 2;
    Part::Plain(if copies == BOTH { t!("converge-same-both") } else { t!("converge-same-all") })
}

/// The accessible name of the row of `value`, which shows `parts`.
pub(crate) fn converge_value(value: ConvergeValue, parts: &[Part]) -> SharedString {
    let parts: Vec<&str> = parts.iter().map(|part| part.text().as_ref()).collect();
    visible(&format!("{}: {}", value_name(value), parts.join(" ")).trim_end().to_owned().into())
}

/// The heading of the `files` that the solution changes.
pub(crate) fn converge_files(files: usize) -> String {
    t!("converge-files", count = files)
}

/// The tooltip of the button that writes the solutions of `changes` changes.
pub(crate) fn converge_write_tip(changes: usize) -> SharedString {
    t!("converge-write-tip", count = changes).into()
}

/// What the user must do about the `conflicts` conflicted files of a change.
pub(crate) fn converge_fix(conflicts: usize) -> SharedString {
    t!("converge-fix", count = conflicts).into()
}

/// The question before a converge that keeps `conflicts` conflicted files.
pub(crate) fn converge_keep_conflicts(conflicts: usize) -> String {
    t!("prompt-converge-conflicts", count = conflicts)
}

pub(crate) fn value_name(value: ConvergeValue) -> SharedString {
    match value {
        ConvergeValue::Parents => t!("converge-parents"),
        ConvergeValue::Description => t!("converge-description"),
        ConvergeValue::Author => t!("converge-author"),
    }
}

/// The `reason` that `--note` gives for the choice of a value.
pub(crate) fn converge_reason(reason: &str) -> SharedString {
    t!("converge-reason", reason = reason).into()
}

/// What the status line asks for while `values` need a choice; none without one.
pub(crate) fn converge_choose_values(values: &[ConvergeValue]) -> Option<SharedString> {
    let name = |value: &ConvergeValue| match value {
        ConvergeValue::Parents => t!("converge-the-parents"),
        ConvergeValue::Description => t!("converge-the-description"),
        ConvergeValue::Author => t!("converge-the-author"),
    };
    let text = match values {
        [] => return None,
        [a] => t!("converge-choose-one", a = &name(a)),
        [a, b] => t!("converge-choose-two", a = &name(a), b = &name(b)),
        [a, b, c, ..] => t!("converge-choose-three", a = &name(a), b = &name(b), c = &name(c)),
    };
    Some(text.into())
}

/// The menu item that takes `value` from a copy.
pub(crate) fn converge_use(value: ConvergeValue) -> SharedString {
    match value {
        ConvergeValue::Parents => t!("converge-use-parents"),
        ConvergeValue::Description => t!("converge-use-description"),
        ConvergeValue::Author => t!("converge-use-author"),
    }
}

/// The label of the button that takes a value from copy `offset`, as jj numbers it.
pub(crate) fn take_label(offset: usize) -> SharedString {
    format!("/{offset}").into()
}

/// The accessible name of that button: the copy, what it takes, and the value `shown`.
pub(crate) fn take_name(offset: usize, value: ConvergeValue, shown: &str) -> String {
    format!("/{offset}: {}: {shown}", converge_use(value))
}

/// The tooltip of that button: what it takes, then the value `shown`.
pub(crate) fn take_tip(offset: usize, value: ConvergeValue, shown: &str) -> String {
    let copy = take_label(offset);
    let copy = copy.as_ref();
    let takes = match value {
        ConvergeValue::Parents => t!("converge-take-parents", copy = copy),
        ConvergeValue::Description => t!("converge-take-description", copy = copy),
        ConvergeValue::Author => t!("converge-take-author", copy = copy),
    };
    format!("{takes}\n\n{shown}")
}

/// The `value` of `copy`, for the tooltip of its button.
pub(crate) fn copy_value(copy: &DivergentCopy, value: ConvergeValue) -> String {
    match value {
        ConvergeValue::Parents => {
            let parent = |parent: &ChangeInfo| {
                let summary = parent.summary.clone();
                let summary = summary.unwrap_or_else(|| t!("no-description").to_string());
                format!("{} {summary}", parent.id(IdKind::Commit))
            };
            copy.parents.iter().map(parent).collect::<Vec<_>>().join("\n")
        }
        ConvergeValue::Description => match copy.description.trim_end() {
            "" => t!("no-description").to_string(),
            text => text.to_owned(),
        },
        ConvergeValue::Author => {
            let ConvergeAuthor { name, email, time } = &copy.author;
            format!("{name} <{email}>\n{}", local_offset().show(*time))
        }
    }
}

/// The preview of a write of `converged`: the conflicts of the solutions, the descendants that
/// rebase, and those that get a conflict.
pub(crate) fn converge_effects(converged: &ConvergedAll) -> SharedString {
    let rewritten = &converged.rewrite.rewritten;
    let conflicts: usize = converged.changes.iter().map(|one| one.own_conflicts().count()).sum();
    let gains = rewritten.iter().filter(|effect| !effect.gained().is_empty()).count();
    let counts = [
        (conflicts > 0).then(|| t!("count-conflicts", count = conflicts)),
        (!rewritten.is_empty()).then(|| t!("converge-rebases", count = rewritten.len())),
        (gains > 0).then(|| t!("converge-gains", count = gains)),
    ];
    let counts: Vec<String> = counts.into_iter().flatten().collect();
    let effects: SharedString =
        if counts.is_empty() { t!("converge-clean") } else { counts.join(ITEMS).into() };
    t!("converge-preview", effects = effects.as_ref()).into()
}

texts! {
    /// The absorb window's title (spec §7.5.3).
    absorb_title = "absorb-title";
    absorb_empty = "absorb-empty";
    absorb_done = "absorb-done";
    /// The note when a whole path cannot go into a commit (spec §7.5.3).
    whole_path_refused = "absorb-whole-path-refused";
    /// The button that undoes an absorb that left something to see to.
    absorb_undo = "absorb-undo";
}

/// The mark before the commit that a change goes to, in the row over the panes.
const GOES_TO: &str = "→";

/// Why a change stays in `source`, as the row over the panes gives it.
fn stays_in(stay: &Stay, source: &str) -> String {
    match stay {
        Stay::Kept => t!("stays-in", source = source),
        Stay::NoCommit => t!("stays-no-commit", source = source),
        Stay::WouldConflict(change) => {
            t!("stays-would-conflict", source = source, change = change.id(IdKind::Change))
        }
        Stay::WholePath => t!("stays-whole-path", source = source),
    }
}

/// Where the absorb window sends a hunk: an existing commit, or new commit K from 1.
#[derive(Clone, Copy)]
pub(crate) enum AbsorbTo<'a> {
    Commit(&'a Destination),
    New(usize),
}

/// A listed hunk with the commit chosen for it now, after `→`, or why it stays in `source`:
/// the listing's reason when it stays as listed, no reason when the choice keeps a hunk that
/// the listing moved.
pub(crate) fn absorb_hunk(hunk: &AbsorbHunk, to: Option<AbsorbTo<'_>>, source: &str) -> Row {
    let goes = match (to, &hunk.goes) {
        (Some(AbsorbTo::Commit(_)), _) => GOES_TO.to_owned(),
        (Some(AbsorbTo::New(commit)), _) => {
            format!("{GOES_TO} {}", t!("absorb-new-commit", commit = commit))
        }
        (None, Goes::Stays(stay)) => stays_in(stay, source),
        (None, Goes::Into(_) | Goes::New(_)) => stays_in(&Stay::Kept, source),
    };
    let target = match to {
        Some(AbsorbTo::Commit(destination)) => Some(destination),
        Some(AbsorbTo::New(_)) | None => None,
    };
    Row {
        lead: vec![Part::Plain(hunk.number.to_string().into())],
        text: shown_path(hunk.path.as_str()).into_owned().into(),
        shown: Shown::Path,
        trail: Some(goes.into()),
        goes: target.map_or_default(|target| change_ids(&target.change, target.divergence)),
        ..Row::default()
    }
}

/// The absorb window's summary: the hunks listed.
pub(crate) fn absorb_summary(hunks: usize) -> String {
    t!("count-hunks", count = hunks)
}

/// A commit a hunk may go into, as target `target` from 1, with the number of hunks going
/// there. The row starts with the digit key that sends a hunk there, for 1 to 9.
pub(crate) fn absorb_destination(destination: &Destination, target: usize, hunks: usize) -> Row {
    let Destination { change, divergence, .. } = destination;
    let key = (target <= route_view::KEYED_TARGETS).then(|| Part::Plain(target.to_string().into()));
    Row {
        lead: key.into_iter().chain(change_ids(change, *divergence)).collect(),
        text: change.summary.clone().unwrap_or_default().into(),
        trail: Some(with_hunks(hunks)),
        ..Row::default()
    }
}

/// A commit a hunk may go into, by its IDs as its row shows them.
fn absorb_name(destination: &Destination) -> String {
    let ids = change_ids(&destination.change, destination.divergence);
    ids.iter().map(|part| part.text().as_ref()).collect::<Vec<&str>>().join(" ")
}

/// The menu item that sends hunks into `destination`.
pub(crate) fn absorb_send_to(destination: &Destination) -> SharedString {
    t!("absorb-send-to", change = &absorb_name(destination)).into()
}

/// The accessible name of hunk `number`'s dot: the commit it goes into, or none for `@`.
pub(crate) fn absorb_dot(number: usize, to: Option<AbsorbTo<'_>>, source: &str) -> SharedString {
    match to {
        Some(AbsorbTo::Commit(destination)) => {
            t!("absorb-dot-commit", number = number, change = &absorb_name(destination))
        }
        Some(AbsorbTo::New(commit)) => t!("absorb-dot-new", number = number, commit = commit),
        None => t!("absorb-dot-stays", number = number, source = source),
    }
    .into()
}

/// The accessible name of the count of `count` hunks of one file that go into `to`, or stay in
/// `source` for none.
pub(crate) fn absorb_count(count: usize, to: Option<AbsorbTo<'_>>, source: &str) -> SharedString {
    let target = match to {
        Some(AbsorbTo::Commit(destination)) => absorb_name(destination),
        Some(AbsorbTo::New(commit)) => t!("absorb-new-commit", commit = commit),
        None => source.to_owned(),
    };
    t!("route-count", target = &target, changes = &t!("count-hunks", count = count)).into()
}

/// The accessible name of the count of `count` hunks of one file that go into `commits`
/// commits with no count of their own.
pub(crate) fn absorb_count_rest(count: usize, commits: usize) -> SharedString {
    let hunks = t!("count-hunks", count = count);
    t!("route-count-rest", changes = &hunks, commits = &t!("count-other-commits", count = commits))
        .into()
}

/// The menu item that sends hunks into new commit `commit`.
pub(crate) fn absorb_send_to_new(commit: usize) -> SharedString {
    t!("absorb-send-to-new", commit = commit).into()
}

/// New commit `commit`, as target `target` from 1, with the number of hunks going there.
/// The row starts with the digit key that sends a hunk there, for 1 to 9.
pub(crate) fn absorb_new_commit(target: usize, commit: usize, hunks: usize) -> Row {
    let key = (target <= route_view::KEYED_TARGETS).then(|| Part::Plain(target.to_string().into()));
    Row {
        lead: key.into_iter().collect(),
        text: t!("absorb-new-commit", commit = commit).into(),
        trail: Some(with_hunks(hunks)),
        ..Row::default()
    }
}

/// The placeholder and accessible name of new commit `commit`'s description field.
pub(crate) fn absorb_new_description(commit: usize) -> SharedString {
    t!("absorb-new-description", commit = commit).into()
}

/// Why Apply is off: new commit `commit` lacks what `reason` names.
pub(crate) fn absorb_blocked(commit: usize, reason: SplitBlock) -> SharedString {
    match reason {
        SplitBlock::NoChange => t!("absorb-blocked-change", commit = commit),
        SplitBlock::NoDescription => t!("absorb-blocked-description", commit = commit),
    }
    .into()
}

/// The source `at` as a choice, with the number of hunks kept. The row shows only its change
/// ID, also when the change is divergent.
pub(crate) fn absorb_keep(
    at: &ChangeInfo,
    divergence: Option<vcs::Divergence>,
    hunks: usize,
    working_copy: bool,
) -> Row {
    let row = Row {
        lead: vec![id_part(at, divergence, IdKind::Change)],
        trail: Some(with_hunks(hunks)),
        ..described(at, None)
    };
    if working_copy { marked_working_copy(row) } else { row }
}

/// The name of the source of `absorbed`: jj's `@`, or the change ID of the commit `--from`
/// names.
pub(crate) fn absorb_source(absorbed: &Absorbed) -> SharedString {
    if absorbed.working_copy {
        crate::route_view::STAYS_IN_WORKING_COPY.into()
    } else {
        absorbed.rewrite.target.id(IdKind::Change).to_owned().into()
    }
}

/// The start of a trail that counts, in the accessible name of its row. The row does not draw
/// it, because the space before the trail sets the count apart.
pub(crate) const TRAIL_SEPARATOR: &str = "· ";

/// The trail that counts `hunks`, 0 included.
fn with_hunks(hunks: usize) -> SharedString {
    format!("{TRAIL_SEPARATOR}{}", t!("count-hunks", count = hunks)).into()
}

/// What Apply did: the hunks moved and the commits they went into, the hunks that stay in
/// `@`, then each commit's conflicts that appeared or went, and how to go on from new ones.
pub(crate) fn absorb_note(absorbed: &Absorbed) -> String {
    let moved: Vec<&str> =
        absorbed.hunks.iter().filter_map(AbsorbHunk::target).map(|t| t.commit.as_str()).collect();
    let mut commits = moved.clone();
    commits.sort_unstable();
    commits.dedup();
    let summary = t!(
        "absorb-note",
        hunks = &t!("count-hunks", count = moved.len()),
        commits = &t!("count-commits", count = commits.len()),
    );
    let kept = absorbed.hunks.iter().filter(|hunk| matches!(hunk.goes, Goes::Stays(_))).count();
    let summary = if kept == 0 {
        summary
    } else {
        let source = absorb_source(absorbed);
        format!("{summary}\n{}", t!("absorb-kept", count = kept, source = &source))
    };
    let sent = absorbed.hunks.iter().filter(|hunk| matches!(hunk.goes, Goes::New(_))).count();
    let new = (!absorbed.commits.is_empty()).then(|| {
        t!(
            "absorb-new-note",
            changes = &t!("count-changes", count = sent),
            commits = &t!("count-new-commits", count = absorbed.commits.len()),
        )
    });
    let effects = &absorbed.rewrite.rewritten;
    let changed = effects.iter().flat_map(|effect| {
        let change = effect.change.id(IdKind::Change);
        let (gained, gone) = (effect.gained(), effect.gone());
        [
            (!gained.is_empty())
                .then(|| t!("absorb-conflict", change = change, paths = &path_list(&gained))),
            (!gone.is_empty())
                .then(|| t!("absorb-conflict-gone", change = change, paths = &path_list(&gone))),
        ]
    });
    let help = effects
        .iter()
        .any(|effect| !effect.gained().is_empty())
        .then(|| t!("absorb-conflict-help"));
    let stale = absorbed.rewrite.stale.then(|| t!("working-copy-stale"));
    [Some(summary), new]
        .into_iter()
        .chain(changed)
        .chain([help, stale].map(|line| line.map(String::from)))
        .flatten()
        .collect::<Vec<String>>()
        .join("\n")
}

/// The most commits that the note of new conflicts names. An ellipsis replaces the others,
/// so the action stays on the header line.
const NAMED_CONFLICTS: usize = 2;

/// The note of the absorb window for conflicts that a write adds: one line that names the
/// first [`NAMED_CONFLICTS`] commits with a new conflict, then what to do about a `stale`
/// working copy. The report on the terminal gives each commit and its paths. `None` when no
/// commit has a new conflict.
pub(crate) fn new_conflict_note(effects: &[CommitEffect], stale: bool) -> Option<String> {
    let mut changes: Vec<&str> = effects
        .iter()
        .filter(|effect| !effect.gained().is_empty())
        .map(|effect| effect.change.id(IdKind::Change))
        .collect();
    if changes.len() > NAMED_CONFLICTS {
        changes.truncate(NAMED_CONFLICTS);
        changes.push("…");
    }
    (!changes.is_empty()).then(|| {
        let note = t!("absorb-conflict-short", changes = &changes.join(", "));
        if stale { format!("{note}\n{}", t!("working-copy-stale")) } else { note }
    })
}

/// What Undo did: the `write` is gone, and what to do about a `stale` working copy.
pub(crate) fn undone(write: Undoable, stale: bool) -> String {
    let undone = match write {
        Undoable::Absorb => t!("absorb-undone"),
        Undoable::Split => t!("split-undone"),
    };
    if stale { format!("{undone}\n{}", t!("working-copy-stale")) } else { undone.into() }
}

/// A path absorb cannot split, and why.
pub(crate) fn absorb_skipped(path: &str, reason: &str) -> String {
    t!("absorb-skipped", path = &*shown_path(path), reason = reason)
}

texts! {
    split_heading = "split-title";
    /// The button that writes the split.
    split_write = "split-write";
    /// The tooltip and accessible name of the icon button that adds a commit.
    split_add = "split-add";
    /// The tooltip and accessible name of the button that removes a new commit.
    split_remove = "split-remove";
    /// The answer that removes a new commit with its changes.
    remove_commit_answer = "remove-commit-answer";
}

/// The split window's title: in jj, the commit split by its change ID, as jj shows it.
pub(crate) fn split_title(listed: Option<&Split>) -> SharedString {
    let heading = split_heading();
    match listed.filter(|listed| listed.repo == RepoKind::Jj) {
        Some(listed) => format!("{heading}{ITEMS}{}", listed.source.id(IdKind::Change)).into(),
        None => heading,
    }
}

/// The split window's summary: the changes listed, as hunks. A whole file counts as one.
pub(crate) fn split_summary(changes: usize) -> String {
    t!("count-hunks", count = changes)
}

/// Where the new commits go, as the placement button names it.
pub(crate) fn split_placement(placement: Placement) -> SharedString {
    match placement {
        Placement::UnderWorkingCopy => t!("split-under"),
        Placement::Parallel => t!("split-parallel"),
    }
}

/// Why the write is off while the new commits go beside `source`, which has children.
pub(crate) fn parallel_blocked(source: &str) -> SharedString {
    let under = split_placement(Placement::UnderWorkingCopy);
    let parallel = split_placement(Placement::Parallel);
    t!("route-blocked-parallel", source = source, under = &*under, parallel = &*parallel).into()
}

/// A listed change with the commit chosen for it now, after `→`, or `Stays in` `source`.
pub(crate) fn split_change(change: &SplitChange, to: Option<usize>, source: &str) -> Row {
    let goes = to.map_or_else(
        || stays_in(&Stay::Kept, source),
        |commit| format!("{GOES_TO} {}", t!("split-commit", number = commit)),
    );
    Row {
        lead: vec![Part::Plain(change.number.to_string().into())],
        text: shown_path(change.path.as_str()).into_owned().into(),
        shown: Shown::Path,
        trail: Some(goes.into()),
        ..Row::default()
    }
}

/// A file `split` lists, with the icon of what `@` does to it: `kinds` are its changes.
pub(crate) fn split_file(path: &str, kinds: impl IntoIterator<Item = ChangeKind>) -> Row {
    let path = shown_path(path);
    let (status, change, shown) = match kinds.into_iter().next() {
        Some(ChangeKind::Added) => (pick_list::Status::Added, t!("file-added"), Shown::Path),
        Some(ChangeKind::Deleted) => {
            (pick_list::Status::Deleted, t!("file-deleted"), Shown::Deleted)
        }
        _ => (pick_list::Status::Modified, t!("file-modified"), Shown::Path),
    };
    Row {
        status: Some(status),
        label: Some(t!("file-label", path = &*path, change = &change).into()),
        text: path.into_owned().into(),
        shown,
        ..Row::default()
    }
}

/// The accessible name of change `number`'s dot: the commit it goes to, or none for the
/// source, which `source` names.
pub(crate) fn split_dot(number: usize, to: Option<usize>, source: &str) -> SharedString {
    match to {
        Some(commit) => t!("split-dot-commit", number = number, commit = commit),
        None => t!("split-dot-stays", number = number, change = source),
    }
    .into()
}

/// The accessible name of the count of `count` changes of one file that go to commit `to`, or
/// stay in `source` for none.
pub(crate) fn split_count(count: usize, to: Option<usize>, source: &str) -> SharedString {
    let target = match to {
        Some(commit) => t!("split-commit", number = commit),
        None => source.to_owned(),
    };
    t!("route-count", target = &target, changes = &t!("count-changes", count = count)).into()
}

/// The accessible name of the count of `count` changes of one file that go to `commits` commits
/// with no count of their own.
pub(crate) fn split_count_rest(count: usize, commits: usize) -> SharedString {
    let changes = t!("count-changes", count = count);
    t!(
        "route-count-rest",
        changes = &changes,
        commits = &t!("count-other-commits", count = commits)
    )
    .into()
}

/// The accessible name of the dot of hunk `number`, from 1, whose lines go to more than one
/// place.
pub(crate) fn route_dot_divided(number: usize) -> SharedString {
    t!("route-dot-divided", number = number).into()
}

/// How the split window names what it splits: in jj `@` or the commit's change ID, in git
/// the working copy.
pub(crate) fn split_source(listed: &Split) -> SharedString {
    match listed.repo {
        RepoKind::Git => t!("working-copy"),
        RepoKind::Jj if listed.working_copy => SharedString::new_static(WORKING_COPY_MARK),
        RepoKind::Jj => listed.source.id(IdKind::Change).to_owned().into(),
    }
}

/// Why Split is off: `commit` takes no change, or has no description.
pub(crate) fn split_blocked(commit: usize, reason: SplitBlock) -> SharedString {
    match reason {
        SplitBlock::NoChange => t!("split-blocked-change", commit = commit),
        SplitBlock::NoDescription => t!("split-blocked-description", commit = commit),
    }
    .into()
}

/// What a new commit lacks before Split can write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SplitBlock {
    NoChange,
    NoDescription,
}

/// A new commit, from 1, with the number of changes going there.
pub(crate) fn split_commit(number: usize, changes: usize) -> Row {
    let text: SharedString = t!("split-commit", number = number).into();
    let trail = Some(with_hunks(changes));
    // The name holds the number, so the accessible name leaves out the chip.
    let label = Row { text: text.clone(), trail: trail.clone(), ..Row::default() }.label();
    Row {
        lead: vec![Part::Plain(number.to_string().into())],
        text,
        trail,
        label: Some(label),
        ..Row::default()
    }
}

/// The menu item that sends the changes to new commit `commit`.
pub(crate) fn split_send_to(commit: usize) -> SharedString {
    t!("split-send-to", commit = commit).into()
}

/// The menu item that keeps the changes in the source, which `source` names.
pub(crate) fn split_keep_in(source: &str) -> SharedString {
    t!("split-keep-in", change = source).into()
}

/// The tooltip and accessible name of the button that writes the commits and keeps the window.
pub(crate) fn split_save() -> SharedString {
    t!("split-save")
}

/// A commit that Save wrote: its change ID, its description and the number of its changes.
pub(crate) fn split_saved(commit: &ChangeInfo, changes: usize) -> Row {
    let trail = Some(with_hunks(changes));
    Row { trail, ..described(commit, None) }
}

/// The question before commit `commit` of the split window goes with its changes.
pub(crate) fn split_remove_title(commit: usize) -> SharedString {
    t!("split-remove-title", commit = commit).into()
}

/// The question before new commit `commit` of the absorb window goes with its changes.
pub(crate) fn absorb_remove_title(commit: usize) -> SharedString {
    t!("absorb-remove-title", commit = commit).into()
}

/// The detail of the question before a new commit goes: its `changes` go back to `source`.
pub(crate) fn remove_commit_detail(source: &str, changes: usize) -> String {
    t!("remove-commit-detail", source = source, hunks = &t!("count-hunks", count = changes))
}

/// The accessible name of a new commit's description field.
pub(crate) fn split_description(number: usize) -> SharedString {
    t!("split-description", number = number).into()
}

/// The source as a choice, with the number of changes that stay. The working-copy
/// commit takes jj's `@`. In git, the source is the working copy.
pub(crate) fn split_keep(listed: &Split, changes: usize) -> Row {
    let trail = Some(with_hunks(changes));
    match listed.repo {
        RepoKind::Git => Row { text: t!("working-copy"), trail, ..Row::default() },
        RepoKind::Jj => {
            absorb_keep(&listed.source, listed.divergence, changes, listed.working_copy)
        }
    }
}

/// What Split did: the changes moved and the commits that hold them, and what to do about a
/// `stale` working copy.
pub(crate) fn split_note(changes: usize, commits: usize, stale: bool) -> String {
    let note = t!(
        "split-note",
        changes = &t!("count-changes", count = changes),
        commits = &t!("count-commits", count = commits),
    );
    if stale { format!("{note}\n{}", t!("working-copy-stale")) } else { note }
}

/// The result of the split, newest first: under the source, which `source` names, the source
/// on each commit in turn; in parallel, the source and each commit on its parents.
pub(crate) fn split_result(
    placement: Placement,
    (first, commits): (usize, usize),
    parents: &[ChangeInfo],
    source: &str,
) -> String {
    let parents =
        parents.iter().map(|parent| parent.id(IdKind::Change)).collect::<Vec<_>>().join(", ");
    let numbers = (first..first + commits).map(|commit| commit.to_string());
    match placement {
        Placement::UnderWorkingCopy => std::iter::once(source.to_owned())
            .chain(numbers.rev())
            .chain([parents])
            .collect::<Vec<_>>()
            .join(" ← "),
        Placement::Parallel => {
            let tops = std::iter::once(source.to_owned()).chain(numbers);
            format!("{} ← {parents}", tops.collect::<Vec<_>>().join(", "))
        }
    }
}

/// The open dialog's window title on `mode`'s tab.
pub(crate) fn open_title(mode: Mode) -> SharedString {
    match mode {
        Mode::Merge => t!("open-title-merge"),
        Mode::Diff => t!("open-title-diff"),
    }
}

/// The name of `mode`'s tab in the open dialog.
pub(crate) fn mode_name(mode: Mode) -> SharedString {
    match mode {
        Mode::Merge => t!("mode-merge"),
        Mode::Diff => t!("mode-diff"),
    }
}

/// The open dialog's start button on `mode`'s tab, named for what it does.
pub(crate) fn start(mode: Mode) -> SharedString {
    match mode {
        Mode::Merge => t!("start-merge"),
        Mode::Diff => t!("start-diff"),
    }
}

/// The message for a key of gpui-component's own catalogue, for the text of its that triad's
/// windows show: the search panel's Replace buttons and a text field's right-click menu.
pub(crate) fn component_message(key: &str) -> Option<&'static str> {
    let id = match key {
        "Input.Replace" => "component-replace",
        "Input.Replace All" => "component-replace-all",
        "Input.Clear" => "component-clear",
        "Input.Cut" => "edit-cut",
        "Input.Copy" => "edit-copy",
        "Input.Paste" => "edit-paste",
        "Input.Select All" => "edit-select-all",
        _ => return None,
    };
    Some(id)
}

/// The keys of gpui-component's catalogue that [`component_message`] names.
pub(crate) const COMPONENT_KEYS: [&str; 7] = [
    "Input.Replace",
    "Input.Replace All",
    "Input.Clear",
    "Input.Cut",
    "Input.Copy",
    "Input.Paste",
    "Input.Select All",
];

/// A slot's name in the open dialog.
pub(crate) fn slot_name(slot: Slot) -> SharedString {
    match slot {
        Slot::Base => t!("slot-base"),
        Slot::Left => t!("slot-left"),
        Slot::Right => t!("slot-right"),
        Slot::Output => t!("slot-output"),
    }
}

/// The accessible label of a slot's Choose button.
pub(crate) fn choose_label(slot: Slot) -> SharedString {
    match slot {
        Slot::Base => t!("choose-base"),
        Slot::Left => t!("choose-left"),
        Slot::Right => t!("choose-right"),
        Slot::Output => t!("choose-output"),
    }
}

/// Why the open dialog cannot start: `slot` is empty.
pub(crate) fn missing_slot(slot: Slot) -> String {
    t!("missing-slot", slot = &slot_name(slot))
}

/// Menu and menu item names, in the platform's title case.
pub(crate) mod menu {
    use gpui_kit::SharedString;

    use crate::i18n::t;

    texts! {
        settings = "menu-settings";
        save = "menu-save";
        save_and_exit = "menu-save-and-exit";
        save_copy_as = "menu-save-copy-as";
        cancel = "menu-cancel";
        edit = "menu-edit";
        merge = "menu-merge";
        go = "menu-go";
        view = "menu-view";
        undo = "menu-undo";
        redo = "menu-redo";
        find = "menu-find";
        go_to_line = "menu-go-to-line";
        copy_as_patch = "menu-copy-as-patch";
        unified = "menu-unified";
        copy_difference_as_patch = "menu-copy-difference-as-patch";
        toggle_left = "menu-toggle-left";
        toggle_base = "menu-toggle-base";
        toggle_right = "menu-toggle-right";
        clear_choice = "menu-clear-choice";
        pick_selected_lines = "menu-pick-selected-lines";
        take_base = "menu-take-base";
        take_left = "menu-take-left";
        take_right = "menu-take-right";
        take_left_then_right = "menu-take-left-then-right";
        take_right_then_left = "menu-take-right-then-left";
        take_sorted_union = "menu-take-sorted-union";
        take_left_all_unresolved = "menu-take-left-all-unresolved";
        take_right_all_unresolved = "menu-take-right-all-unresolved";
        take_whole_left = "menu-take-whole-left";
        take_whole_right = "menu-take-whole-right";
        executable = "menu-executable";
        carry_moved_edit = "menu-carry-moved-edit";
        drop_duplicate = "menu-drop-duplicate";
        next_difference = "menu-next-difference";
        previous_difference = "menu-previous-difference";
        next_conflict = "menu-next-conflict";
        previous_conflict = "menu-previous-conflict";
        go_to_move_end = "menu-go-to-move-end";
        go_to_file_list = "menu-go-to-file-list";
        base_pane = "menu-base-pane";
        blame = "menu-blame";
        syntax = "menu-syntax";
        soft_wrap = "menu-soft-wrap";
        whitespace = "menu-whitespace";
        collapse_unchanged = "menu-collapse-unchanged";
        scroll_sync = "menu-scroll-sync";
    }
}

/// A toolbar button's text.
pub(crate) fn tool_label(tool: Tool) -> Option<SharedString> {
    tool_label_in(i18n::current(), tool).map(i18n::shared)
}

/// A toolbar button's text in `locale`.
pub(crate) fn tool_label_in(locale: Locale, tool: Tool) -> Option<Cow<'static, str>> {
    let id = match tool {
        Tool::PreviousDifference => "tool-label-difference",
        Tool::PreviousConflict => "tool-label-conflict",
        Tool::Left => "tool-label-left",
        Tool::Right => "tool-label-right",
        Tool::Base
        | Tool::LeftThenRight
        | Tool::Clear
        | Tool::NextDifference
        | Tool::NextConflict
        | Tool::RightThenLeft
        | Tool::Undo
        | Tool::Redo
        | Tool::BasePane
        | Tool::Find
        | Tool::GoToLine
        | Tool::Syntax
        | Tool::SoftWrap
        | Tool::Whitespace
        | Tool::Executable => return None,
    };
    Some(i18n::format_in(locale, id, &[]))
}

/// The More button's label in `locale`.
pub(crate) fn more_in(locale: Locale) -> Cow<'static, str> {
    i18n::format_in(locale, "more", &[])
}

/// The label of the toolbar's Save & Exit in `locale`, as its menu item names it.
pub(crate) fn save_and_exit_in(locale: Locale) -> Cow<'static, str> {
    i18n::format_in(locale, "menu-save-and-exit", &[])
}

texts! {
    /// The More button's label, and the accessible label and tooltip of it and its menu.
    more = "more";
    more_menu = "more-menu";
    /// The rows of the More menu.
    base = "more-base";
    left_then_right = "more-left-then-right";
    right_then_left = "more-right-then-left";
    none = "more-none";
}

/// A toolbar button's accessible label and tooltip.
pub(crate) fn tool_name(tool: Tool) -> SharedString {
    match tool {
        Tool::PreviousDifference => t!("tool-previous-difference"),
        Tool::NextDifference => t!("tool-next-difference"),
        Tool::PreviousConflict => t!("tool-previous-conflict"),
        Tool::NextConflict => t!("tool-next-conflict"),
        Tool::Left => t!("tool-left"),
        Tool::Base => t!("tool-base"),
        Tool::Right => t!("tool-right"),
        Tool::LeftThenRight => t!("tool-left-then-right"),
        Tool::RightThenLeft => t!("tool-right-then-left"),
        Tool::Clear => t!("tool-clear"),
        Tool::Undo => t!("tool-undo"),
        Tool::Redo => t!("tool-redo"),
        Tool::BasePane => t!("tool-base-pane"),
        Tool::Find => t!("tool-find"),
        Tool::GoToLine => t!("tool-go-to-line"),
        Tool::Syntax => t!("tool-syntax"),
        Tool::SoftWrap => t!("tool-soft-wrap"),
        Tool::Whitespace => t!("tool-whitespace"),
        Tool::Executable => t!("tool-executable"),
    }
}

/// What a pick target's label says of its region beside where it sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickNote {
    /// Nothing: one side's whole text, or never a choice of lines.
    None,
    /// A selection keeps part of the change.
    Part,
    /// An unresolved conflict.
    Unresolved,
    /// An unresolved conflict a parent commit holds too (spec §7.5.1).
    Inherited,
}

/// A pick target's accessible label: the pane's title, where its region sits, and whether
/// it is kept in part, an unresolved conflict or an inherited one. The label carries that state
/// because macOS reads a mixed toggle as on.
pub(crate) fn pick_label(title: &str, region: RegionIx, regions: usize, note: PickNote) -> String {
    let region = region.next().get();
    match note {
        PickNote::None => t!("pick-label", title = title, region = region, regions = regions),
        PickNote::Part => {
            t!("pick-label-part", title = title, region = region, regions = regions)
        }
        PickNote::Unresolved => {
            t!("pick-label-unresolved", title = title, region = region, regions = regions)
        }
        PickNote::Inherited => {
            t!("pick-label-inherited", title = title, region = region, regions = regions)
        }
    }
}

/// A line number's accessible label when it picks its line: the line's number and the
/// pane's title. Its toggle state says whether the line is picked.
pub(crate) fn line_pick_label(title: &str, line: usize) -> String {
    t!("line-pick-label", line = line, title = title)
}

/// The toolbar's conflict count: how many conflicts are unresolved out of all of them,
/// led by the current conflict's `number` when the caret is in one, and the `sides` that
/// conflict keeps in a merge of more than two. In a conflict, the short `form` leaves out the
/// unresolved count. `None` for a merge without conflicts.
pub(crate) fn conflict_badge(
    status: &Status,
    number: Option<usize>,
    sides: Option<Sides>,
    form: BadgeForm,
) -> Option<String> {
    let Status { conflicts, unresolved, .. } = *status;
    match (conflicts, unresolved, number) {
        (0, _, _) => None,
        (all, left, Some(number)) => {
            let left = (form == BadgeForm::Full).then_some(left);
            Some(current_conflict_badge(i18n::current(), number, all, sides, left))
        }
        (1, 0, None) => Some(t!("badge-resolved-one").to_string()),
        (all, 0, None) => Some(t!("badge-resolved-all", count = all)),
        (all, left, None) => Some(t!("badge-unresolved-of", unresolved = left, count = all)),
    }
}

/// The conflict badge in `locale` while the caret is in conflict `number` of `all`, which
/// keeps `sides`, with `unresolved` conflicts left. The short badge has no `unresolved`.
pub(crate) fn current_conflict_badge(
    locale: Locale,
    number: usize,
    all: usize,
    sides: Option<Sides>,
    unresolved: Option<usize>,
) -> String {
    let current = i18n::format_in(
        locale,
        "badge-conflict",
        &[("number", number.into()), ("count", all.into())],
    );
    let sides = sides.map(|Sides { kept, of }| {
        i18n::format_in(locale, "badge-sides", &[("kept", kept.into()), ("sides", of.into())])
    });
    let left = unresolved.map(|unresolved| match unresolved {
        0 => i18n::format_in(locale, "badge-all-resolved", &[]),
        _ => i18n::format_in(locale, "unresolved", &[("count", unresolved.into())]),
    });
    [Some(current), sides, left].into_iter().flatten().collect::<Vec<_>>().join(ITEMS)
}

/// A side-pane cell's accessible label: its pane, its line number and its text, or that the
/// pane has no line in this row, with the base lines it deleted there, if any.
pub(crate) fn cell_label(
    title: &str,
    line: Option<(usize, &str)>,
    deleted: Option<usize>,
) -> String {
    match (line, deleted) {
        (Some((n, text)), _) => t!("cell-line", title = title, line = n + 1, text = text),
        (None, None) => t!("cell-no-line", title = title),
        (None, Some(lines)) => {
            t!("cell-no-line-deleted", title = title, deleted = &deleted_label(lines))
        }
    }
}

/// A pane's role: the chip beside a file name, or the title of a pane without one.
/// A diff side's title at `left`'s revision, marked when the file does not exist there.
pub(crate) fn revision_title(left: &LeftAt) -> String {
    let name = match &left.revision {
        Revision::Named(name) => Cow::Borrowed(name.as_str()),
        Revision::Operation(short) => Cow::Owned(t!("at-operation", operation = short)),
    };
    if left.exists { name.into_owned() } else { no_file(&name) }
}

/// The note of an image pane whose side has no file.
pub(crate) fn image_no_file() -> SharedString {
    t!("whole-absent")
}

/// Why an image pane shows no image: its bytes match no format the window shows.
pub(crate) fn image_unknown() -> SharedString {
    t!("image-unknown")
}

/// Why an image pane shows no image: its header does not read, for `reason`.
pub(crate) fn image_unreadable(reason: &str) -> String {
    t!("image-unreadable", reason = reason)
}

/// Why an image pane shows no image: a side passes `max` pixels.
pub(crate) fn image_too_large(width: u32, height: u32, max: u32) -> String {
    let [width, height, max] =
        [width, height, max].map(|n| usize::try_from(n).unwrap_or(usize::MAX));
    t!("image-too-large", width = width, height = height, max = max)
}

/// An image's details in its pane heading: `PNG · 640 × 480 · 1,234 bytes`.
pub(crate) fn image_details(format: &str, width: u32, height: u32, bytes: usize) -> String {
    let bytes = t!("whole-bytes", count = bytes);
    format!("{format}{ITEMS}{width} × {height}{ITEMS}{bytes}")
}

/// An image's accessible name: its pane's title and its details.
pub(crate) fn image_label(title: &str, details: &str) -> SharedString {
    format!("{title}{ITEMS}{details}").into()
}

/// The title `name` marked as a side where the file does not exist.
pub(crate) fn no_file(name: &str) -> String {
    t!("no-file", name = name)
}

pub(crate) fn role(role: Role) -> Cow<'static, str> {
    let locale = i18n::current();
    match role {
        Role::Left => i18n::format_in(locale, "role-left", &[]),
        Role::Right => i18n::format_in(locale, "role-right", &[]),
        Role::Base => i18n::format_in(locale, "role-base", &[]),
        Role::Side(n) => i18n::format_in(locale, "role-side", &[("number", n.into())]),
        Role::BaseOf(n) => i18n::format_in(locale, "role-base-of", &[("number", n.into())]),
        Role::Result => i18n::format_in(locale, "role-result", &[]),
        Role::Parent => i18n::format_in(locale, "role-parent", &[]),
        Role::Change => i18n::format_in(locale, "role-change", &[]),
        Role::Selected => i18n::format_in(locale, "role-selected", &[]),
    }
}

/// The note on a result placeholder: the base lines the `roles` deleted, or with no roles,
/// that the region picks nothing and drops its longest input's lines.
pub(crate) fn placeholder_label<'a>(
    lines: usize,
    roles: impl IntoIterator<Item = &'a str>,
) -> String {
    let roles = roles.into_iter().collect::<Vec<_>>().join(", ");
    if roles.is_empty() {
        t!("placeholder-nothing", count = lines)
    } else {
        t!("placeholder-deleted", count = lines, roles = &roles)
    }
}

/// The note on the first filler row of a side that deleted `lines` base lines.
pub(crate) fn deleted_label(lines: usize) -> String {
    t!("lines-deleted", count = lines)
}

/// The previous-match button of the input pane titled `title`.
pub(crate) fn previous_match(title: &str) -> String {
    t!("previous-match", title = title)
}

/// The letter of a base on its strip.
pub(crate) fn base_initial() -> SharedString {
    t!("initial-base")
}

/// The button that collapses the pane titled `title` to a strip.
pub(crate) fn collapse_pane(title: &str) -> String {
    t!("collapse-side", title = title)
}

/// The strip of the collapsed pane titled `title`: a click opens it.
pub(crate) fn expand_pane(title: &str) -> String {
    t!("expand-side", title = title)
}

/// The next-match button of the input pane titled `title`.
pub(crate) fn next_match(title: &str) -> String {
    t!("next-match", title = title)
}

/// An input pane's match count: match `n` of `total`.
pub(crate) fn match_count(n: usize, total: usize) -> String {
    t!("match-count", number = n, count = total)
}

/// The go-to-line field's prompt, for a result of `lines` lines.
pub(crate) fn go_to_line_prompt(lines: usize) -> String {
    t!("go-to-line-prompt", last = lines.max(1))
}

/// Go to Line's help while its field names no line: the caret's line, from 1, of `lines`.
pub(crate) fn go_to_line_current(line: usize, lines: usize) -> String {
    t!("go-to-line-current", line = line, last = lines.max(1))
}

/// Go to Line's help while its field names a line: the line Enter goes to, from 1.
pub(crate) fn go_to_line_target(line: usize) -> String {
    t!("go-to-line-target", line = line)
}

pub(crate) fn encoding(encoding: Encoding) -> SharedString {
    match encoding {
        Encoding::Utf8 => "UTF-8".into(),
        Encoding::Utf8Bom => t!("encoding-utf8-bom"),
        Encoding::Utf16Le => "UTF-16 LE".into(),
        Encoding::Utf16LeBom => t!("encoding-utf16le-bom"),
        Encoding::Utf16Be => "UTF-16 BE".into(),
        Encoding::Utf16BeBom => t!("encoding-utf16be-bom"),
        Encoding::Windows1252 => "Windows-1252".into(),
        Encoding::Utf8AsWindows1252 => t!("encoding-utf8-as-windows-1252"),
    }
}

const fn line_ending(ending: LineEnding) -> &'static str {
    match ending {
        LineEnding::Lf => "LF",
        LineEnding::CrLf => "CRLF",
    }
}

/// The status bar's item for how lines compare. Every whitespace mode drops line endings.
pub(crate) fn comparison(mode: Comparison<'_>) -> SharedString {
    match (mode.whitespace, mode.line_endings) {
        (Whitespace::None, LineEndingRule::Compare) => t!("compare-whitespace"),
        (Whitespace::None, LineEndingRule::Ignore) => t!("compare-line-endings"),
        (Whitespace::Trailing, _) => t!("compare-trailing"),
        (Whitespace::Amount, _) => t!("compare-amount"),
        (Whitespace::All, _) => t!("compare-all"),
    }
}

/// The diff window's items for how lines compare: [`comparison`]'s, then `case ignored`,
/// `patterns ignored` and `blank lines ignored` where they apply.
pub(crate) fn diff_comparison(options: &DiffOptions) -> String {
    let mode = options.comparison();
    [
        Some(comparison(mode)),
        (mode.case == CaseRule::Ignore).then(|| t!("case-ignored")),
        (!mode.patterns.is_empty()).then(|| t!("patterns-ignored")),
        (options.blank_lines == BlankLineRule::Ignore).then(|| t!("blank-lines-ignored")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(ITEMS)
}

texts! {
    /// The copy buttons' accessible labels.
    copy_to_right_label = "copy-to-right";
    copy_to_left_label = "copy-to-left";
}

/// The marker after a diff pane's title while it has unsaved edits.
pub(crate) const MODIFIED: &str = " ●";
/// The copy buttons between the diff panes: left into right, and right into left.
pub(crate) const COPY_TO_RIGHT: &str = "→";
pub(crate) const COPY_TO_LEFT: &str = "←";

/// The initial a move pill gives `side`'s pane.
fn side_initial(side: Side) -> SharedString {
    match side {
        Side::Left => t!("initial-left"),
        Side::Right => t!("initial-right"),
    }
}

/// The pill over one end of a moved block in `side`'s pane: the other pane's initial and the
/// 1-based line its end starts on, with an arrow toward that pane.
pub(crate) fn move_pill(side: Side, other_line: usize) -> String {
    let line = other_line + 1;
    let initial = side_initial(side.other());
    match side {
        Side::Left => format!("{initial}{line} →"),
        Side::Right => format!("← {initial}{line}"),
    }
}

/// The pill over one end of a moved block in a merge window's top pane: an arrow toward the
/// other end's row, up or down, then the other end's input initial and 1-based line.
pub(crate) fn merge_move_pill(other: Source, other_line: usize, up: bool) -> String {
    let arrow = if up { "↑" } else { "↓" };
    let initial = match other {
        Source::Base(_) => t!("initial-base"),
        Source::Side(0) => t!("initial-left"),
        Source::Side(_) => t!("initial-right"),
    };
    format!("{arrow} {initial}{}", other_line + 1)
}

/// The accessible label of the pill [`merge_move_pill`] writes.
pub(crate) fn merge_move_pill_label(other: Source, other_line: usize) -> String {
    let line = other_line + 1;
    match other {
        Source::Base(_) => t!("moved-to-base", line = line),
        Source::Side(0) => t!("moved-to-left", line = line),
        Source::Side(_) => t!("moved-to-right", line = line),
    }
}

/// The accessible label of the pill [`move_pill`] writes.
pub(crate) fn move_pill_label(side: Side, other_line: usize) -> String {
    let line = other_line + 1;
    match side.other() {
        Side::Left => t!("moved-to-left", line = line),
        Side::Right => t!("moved-to-right", line = line),
    }
}

/// A diff pane's accessible label: its side and its file.
pub(crate) fn diff_pane_label(left: bool, name: &str) -> String {
    if left { t!("diff-pane-left", name = name) } else { t!("diff-pane-right", name = name) }
}

/// The unified pane's accessible name: both sides' files.
pub(crate) fn unified_pane_label(left: &str, right: &str) -> String {
    t!("diff-pane-unified", left = left, right = right)
}

/// The status bars' first item: the repository the files lie in, by its backend's name
/// (spec §5).
fn repo(kind: Option<RepoKind>) -> SharedString {
    match kind {
        Some(kind) => t!("repo-vcs", vcs = backend::of(kind).name()).into(),
        None => t!("repo-none"),
    }
}

/// The text of a fold row, which stands in for `hidden` unchanged lines.
pub(crate) fn unchanged_lines(hidden: usize) -> String {
    t!("count-unchanged-lines", count = hidden)
}

/// The diff window's status bar text.
pub(crate) fn diff_status(kind: Option<RepoKind>, differences: usize, comparison: &str) -> String {
    [repo(kind).to_string(), t!("count-differences", count = differences), comparison.to_owned()]
        .join(ITEMS)
}

/// The status bar's item after the repository: whose merge, and whether it merges words.
fn mode(status: &Status) -> SharedString {
    let vcs = vcs_name(status.semantics);
    match status.hunk_level {
        HunkLevel::Line => t!("mode", vcs = vcs),
        HunkLevel::Word => t!("mode-word", vcs = vcs),
    }
    .into()
}

/// The VCS names the status bar gives a merge's semantics.
const GIT: &str = "git";
const JJ: &str = "jj";

/// The VCS whose merge `semantics` follows, as the status bar names it.
fn vcs_name(semantics: Semantics) -> &'static str {
    match semantics {
        Semantics::Git => GIT,
        Semantics::Jj => JJ,
    }
}

fn divergence(divergence: Divergence, semantics: Semantics) -> SharedString {
    let vcs = vcs_name(semantics);
    match divergence {
        Divergence::Whitespace => t!("diverge-whitespace-jj"),
        Divergence::SameChangeKept => t!("diverge-same-change-git"),
        Divergence::WordLevel => t!("diverge-word-git"),
        Divergence::Case => t!("diverge-case", vcs = vcs).into(),
        Divergence::Patterns => t!("diverge-patterns", vcs = vcs).into(),
        Divergence::DeepRefine => t!("diverge-deep", vcs = vcs).into(),
        Divergence::SyntaxBoundaries => t!("diverge-syntax", vcs = vcs).into(),
    }
}

texts! {
    /// The status bar's warning, in the conflict tone, that the saved output mixes line
    /// endings.
    mixed_endings = "mixed-endings";
}

/// The tooltip of a lookalike character: its code point and name, and the ASCII it looks
/// like. None for a character that is not a lookalike.
pub(crate) fn lookalike_character(c: char) -> Option<SharedString> {
    let resemblance = merge_core::lookalike::resemblance(c)?;
    let code = format!("U+{:04X}", u32::from(c));
    Some(
        t!(
            "lookalike-character",
            code = code.as_str(),
            name = resemblance.name,
            ascii = resemblance.ascii,
        )
        .into(),
    )
}

/// The status bar's warning that the session keeps no recovery journal, and why.
pub(crate) fn journal_off(off: Off) -> SharedString {
    match off {
        Off::Shared => t!("journal-off-shared"),
        Off::Unlocked => t!("journal-off-unlocked"),
        Off::Kept => t!("journal-off-kept"),
        Off::Full { mib } => {
            // Saturates as the content-limit message does.
            let mib = usize::try_from(mib).unwrap_or(usize::MAX);
            t!("journal-off-full", mib = mib).into()
        }
    }
}

/// The status bar's note after Save Copy As: how many conflicts the copy holds.
pub(crate) fn copy_saved(unresolved: usize) -> String {
    t!("copy-saved", count = unresolved)
}

/// The status bar's note after Save in a selection, which has no conflicts.
pub(crate) fn saved_selection() -> SharedString {
    t!("saved-selection")
}

/// The status bar's note after Save Copy As in a selection.
pub(crate) fn copy_saved_selection() -> SharedString {
    t!("copy-saved-selection")
}

/// The status bar's note after Save: how many conflicts the output holds.
pub(crate) fn saved(unresolved: usize) -> String {
    t!("saved", count = unresolved)
}

/// The note after a save that git's index was left alone for, since the conflict changed
/// outside triad.
pub(crate) fn saved_left_alone(unresolved: usize) -> String {
    format!("{}\n{}", saved(unresolved), t!("index-left-alone"))
}

/// The note after a save into a jj commit that left the working copy stale.
pub(crate) fn saved_stale(unresolved: usize) -> String {
    format!("{}\n{}", saved(unresolved), t!("working-copy-stale"))
}

/// The diff window's banner after the file `name` changed on disk and could not be read,
/// and why.
pub(crate) fn read_failed(name: &str, error: &str) -> SharedString {
    t!("read-failed-banner", name = name, error = error).into()
}

/// The diff window's banner over copies `tool` deletes after the run, which open read-only
/// (spec §7.1).
pub(crate) fn temporary_banner(tool: diff_tool::Tool) -> SharedString {
    let tool = match tool {
        diff_tool::Tool::Jj => "jj diff --tool",
        diff_tool::Tool::Git => "git difftool",
    };
    t!("temporary-copy-banner", tool = tool).into()
}

/// The diff window's banner over the side titled `title`, whose text holds conflict markers.
pub(crate) fn conflict_markers_side(title: &str) -> SharedString {
    t!("conflict-markers-side", title = title).into()
}

/// The banner of the merge window a working-copy file's conflict opens in, from a diff
/// window of `path` (spec §7.5.4).
pub(crate) fn resolve_here(path: &str) -> SharedString {
    t!("resolve-here", path = &*shown_path(path)).into()
}

/// The read-only merge window's banner over the conflict the version titled `title` stores
/// (spec §7.5.4).
pub(crate) fn stored_merge(title: &str) -> SharedString {
    t!("stored-merge", title = title).into()
}

/// The read-only merge window's banner (spec §7.5.4): the conflict in the version titled
/// `conflicted`, as the version titled `resolved` resolved it. With `unmatched`, a conflict
/// shows unresolved, since `resolved` changed the lines beside it.
pub(crate) fn resolved_merge(conflicted: &str, resolved: &str, unmatched: bool) -> SharedString {
    if unmatched {
        t!("resolved-merge-unmatched", conflicted = conflicted, resolved = resolved).into()
    } else {
        t!("resolved-merge", conflicted = conflicted, resolved = resolved).into()
    }
}

texts! {
    /// The diff window's banner over a conflicted working-copy file.
    conflict_markers_file = "conflict-markers-file";
    /// The button beside it, which opens the merge window.
    resolve_conflict = "resolve-conflict";
    /// The button in a merge window's banner that opens the diff it stands in for (spec
    /// §7.5.4).
    show_diff = "show-diff";
    /// The button in a diff's markers banner that brings back the merge window the diff
    /// stands in for (spec §7.5.4).
    show_merge = "show-merge";
    /// The accessible name and tooltip of the icon button on a row of the history window.
    history_compare_current = "history-compare-current";
}

/// Why the file dialog of the platform did not show.
pub(crate) fn file_dialog_failed(error: &str) -> SharedString {
    t!("file-dialog-failed", error = error).into()
}

/// Why the window does not see each change on disk.
pub(crate) fn watch_failed(error: &str) -> SharedString {
    t!("watch-failed", error = error).into()
}

/// Why lines or headings do not show their commits.
pub(crate) fn origins_failed(error: &str) -> SharedString {
    t!("origins-failed", error = error).into()
}

/// Why the search did not run in the top panes.
pub(crate) fn input_search_failed(error: &str) -> SharedString {
    t!("input-search-failed", error = error).into()
}

/// The status bar of the diff window after a save jj did not snapshot, and why.
pub(crate) fn snapshot_failed(error: &str) -> SharedString {
    t!("snapshot-failed-banner", error = error).into()
}

/// The status bar's text (spec §5). A selection compares and merges one way, so it shows
/// neither the rules of a merge nor its conflicts.
pub(crate) fn status(kind: Option<RepoKind>, status: &Status) -> String {
    let encoding = encoding(status.encoding);
    let encoding = if status.encoding_mismatch {
        t!("inputs-differ", encoding = &encoding)
    } else {
        encoding.to_string()
    };
    if let Some(kept) = status.kept {
        let items = [
            repo(kind).to_string(),
            t!("changes-kept", kept = kept, count = status.differences),
            encoding,
            line_ending(status.line_ending).to_owned(),
        ];
        return items
            .into_iter()
            .chain(status.executable.map(|on| executable(on).into()))
            .collect::<Vec<String>>()
            .join(ITEMS);
    }
    let lead = [repo(kind), mode(status)]
        .into_iter()
        .chain(status.divergences().map(|d| divergence(d, status.semantics)))
        .map(SharedString::into);
    let counts = [
        Some(t!("count-differences", count = status.differences)),
        Some(t!("count-conflicts", count = status.conflicts)),
        (status.word_merged > 0).then(|| t!("word-merged", count = status.word_merged)),
        (status.duplicated > 0).then(|| t!("count-duplicated-blocks", count = status.duplicated)),
        Some(t!("unresolved", count = status.unresolved)),
    ]
    .into_iter()
    .flatten();
    let comparison = comparison(Comparison {
        whitespace: status.whitespace,
        line_endings: status.line_endings,
        ..Comparison::default()
    });
    lead.chain(counts)
        .chain([encoding, line_ending(status.line_ending).to_owned(), comparison.into()])
        .collect::<Vec<String>>()
        .join(ITEMS)
}

texts! {
    /// The banner of a selection whose file holds conflict markers.
    selection_markers = "selection-markers";
}

/// Whether a file is executable.
fn executable(on: bool) -> SharedString {
    if on { t!("executable") } else { t!("not-executable") }
}

texts! {
    /// The name of the list of files a change holds (spec §6.1).
    files_list = "files-list";
    keep_all_files = "keep-all-files";
    select_changes_title = "select-title";
}

pub(crate) fn file_summary(heading: Option<&str>, files: usize) -> SharedString {
    let count = t!("count-files", count = files);
    match heading {
        Some(heading) => format!("{heading}{ITEMS}{count}").into(),
        None => count.into(),
    }
}

/// The name of the mark that keeps the file at `path`.
pub(crate) fn keep_file(path: &Path) -> SharedString {
    t!("keep-file", path = &*shown_path(&merge_session::dir_diff::display(path))).into()
}

/// How much of a file's change is kept, in words.
fn kept_state(kept: Kept) -> SharedString {
    match kept {
        Kept::All => t!("file-kept"),
        Kept::Part => t!("file-kept-part"),
        Kept::Nothing => t!("file-dropped"),
    }
}

/// `name` and how much is kept.
pub(crate) fn kept_label(name: &str, kept: Kept) -> SharedString {
    format!("{name}, {}", kept_state(kept)).into()
}

/// The title of the window that chooses among git's changes for `action`.
pub(crate) fn selection_title(action: Action) -> SharedString {
    match action {
        Action::Stage => t!("select-title-stage"),
        Action::Unstage => t!("select-title-unstage"),
        Action::Discard => t!("select-title-discard"),
    }
}

/// What `action` does with the changes kept and dropped.
pub(crate) fn selection_note(action: Action) -> SharedString {
    match action {
        Action::Stage => t!("select-note-stage"),
        Action::Unstage => t!("select-note-unstage"),
        Action::Discard => t!("select-note-discard"),
    }
}

/// Which of git's versions `action` chooses between, before the change and after it.
pub(crate) fn selection_sides(action: Action) -> [SharedString; 2] {
    /// git's own name, the same in every language.
    const HEAD: &str = "HEAD";
    match action {
        Action::Stage | Action::Discard => [t!("side-index"), t!("side-working-tree")],
        Action::Unstage => [HEAD.into(), t!("side-index")],
    }
}

/// The title of the window that chooses among the changes of a commit: those that move to another
/// commit, or those that stay.
pub(crate) fn parts_title(moves: bool) -> SharedString {
    if moves { t!("select-title-move") } else { t!("select-title-restore") }
}

/// What a save does with the changes of the commit `source`.
pub(crate) fn parts_note(source: &str, destination: Option<&str>) -> String {
    match destination {
        Some(to) => t!("select-note-move", source = source, destination = to),
        None => t!("select-note-restore", source = source),
    }
}

/// The name of the content that a commit has from its parents.
pub(crate) fn parent_side() -> SharedString {
    t!("role-parent")
}

/// Why a changed path is not in the list.
pub(crate) fn left_out(left: &Left) -> String {
    let path = shown_path(left.path.as_str());
    let path = merge_core::unusual::escaped(&path);
    match left.why {
        Skipped::Conflict => t!("left-out-conflict", path = &*path),
        Skipped::Submodule => t!("left-out-submodule", path = &*path),
        Skipped::TooLarge => t!("left-out-large", path = &*path),
        Skipped::Link => t!("left-out-link", path = &*path),
        Skipped::Special => t!("left-out-special", path = &*path),
    }
}

/// A row of the list of files a change holds.
pub(crate) fn tree_entry(entry: &edit_tree::Entry, kept: Kept) -> Row {
    let (status, change, shown) = match entry.change() {
        edit_tree::Change::Added => (pick_list::Status::Added, t!("file-added"), Shown::Path),
        edit_tree::Change::Modified => {
            (pick_list::Status::Modified, t!("file-modified"), Shown::Path)
        }
        edit_tree::Change::Deleted => {
            (pick_list::Status::Deleted, t!("file-deleted"), Shown::Deleted)
        }
    };
    let path = shown_path(&merge_session::dir_diff::display(entry.path())).into_owned();
    let label = t!("file-label", path = path.as_str(), change = &change);
    Row {
        status: Some(status),
        label: Some(kept_label(&label, kept)),
        text: path.into(),
        shown,
        ..Row::default()
    }
}

/// The status of a path kept or dropped whole: it has no lines, so no encoding.
pub(crate) fn whole_status(kind: Option<RepoKind>, status: &Status) -> String {
    let kept =
        t!("changes-kept", kept = status.kept.unwrap_or_default(), count = status.differences);
    [repo(kind).to_string(), kept].join(ITEMS)
}

/// A row of the whole-file window: `version`, the path as the side `name` has it.
pub(crate) fn whole_row(name: Cow<'static, str>, version: &edit::Version) -> Row {
    let (text, trail) = match version {
        edit::Version::Absent => (t!("whole-absent"), None),
        edit::Version::Link(target) => {
            (t!("whole-link", target = &*target.to_string_lossy()).into(), None)
        }
        edit::Version::File { content, bytes, executable: on } => {
            let text = match content {
                _ if *bytes == 0 => t!("whole-empty"),
                edit::Content::Text(of) => t!("whole-text", encoding = &encoding(*of)).into(),
                edit::Content::Binary => t!("whole-binary"),
                edit::Content::TooLarge => t!("whole-large"),
            };
            let size = t!("whole-bytes", count = usize::try_from(*bytes).unwrap_or(usize::MAX));
            let trail = [on.then(|| executable(true).to_string()), Some(size)];
            (text, Some(trail.into_iter().flatten().collect::<Vec<String>>().join(ITEMS).into()))
        }
    };
    Row { lead: vec![Part::Plain(i18n::shared(name))], text, trail, ..Row::default() }
}

/// A choice's item in the result pane's right-click menu.
pub(crate) fn choice_label(choice: Choice) -> SharedString {
    match choice {
        Choice::Nothing => t!("choice-none"),
        Choice::Base => t!("choice-base"),
        Choice::Left => t!("choice-left"),
        Choice::Right => t!("choice-right"),
        Choice::LeftThenRight => t!("choice-left-then-right"),
        Choice::RightThenLeft => t!("choice-right-then-left"),
    }
}

/// An item of the result pane's right-click menu.
pub(crate) fn menu_label(action: MenuAction) -> SharedString {
    match action {
        MenuAction::Take(choice) => choice_label(choice),
        MenuAction::SortedUnion => t!("action-sorted-union"),
        MenuAction::CarryEdit { .. } => t!("menu-carry-moved-edit"),
        MenuAction::DropDuplicate { .. } => t!("menu-drop-duplicate"),
    }
}

/// A suggestion's item in the right-click menu, above the choices (spec §4.4).
pub(crate) fn suggested_label(action: MenuAction) -> SharedString {
    match action {
        MenuAction::CarryEdit { from, line } => {
            t!("suggested-carry", from = &choice_label(from), line = line)
        }
        MenuAction::DropDuplicate { line } => t!("suggested-drop", line = line),
        MenuAction::Take(_) | MenuAction::SortedUnion => {
            t!("suggested", action = &menu_label(action))
        }
    }
    .into()
}

/// The editing items after the choices in the right-click menu.
pub(crate) mod edit_menu {
    use gpui_kit::SharedString;

    use crate::i18n::t;

    texts! {
        cut = "edit-cut";
        copy = "edit-copy";
        paste = "edit-paste";
        select_all = "edit-select-all";
    }
}

#[cfg(test)]
mod tests {
    use merge_session::jj_native::Origin;

    use std::time::Duration;

    use super::*;

    /// The message ids this file names outside its tests: in `t!`, `texts!`, `format_in` (after
    /// its `locale`) and the match arms that pick an id.
    fn named_ids() -> std::collections::BTreeSet<&'static str> {
        const FILE: &str = include_str!("strings.rs");
        const OPENERS: [&str; 4] = ["t!(", "locale,", " = ", "=> "];
        const ERRORS: &str = include_str!("error_text.rs");
        let source = &FILE[..FILE.find("#[cfg(test)]").expect("a test module")];
        let mut ids = std::collections::BTreeSet::new();
        for opener in OPENERS {
            for (start, _) in source.match_indices(opener) {
                let Some(rest) = source[start + opener.len()..].trim_start().strip_prefix('"')
                else {
                    continue;
                };
                let id = &rest[..rest.find('"').expect("a closing quote")];
                let is_id = !id.is_empty()
                    && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
                // A `texts!` entry is `name = "id";` on its own line; a constant is not one.
                let line = &source[source[..start].rfind('\n').map_or(0, |end| end + 1)..start];
                let in_texts = opener != " = "
                    || (rest[id.len()..].starts_with("\";")
                        && line.trim_start().chars().all(|c| c.is_ascii_lowercase() || c == '_'));
                if is_id && in_texts {
                    ids.insert(id);
                }
            }
        }
        let errors = ERRORS.find("#[cfg(test)]").map_or(ERRORS, |end| &ERRORS[..end]);
        for (start, _) in errors.match_indices("\"err-") {
            let rest = &errors[start + 1..];
            ids.insert(&rest[..rest.find('"').expect("a closing quote")]);
        }
        ids
    }

    #[test]
    fn every_message_this_file_names_is_in_the_english_catalogue_and_none_is_unused() {
        const ENGLISH: &str = include_str!("../locales/en.ftl");
        let english: std::collections::BTreeSet<&str> = ENGLISH
            .lines()
            .filter(|line| line.starts_with(|c: char| c.is_ascii_lowercase()))
            .filter_map(|line| line.split_once(" =").map(|(id, _)| id))
            .collect();
        assert!(english.len() > 200, "{}", english.len());
        let named = named_ids();
        assert_eq!(
            named.difference(&english).collect::<Vec<_>>(),
            Vec::<&&str>::new(),
            "unknown ids"
        );
        assert_eq!(
            english.difference(&named).collect::<Vec<_>>(),
            Vec::<&&str>::new(),
            "unused ids"
        );
    }

    #[test]
    fn a_time_shows_its_age_until_a_month_and_then_its_date() {
        // 2001-02-03T04:05:06Z
        const THEN: u64 = 981_173_106;
        let time = vcs::Timestamp { seconds: 981_173_106, offset_seconds: 0 };
        let after = |seconds: u64| age(time, UNIX_EPOCH + Duration::from_secs(THEN + seconds));
        for (seconds, shown) in [
            (0, "just now"),
            (59, "just now"),
            (60, "1 minute ago"),
            (3_599, "59 minutes ago"),
            (3_600, "1 hour ago"),
            (86_399, "23 hours ago"),
            (86_400, "1 day ago"),
            (2_591_999, "29 days ago"),
            (2_592_000, "2001-02-03"),
        ] {
            assert_eq!(after(seconds), shown, "{seconds} s");
        }
        // The clock of another computer can be ahead.
        assert_eq!(age(time, UNIX_EPOCH + Duration::from_secs(THEN - 500)), "just now");
    }

    #[test]
    fn the_copies_agree_in_both_or_in_all() {
        let texts = [2, 3].map(|copies| converge_same(copies).text().clone());
        assert_eq!(texts, ["same in both copies", "same in all copies"]);
    }

    #[test]
    fn a_choice_tells_what_it_takes_over_the_value() {
        assert_eq!(
            take_tip(2, ConvergeValue::Description, "Retry"),
            "Takes only the description from /2. The files stay the same.\n\nRetry"
        );
        assert_eq!(
            take_tip(0, ConvergeValue::Author, "Sam"),
            "Takes only the author from /0. The files stay the same.\n\nSam"
        );
        assert_eq!(
            take_tip(1, ConvergeValue::Parents, "d28ebf4a Base"),
            "Puts the merged commit on top of the parents of /1. This can change the files.\n\n\
             d28ebf4a Base"
        );
    }

    #[test]
    fn the_status_line_asks_for_each_open_value() {
        use ConvergeValue::{Author, Description, Parents};
        let ask = |values: &[ConvergeValue]| converge_choose_values(values);
        assert_eq!(ask(&[]), None);
        assert_eq!(ask(&[Author]).as_deref(), Some("Choose the author"));
        assert_eq!(
            ask(&[Parents, Description, Author]).as_deref(),
            Some("Choose the parents, the description and the author")
        );
    }

    #[test]
    fn a_merge_move_pill_points_up_or_down_at_the_other_ends_line() {
        assert_eq!(merge_move_pill(Source::Base(0), 0, true), "↑ B1");
        assert_eq!(merge_move_pill(Source::Side(0), 39, false), "↓ L40");
        assert_eq!(merge_move_pill(Source::Side(1), 4, true), "↑ R5");
        assert_eq!(
            merge_move_pill_label(Source::Base(0), 11),
            "Moved block: go to its other end, base line 12"
        );
        assert_eq!(
            merge_move_pill_label(Source::Side(0), 39),
            "Moved block: go to its other end, left line 40"
        );
        assert_eq!(
            merge_move_pill_label(Source::Side(1), 0),
            "Moved block: go to its other end, right line 1"
        );
    }

    #[test]
    fn a_move_pill_names_the_other_panes_line_and_points_at_it() {
        assert_eq!(move_pill(Side::Left, 114), "R115 →");
        assert_eq!(move_pill(Side::Right, 36), "← L37");
        assert_eq!(move_pill(Side::Left, 0), "R1 →");
        assert_eq!(
            move_pill_label(Side::Left, 114),
            "Moved block: go to its other end, right line 115"
        );
        assert_eq!(
            move_pill_label(Side::Right, 36),
            "Moved block: go to its other end, left line 37"
        );
    }
    use merge_core::merge3::{Refine, SameChange};
    use merge_core::pattern::Patterns;

    /// The IDs, in full, of [`change`] `id`.
    fn full(id: &str) -> FullId {
        FullId::Revision {
            change: Some(format!("{id}zzzz").into()),
            commit: format!("c-{id}0000").into(),
        }
    }

    /// The chip of [`change`] `id`, with no prefix to highlight.
    fn chip(id: &str) -> ShortId {
        ShortId { text: id.to_owned().into(), unique: None, full: Some(full(id)) }
    }

    fn change(id: &str, summary: Option<&str>) -> ChangeInfo {
        ChangeInfo {
            commit: format!("c-{id}"),
            change_id: Some(id.to_owned()),
            full: vcs::FullIds { commit: format!("c-{id}0000"), change: Some(format!("{id}zzzz")) },
            summary: summary.map(str::to_owned),
            unique: vcs::UniquePrefixes::default(),
        }
    }

    fn destination(id: &str, summary: Option<&str>) -> Destination {
        Destination {
            id: vcs::CommitId::new(format!("c-{id}")),
            change: change(id, summary),
            divergence: None,
        }
    }

    fn hunk(number: usize, goes: Goes) -> AbsorbHunk {
        AbsorbHunk {
            number,
            path: "a.txt".into(),
            kind: ChangeKind::Hunk,
            left: Some(2..3),
            right: Some(2..4),
            goes,
            before: b"c\n".to_vec(),
            after: b"C\nD\n".to_vec(),
            lines: Vec::new(),
            fits: None,
        }
    }

    #[test]
    fn a_hunk_sent_to_a_new_commit_names_the_commit() {
        let listed = hunk(2, Goes::Stays(Stay::NoCommit));
        let row = absorb_hunk(&listed, Some(AbsorbTo::New(1)), "@");
        assert_eq!(row.label(), "2 a.txt → New commit 1");
        assert_eq!(row.goes, []);
        assert_eq!(absorb_dot(2, Some(AbsorbTo::New(1)), "@"), "Hunk 2 goes into new commit 1");
        assert_eq!(absorb_send_to_new(2), "Send to new commit 2");
        assert_eq!(absorb_new_commit(3, 1, 0).label(), "3 New commit 1 · 0 hunks");
        assert_eq!(absorb_new_commit(10, 8, 2).label(), "New commit 8 · 2 hunks");
        assert_eq!(absorb_blocked(1, SplitBlock::NoChange), "New commit 1 has no change");
        assert_eq!(absorb_blocked(2, SplitBlock::NoDescription), "New commit 2 has no description");
    }

    #[test]
    fn a_hunk_names_where_it_goes_or_why_it_stays() {
        let kept = hunk(1, Goes::Stays(Stay::WouldConflict(change("mmmm", None))));
        assert_eq!(
            absorb_hunk(&kept, None, "@"),
            Row {
                lead: vec![Part::Plain("1".into())],
                text: "a.txt".into(),
                shown: Shown::Path,
                trail: Some("Stays in @: it would conflict in mmmm".into()),
                ..Row::default()
            }
        );
        let stays = |stay, source| absorb_hunk(&hunk(3, Goes::Stays(stay)), None, source).label();
        assert_eq!(
            stays(Stay::NoCommit, "@"),
            "3 a.txt Stays in @: no single commit wrote its lines"
        );
        assert_eq!(
            stays(Stay::WholePath, "qqqq"),
            "3 a.txt Stays in qqqq: a whole file goes only where you send it"
        );
        let target = destination("kkkk", None);
        assert_eq!(
            absorb_hunk(&kept, Some(AbsorbTo::Commit(&target)), "@").label(),
            "1 a.txt → kkkk"
        );
        let goes = absorb_hunk(&kept, Some(AbsorbTo::Commit(&target)), "@").goes;
        assert_eq!(goes, [Part::Id(IdKind::Change, chip("kkkk"))]);
        // Two commits share the change's ID, so the row names this one too. Each ID carries
        // its own unique prefix.
        let mut copy = Destination { divergence: Some(vcs::Divergence::Copy(1)), ..target.clone() };
        copy.change.unique = vcs::UniquePrefixes { change: Some(1), commit: Some(3) };
        let goes = absorb_hunk(&kept, Some(AbsorbTo::Commit(&copy)), "@").goes;
        let ids = [(IdKind::Change, "kkkk", 1), (IdKind::Commit, "c-kkkk", 3)];
        let part = |(kind, id, len): (_, &'static str, _)| {
            let full =
                FullId::Revision { change: Some("kkkkzzzz/1".into()), commit: "c-kkkk0000".into() };
            Part::Id(kind, ShortId { text: id.into(), unique: Some(len), full: Some(full) })
        };
        assert_eq!(goes, ids.map(part));
        // A hunk the listing moved, kept in the working copy by a choice in the window.
        let moved = hunk(2, Goes::Into(target.change.clone()));
        assert_eq!(absorb_hunk(&moved, None, "@").label(), "2 a.txt Stays in @");
    }

    #[test]
    fn a_choice_counts_the_hunks_going_there() {
        let target = destination("kkkk", Some("fix the parser"));
        assert_eq!(absorb_destination(&target, 1, 0).label(), "1 kkkk fix the parser · 0 hunks");
        assert_eq!(absorb_destination(&target, 9, 1).label(), "9 kkkk fix the parser · 1 hunk");
        // Past 9, no digit key reaches the commit: the row shows none.
        assert_eq!(absorb_destination(&destination("mmmm", None), 10, 2).label(), "mmmm · 2 hunks");
        let copy = Destination { divergence: Some(vcs::Divergence::Copy(1)), ..target.clone() };
        assert_eq!(
            absorb_destination(&copy, 2, 0).label(),
            "2 kkkk c-kkkk fix the parser · 0 hunks"
        );
        assert_eq!(
            absorb_destination(&target, 1, 1),
            Row {
                lead: vec![Part::Plain("1".into()), Part::Id(IdKind::Change, chip("kkkk"))],
                text: "fix the parser".into(),
                trail: Some("· 1 hunk".into()),
                ..Row::default()
            }
        );
        assert_eq!(absorb_skipped("b.bin", "not a file"), "Skipped b.bin: not a file");
    }

    #[test]
    fn a_hunk_s_dot_and_menu_name_the_commit_by_its_ids() {
        let target = destination("kkkk", Some("fix the parser"));
        assert_eq!(absorb_send_to(&target), "Send to kkkk");
        assert_eq!(absorb_dot(3, Some(AbsorbTo::Commit(&target)), "@"), "Hunk 3 goes into kkkk");
        assert_eq!(absorb_dot(3, None, "@"), "Hunk 3 stays in @");
        // From a commit other than @, a hunk stays in that commit.
        assert_eq!(absorb_dot(3, None, "mmmm"), "Hunk 3 stays in mmmm");
        // Two commits share the change's ID, so the names carry the commit's ID too.
        let copy = Destination { divergence: Some(vcs::Divergence::Copy(1)), ..target };
        assert_eq!(absorb_send_to(&copy), "Send to kkkk c-kkkk");
        let named = absorb_dot(1, Some(AbsorbTo::Commit(&copy)), "@");
        assert_eq!(named, "Hunk 1 goes into kkkk c-kkkk");
    }

    #[test]
    fn the_working_copy_as_a_choice_is_named_as_the_stack_window_names_it() {
        let at = change("wnvv", Some("fix typos"));
        assert_eq!(
            absorb_keep(&at, None, 0, true).label(),
            "working copy wnvv fix typos · 0 hunks"
        );
        // A source other than @ has no mark of the working copy.
        let other = absorb_keep(&at, None, 0, false);
        assert_eq!(other.label(), "wnvv fix typos · 0 hunks");
        assert_eq!(other.mark, None);
        let row = absorb_keep(&change("wnvv", None), None, 3, true);
        assert_eq!(row.label(), "working copy wnvv (no description set) · 3 hunks");
        assert_eq!(row.mark.as_deref(), Some("@"));
        assert_eq!(row.lead, [Part::Id(IdKind::Change, chip("wnvv"))]);
        assert!(row.placeholder);
    }

    #[test]
    fn the_apply_note_counts_moved_hunks_and_distinct_commits() {
        let absorbed = |hunks| Absorbed {
            operation: String::new(),
            listing: String::new(),
            messages: Vec::new(),
            at: vcs::CommitId::new(String::new()),
            hunks,
            destinations: Vec::new(),
            skipped: Vec::new(),
            commits: Vec::new(),
            working_copy: true,
            divergence: None,
            parents: Vec::new(),
            has_children: false,
            rewrite: Rewrite {
                target: change("kkkk", None),
                written: true,
                resolved: true,
                sides: None,
                rewritten: Vec::new(),
                latest: None,
                stale: false,
                operation: String::new(),
            },
            relist: None,
        };
        let note = |hunks| absorb_note(&absorbed(hunks));
        assert_eq!(
            note(vec![
                hunk(1, Goes::Into(change("kkkk", None))),
                hunk(2, Goes::Stays(Stay::NoCommit)),
                hunk(3, Goes::Into(change("kkkk", None)))
            ]),
            "Absorbed 2 hunks into 1 commit\n1 hunk stays in @"
        );
        assert_eq!(
            note(vec![hunk(1, Goes::Into(change("kkkk", None)))]),
            "Absorbed 1 hunk into 1 commit"
        );
        let mut with_new = absorbed(vec![
            hunk(1, Goes::Into(change("kkkk", None))),
            hunk(2, Goes::New(1)),
            hunk(3, Goes::New(2)),
            hunk(4, Goes::Stays(Stay::NoCommit)),
        ]);
        with_new.commits = vec![change("nnnn", Some("one")), change("pppp", Some("two"))];
        assert_eq!(
            absorb_note(&with_new),
            "Absorbed 1 hunk into 1 commit\n1 hunk stays in @\nMoved 2 changes into 2 new commits"
        );
        assert_eq!(
            note(vec![
                hunk(1, Goes::Into(change("kkkk", None))),
                hunk(2, Goes::Into(change("mmmm", None)))
            ]),
            "Absorbed 2 hunks into 2 commits"
        );
        assert_eq!(
            note(vec![
                hunk(1, Goes::Into(change("kkkk", None))),
                hunk(2, Goes::Stays(Stay::NoCommit)),
                hunk(3, Goes::Stays(Stay::Kept))
            ]),
            "Absorbed 1 hunk into 1 commit\n2 hunks stay in @"
        );
    }

    #[test]
    fn the_window_note_of_new_conflicts_names_their_commits_in_one_line() {
        let effect = |id: &str, before: &[&str], after: &[&str]| CommitEffect {
            now: None,
            change: change(id, None),
            before: before.iter().map(Into::into).collect(),
            after: after.iter().map(Into::into).collect(),
        };
        let rewritten = vec![
            effect("kkkk", &[], &["a.txt", "c.txt"]),
            effect("mmmm", &["b.txt"], &["b.txt"]),
            effect("pppp", &["d.txt"], &["a.txt"]),
        ];
        let short = "New conflict in kkkk, pppp: undo, or run triad-merge stack";
        assert_eq!(new_conflict_note(&rewritten, false).as_deref(), Some(short));
        assert_eq!(
            new_conflict_note(&rewritten, true),
            Some(format!("{short}\nThe working copy is stale: run jj workspace update-stale"))
        );
        // Past two commits, the note names the first two, so the action stays on its line.
        let many: Vec<CommitEffect> =
            ["kkkk", "mmmm", "pppp"].map(|id| effect(id, &[], &["a.txt"])).into();
        assert_eq!(
            new_conflict_note(&many, false).as_deref(),
            Some("New conflict in kkkk, mmmm, …: undo, or run triad-merge stack")
        );
        // A conflict that goes, or stays as it was, is no new conflict.
        assert_eq!(new_conflict_note(&rewritten[1..2], true), None);
        assert_eq!(new_conflict_note(&[effect("pppp", &["d.txt"], &[])], false), None);
    }

    #[test]
    fn the_apply_note_lists_each_commit_whose_conflicts_changed() {
        let effect = |id: &str, before: &[&str], after: &[&str]| CommitEffect {
            now: None,
            change: change(id, None),
            before: before.iter().map(Into::into).collect(),
            after: after.iter().map(Into::into).collect(),
        };
        let absorbed = Absorbed {
            operation: String::new(),
            listing: String::new(),
            messages: Vec::new(),
            at: vcs::CommitId::new(String::new()),
            hunks: vec![hunk(1, Goes::Into(change("kkkk", None)))],
            destinations: Vec::new(),
            skipped: Vec::new(),
            commits: Vec::new(),
            working_copy: true,
            divergence: None,
            parents: Vec::new(),
            has_children: false,
            rewrite: Rewrite {
                target: change("wwww", None),
                written: true,
                resolved: true,
                sides: None,
                rewritten: vec![
                    effect("kkkk", &[], &["a.txt", "c.txt"]),
                    effect("mmmm", &["b.txt"], &["b.txt"]),
                    effect("pppp", &["b.txt", "d.txt"], &["a.txt", "b.txt"]),
                ],
                latest: None,
                stale: false,
                operation: String::new(),
            },
            relist: None,
        };
        assert_eq!(
            absorb_note(&absorbed),
            "Absorbed 1 hunk into 1 commit\n\
             kkkk now has a conflict in a.txt, c.txt\n\
             pppp now has a conflict in a.txt\n\
             pppp no longer has a conflict in d.txt\n\
             Resolve with triad-merge stack, or undo the absorb with jj undo"
        );
        let solved = Absorbed {
            rewrite: Rewrite {
                rewritten: vec![effect("kkkk", &["a.txt"], &[])],
                ..absorbed.rewrite.clone()
            },
            ..absorbed
        };
        assert_eq!(
            absorb_note(&solved),
            "Absorbed 1 hunk into 1 commit\nkkkk no longer has a conflict in a.txt"
        );
    }

    #[test]
    fn the_apply_note_says_how_to_update_a_stale_working_copy() {
        let absorbed = Absorbed {
            operation: String::new(),
            listing: String::new(),
            messages: Vec::new(),
            at: vcs::CommitId::new(String::new()),
            hunks: vec![hunk(1, Goes::Into(change("kkkk", None)))],
            destinations: Vec::new(),
            skipped: Vec::new(),
            commits: Vec::new(),
            working_copy: true,
            divergence: None,
            parents: Vec::new(),
            has_children: false,
            rewrite: Rewrite {
                target: change("wwww", None),
                written: true,
                resolved: true,
                sides: None,
                rewritten: Vec::new(),
                latest: None,
                stale: true,
                operation: String::new(),
            },
            relist: None,
        };
        assert_eq!(
            absorb_note(&absorbed),
            "Absorbed 1 hunk into 1 commit\n\
             The working copy is stale: run jj workspace update-stale"
        );
    }

    /// 2026-11-13T09:00:00Z, recorded at UTC+01:00.
    const OPERATION_TIME: vcs::Timestamp =
        vcs::Timestamp { seconds: 1_794_560_400, offset_seconds: 3600 };

    fn version(state: VersionState) -> FileVersion {
        FileVersion {
            operation: "0123456789abcdef0123".to_owned(),
            time: OPERATION_TIME,
            description: "snapshot working copy".to_owned(),
            commit: vcs::CommitId::new("cccc".to_owned()),
            state,
            previous: None,
        }
    }

    #[test]
    fn a_version_reads_as_history_lists_it() {
        let line = |state| history_version(&version(state)).label();
        assert_eq!(line(VersionState::File), "01234567 2026-11-13 09:00:00 snapshot working copy");
        assert_eq!(
            line(VersionState::Absent),
            "01234567 2026-11-13 09:00:00 snapshot working copy (absent)"
        );
        assert_eq!(
            line(VersionState::Conflict),
            "01234567 2026-11-13 09:00:00 snapshot working copy (conflict)"
        );
        assert_eq!(
            line(VersionState::Other),
            "01234567 2026-11-13 09:00:00 snapshot working copy (other)"
        );
        assert_eq!(
            history_version(&version(VersionState::Absent)),
            Row {
                lead: vec![
                    Part::Operation(ShortId {
                        text: "01234567".into(),
                        unique: None,
                        full: Some(FullId::Operation("0123456789abcdef0123".into())),
                    }),
                    Part::Plain("2026-11-13 09:00:00".into())
                ],
                text: "snapshot working copy".into(),
                trail: Some("(absent)".into()),
                ..Row::default()
            }
        );
        assert_eq!(history_title("src/a.txt"), native("History of “src/a.txt”"));
    }

    #[test]
    fn evolog_rows_and_titles_read_as_the_spec_gives_them() {
        use merge_session::jj_native::VersionOperation;
        let version = |operation: Option<VersionOperation>, conflicted| ChangeVersion {
            commit: vcs::CommitId::new("0123456789abcdef".to_owned()),
            unique: 3,
            operation,
            conflicted,
        };
        let commit = ShortId {
            text: "01234567".into(),
            unique: Some(3),
            full: Some(FullId::Revision { change: None, commit: "0123456789abcdef".into() }),
        };
        let op = VersionOperation {
            id: "fedcba".to_owned(),
            time: OPERATION_TIME,
            description: "rebase commit".to_owned(),
        };
        let other = Standing::Other;
        assert_eq!(
            evolog_version(&version(Some(op.clone()), true), other),
            Row {
                lead: vec![
                    Part::Id(IdKind::Commit, commit.clone()),
                    Part::Plain("2026-11-13 09:00:00".into())
                ],
                text: "rebase commit".into(),
                trail: Some("(conflict)".into()),
                ..Row::default()
            }
        );
        assert_eq!(
            evolog_version(&version(None, false), other),
            Row {
                lead: vec![Part::Id(IdKind::Commit, commit.clone())],
                text: "-".into(),
                ..Row::default()
            }
        );
        let at = evolog_version(
            &version(Some(op.clone()), false),
            Standing::Current { working_copy: true },
        );
        assert_eq!((at.mark.as_deref(), at.quiet), (Some("@"), false));
        assert_eq!(at.label().as_ref(), "working copy 01234567 2026-11-13 09:00:00 rebase commit");
        let current =
            evolog_version(&version(None, false), Standing::Current { working_copy: false });
        assert_eq!(current.mark.as_deref(), Some("current"));
        assert_eq!(current.label().as_ref(), "current 01234567 -");
        let same = evolog_version(&version(Some(op.clone()), false), Standing::Unchanged);
        assert_eq!(
            (same.trail.as_deref(), same.quiet, same.mark),
            (Some("(no changes)"), true, None)
        );
        let same = evolog_version(&version(Some(op), true), Standing::Unchanged);
        assert_eq!(same.trail.as_deref(), Some("(conflict, no changes)"));
        assert_eq!(evolog_title("kxqpzmvw"), "Versions of kxqpzmvw");
        assert_eq!(interdiff_title("kxqpzmvw", "01234567"), "kxqpzmvw since 01234567");
        assert_eq!(interdiff_summary(1, "01234567"), "1 file since 01234567");
        assert_eq!(interdiff_side("kxqpzmvw", "01234567", true), "kxqpzmvw at 01234567, rebased");
        assert_eq!(interdiff_side("kxqpzmvw", "01234567", false), "kxqpzmvw at 01234567");
    }

    #[test]
    fn the_build_line_names_the_commit_and_the_jj_change() {
        assert_eq!(
            build(Some("1a2b3c4d"), Some("kxqpzmvw"), Profile::Release).as_deref(),
            Some("Commit 1a2b3c4d, change kxqpzmvw")
        );
    }

    #[test]
    fn a_git_build_names_only_the_commit() {
        assert_eq!(
            build(Some("1a2b3c4d-dirty"), None, Profile::Release).as_deref(),
            Some("Commit 1a2b3c4d-dirty")
        );
        assert_eq!(
            build(Some("1a2b3c4d"), Some(""), Profile::Release).as_deref(),
            Some("Commit 1a2b3c4d")
        );
    }

    #[test]
    fn a_build_without_a_commit_has_no_build_line() {
        assert_eq!(build(None, None, Profile::Release), None);
        assert_eq!(build(Some(""), None, Profile::Release), None);
        assert_eq!(build(None, Some("kxqpzmvw"), Profile::Release), None);
    }

    #[test]
    fn a_debug_build_without_a_commit_shows_the_null_ids() {
        let placeholder = Some("Commit 00000000, change zzzzzzzz");
        assert_eq!(build(None, None, Profile::Debug).as_deref(), placeholder);
        assert_eq!(build(Some(""), Some(""), Profile::Debug).as_deref(), placeholder);
        assert_eq!(build(None, Some("kxqpzmvw"), Profile::Debug).as_deref(), placeholder);
    }

    #[test]
    fn a_debug_build_given_a_commit_shows_it() {
        assert_eq!(
            build(Some("1a2b3c4d"), Some("kxqpzmvw"), Profile::Debug).as_deref(),
            Some("Commit 1a2b3c4d, change kxqpzmvw")
        );
        assert_eq!(
            build(Some("1a2b3c4d"), None, Profile::Debug).as_deref(),
            Some("Commit 1a2b3c4d")
        );
    }

    #[test]
    fn the_repository_leads_the_merge_status() {
        let jj = Status { semantics: Semantics::Jj, ..with(1, 0, 0) };
        assert_eq!(
            status(Some(RepoKind::Jj), &jj),
            "jj repo · jj merge · 1 difference · 0 conflicts · 0 unresolved · UTF-8 · LF · \
             whitespace significant"
        );
        assert!(
            status(Some(RepoKind::Git), &with(1, 0, 0)).starts_with("git repo · git merge · "),
            "{}",
            status(Some(RepoKind::Git), &with(1, 0, 0))
        );
        assert!(
            status(None, &with(1, 0, 0)).starts_with("no repo · git merge · "),
            "{}",
            status(None, &with(1, 0, 0))
        );
    }

    #[test]
    fn the_repository_and_the_semantics_show_apart() {
        assert!(
            status(Some(RepoKind::Git), &Status { semantics: Semantics::Jj, ..with(1, 0, 0) })
                .starts_with("git repo · jj merge · "),
            "an explicit jj merge in a git repository shows both"
        );
    }

    #[test]
    fn the_repository_leads_the_diff_status() {
        assert_eq!(
            diff_status(Some(RepoKind::Jj), 1, "whitespace significant"),
            "jj repo · 1 difference · whitespace significant"
        );
        assert_eq!(
            diff_status(Some(RepoKind::Git), 2, "whitespace significant"),
            "git repo · 2 differences · whitespace significant"
        );
        assert_eq!(
            diff_status(None, 0, "all whitespace ignored"),
            "no repo · 0 differences · all whitespace ignored"
        );
    }

    #[test]
    fn ignored_line_endings_show_unless_a_whitespace_mode_drops_them_anyway() {
        let by = |whitespace, line_endings| {
            comparison(Comparison { whitespace, line_endings, ..Comparison::default() })
        };
        assert_eq!(by(Whitespace::None, LineEndingRule::Compare), "whitespace significant");
        assert_eq!(by(Whitespace::None, LineEndingRule::Ignore), "line endings ignored");
        assert_eq!(by(Whitespace::Trailing, LineEndingRule::Ignore), "trailing whitespace ignored");
    }

    #[test]
    fn the_diff_status_adds_an_item_when_case_is_ignored() {
        let ignoring = DiffOptions { case: CaseRule::Ignore, ..DiffOptions::default() };
        assert_eq!(diff_comparison(&ignoring), "whitespace significant · case ignored");
        let spaces = DiffOptions { whitespace: Whitespace::All, ..ignoring };
        assert_eq!(diff_comparison(&spaces), "all whitespace ignored · case ignored");
        assert_eq!(diff_comparison(&DiffOptions::default()), "whitespace significant");
    }

    #[test]
    fn the_diff_status_adds_an_item_when_patterns_are_in_force() {
        let digits = Patterns::new([r"\d"]).expect("valid");
        let cutting = DiffOptions { patterns: digits, ..DiffOptions::default() };
        assert_eq!(diff_comparison(&cutting), "whitespace significant · patterns ignored");
        let both = DiffOptions { case: CaseRule::Ignore, ..cutting };
        assert_eq!(
            diff_comparison(&both),
            "whitespace significant · case ignored · patterns ignored"
        );
    }

    #[test]
    fn the_diff_status_adds_an_item_when_blank_lines_are_ignored() {
        let blank = DiffOptions { blank_lines: BlankLineRule::Ignore, ..DiffOptions::default() };
        assert_eq!(diff_comparison(&blank), "whitespace significant · blank lines ignored");
        let every = DiffOptions {
            case: CaseRule::Ignore,
            patterns: Patterns::new([r"\d"]).expect("valid"),
            whitespace: Whitespace::Trailing,
            ..blank
        };
        assert_eq!(
            diff_comparison(&every),
            "trailing whitespace ignored · case ignored · patterns ignored · blank lines ignored"
        );
    }

    #[test]
    fn ignore_patterns_show_as_a_divergence_under_either_semantics() {
        let git = Status { patterns: 1, ..with(1, 0, 0) };
        assert!(
            status(None, &git).starts_with(
                "no repo · git merge · patterns ignored, unlike git · 1 difference · "
            ),
            "{}",
            status(None, &git)
        );
        let jj = Status { semantics: Semantics::Jj, ..git };
        assert!(
            status(None, &jj)
                .starts_with("no repo · jj merge · patterns ignored, unlike jj · 1 difference · "),
            "{}",
            status(None, &jj)
        );
    }

    #[test]
    fn ignored_case_shows_as_a_divergence_under_either_semantics() {
        let git = Status { case: CaseRule::Ignore, ..with(1, 0, 0) };
        assert!(
            status(None, &git)
                .starts_with("no repo · git merge · case ignored, unlike git · 1 difference · "),
            "{}",
            status(None, &git)
        );
        let jj = Status { semantics: Semantics::Jj, ..git };
        assert!(
            status(None, &jj)
                .starts_with("no repo · jj merge · case ignored, unlike jj · 1 difference · "),
            "{}",
            status(None, &jj)
        );
    }

    fn with(differences: usize, conflicts: usize, unresolved: usize) -> Status {
        Status {
            differences,
            conflicts,
            unresolved,
            kept: None,
            executable: None,
            encoding: Encoding::Utf8,
            encoding_mismatch: false,
            line_ending: LineEnding::Lf,
            mixed_endings: false,
            whitespace: Whitespace::None,
            line_endings: LineEndingRule::Compare,
            case: CaseRule::Compare,
            patterns: 0,
            word_merged: 0,
            duplicated: 0,
            semantics: Semantics::Git,
            same_change: SameChange::Accept,
            hunk_level: HunkLevel::Line,
            refine: Refine::Ends,
            syntax_boundaries: false,
        }
    }

    #[test]
    fn syntax_boundaries_name_the_vcs_they_diverge_from() {
        let bounded = |semantics| Status {
            semantics,
            hunk_level: HunkLevel::Word,
            syntax_boundaries: true,
            ..with(1, 1, 1)
        };
        assert!(
            status(None, &bounded(Semantics::Jj))
                .starts_with("no repo · jj merge by word · syntax boundaries kept, unlike jj · "),
            "{}",
            status(None, &bounded(Semantics::Jj))
        );
        assert!(
            status(None, &bounded(Semantics::Git)).starts_with(
                "no repo · git merge by word · words merged, unlike git · \
                 syntax boundaries kept, unlike git · "
            ),
            "{}",
            status(None, &bounded(Semantics::Git))
        );
    }

    #[test]
    fn deep_refinement_names_the_vcs_it_diverges_from() {
        let deep = |semantics| Status { semantics, refine: Refine::Deep, ..with(1, 1, 1) };
        assert_eq!(
            status(None, &deep(Semantics::Git)),
            "no repo · git merge · conflicts split inside, unlike git · 1 difference · 1 conflict · \
             1 unresolved · UTF-8 · LF · whitespace significant"
        );
        assert!(
            status(None, &deep(Semantics::Jj))
                .starts_with("no repo · jj merge · conflicts split inside, unlike jj · "),
            "{}",
            status(None, &deep(Semantics::Jj))
        );
    }

    #[test]
    fn word_merged_regions_show_only_when_there_are_some() {
        let one = Status { word_merged: 1, ..with(2, 1, 1) };
        assert_eq!(
            status(None, &one),
            "no repo · git merge · 2 differences · 1 conflict · 1 word-merged · 1 unresolved · UTF-8 · LF · \
             whitespace significant"
        );
        let three = Status { word_merged: 3, ..with(3, 0, 0) };
        assert!(status(None, &three).contains(" · 3 word-merged · "), "{}", status(None, &three));
    }

    #[test]
    fn a_lookalike_tooltip_names_the_character_and_the_ascii_it_looks_like() {
        assert_eq!(
            lookalike_character('\u{0430}').as_deref(),
            Some("U+0430 CYRILLIC SMALL LETTER A, not ASCII a")
        );
        assert_eq!(
            lookalike_character('\u{FF58}').as_deref(),
            Some("U+FF58 FULLWIDTH LATIN SMALL LETTER X, not ASCII x")
        );
        assert_eq!(lookalike_character('a'), None);
        assert_eq!(lookalike_character('\u{043F}'), None);
    }

    #[test]
    fn duplicated_blocks_show_only_when_there_are_some() {
        let one = Status { duplicated: 1, ..with(3, 0, 0) };
        assert_eq!(
            status(None, &one),
            "no repo · git merge · 3 differences · 0 conflicts · 1 duplicated block · 0 unresolved · \
             UTF-8 · LF · whitespace significant"
        );
        let two = Status { duplicated: 2, word_merged: 1, ..with(3, 1, 0) };
        assert!(
            status(None, &two).contains(" · 1 word-merged · 2 duplicated blocks · 0 unresolved"),
            "{}",
            status(None, &two)
        );
        assert!(!status(None, &with(3, 0, 0)).contains("duplicated"));
    }

    fn conflict_badge_at(number: Option<usize>, status: &Status) -> Option<String> {
        conflict_badge(status, number, None, BadgeForm::Full)
    }

    fn effect(change: &str, before: &[&str], after: &[&str]) -> CommitEffect {
        let paths = |paths: &[&str]| paths.iter().map(|&p| p.into()).collect();
        CommitEffect {
            now: None,
            change: vcs::ChangeInfo {
                commit: "c0ffee12".to_owned(),
                change_id: Some(change.to_owned()),
                full: vcs::FullIds::default(),
                summary: None,
                unique: vcs::UniquePrefixes::default(),
            },
            before: paths(before),
            after: paths(after),
        }
    }

    #[test]
    fn each_descendant_shows_its_conflicts_before_and_after() {
        let effects = [
            effect("kmzzmxvq", &["a.txt", "b.txt"], &[]),
            effect("vruxwmqv", &["a.txt"], &["b.txt"]),
        ];
        assert_eq!(
            descendant_effects(&effects),
            "kmzzmxvq: a.txt, b.txt -> none\nvruxwmqv: a.txt -> b.txt"
        );
    }

    #[test]
    fn a_descendant_without_a_change_id_shows_its_commit() {
        let mut effect = effect("unused", &[], &["a.txt"]);
        effect.change.change_id = None;
        assert_eq!(descendant_effects([&effect]), "c0ffee12: none -> a.txt");
    }

    fn rewrite(resolved: bool, rewritten: Vec<CommitEffect>) -> Rewrite {
        Rewrite {
            target: vcs::ChangeInfo {
                commit: "1a2b3c4d".to_owned(),
                change_id: Some("qpvuntsm".to_owned()),
                full: vcs::FullIds::default(),
                summary: None,
                unique: vcs::UniquePrefixes::default(),
            },
            resolved,
            sides: None,
            rewritten,
            written: false,
            latest: None,
            stale: false,
            operation: String::new(),
        }
    }

    #[test]
    fn the_preview_says_whether_the_path_resolves_and_lists_each_descendant() {
        let effects = vec![effect("kmzzmxvq", &["a.txt"], &[])];
        assert_eq!(
            stack_preview(&rewrite(true, effects)),
            "Saving resolves the path in qpvuntsm\nkmzzmxvq: a.txt -> none"
        );
        assert_eq!(
            stack_preview(&rewrite(false, Vec::new())),
            "Saving keeps conflicts in qpvuntsm\nNo descendant is rebased"
        );
    }

    /// A listed commit described `merge` with a body, made 2001-02-03T04:05:06Z at UTC+01:00.
    fn listed_commit() -> StackCommit {
        StackCommit {
            id: vcs::CommitId::new("1a2b3c4d5e6f".to_owned()),
            change_id: "qpvuntsmwlqt".to_owned(),
            change: vcs::ChangeInfo {
                commit: "1a2b3c4d".to_owned(),
                change_id: Some("qpvuntsm".to_owned()),
                full: vcs::FullIds {
                    commit: "1a2b3c4d5e6f".to_owned(),
                    change: Some("qpvuntsmwlqt".to_owned()),
                },
                summary: Some("merge".to_owned()),
                unique: vcs::UniquePrefixes::default(),
            },
            divergence: None,
            hidden: false,
            description: "merge\n\nThe body.\n".to_owned(),
            time: vcs::Timestamp { seconds: 981_173_106, offset_seconds: 3600 },
            working_copy: false,
            paths: Vec::new(),
        }
    }

    #[test]
    fn the_working_copy_commit_carries_jj_s_at_as_its_mark() {
        let mut commit = listed_commit();
        assert_eq!(stack_commit(&commit).mark, None);
        commit.working_copy = true;
        let row = stack_commit(&commit);
        assert_eq!(row.mark.as_deref(), Some("@"));
        let full =
            FullId::Revision { change: Some("qpvuntsmwlqt".into()), commit: "1a2b3c4d5e6f".into() };
        let id = ShortId { text: "qpvuntsm".into(), unique: None, full: Some(full) };
        assert_eq!(row.lead, [Part::Id(IdKind::Change, id)]);
        assert_eq!(row.label(), "working copy qpvuntsm merge");
    }

    #[test]
    fn a_listed_commit_s_tooltip_gives_its_full_ids_time_and_description() {
        let commit = listed_commit();
        let expected = "Change ID: qpvuntsmwlqt\nCommit ID: 1a2b3c4d5e6f\n\
                        Date: 2001-02-03 04:05:06\n\nmerge\n\nThe body.";
        assert_eq!(stack_commit_tooltip(&commit), expected);
        assert_eq!(stack_commit(&commit).hover.as_deref(), Some(expected));
    }

    #[test]
    fn a_listed_commit_without_a_description_says_so_as_jj_does() {
        let mut commit = listed_commit();
        commit.description = String::new();
        assert_eq!(
            stack_commit_tooltip(&commit),
            "Change ID: qpvuntsmwlqt\nCommit ID: 1a2b3c4d5e6f\n\
             Date: 2001-02-03 04:05:06\n\n(no description set)"
        );
    }

    #[test]
    fn a_listed_commit_reads_change_and_summary_and_its_commit_when_divergent() {
        let mut commit = listed_commit();
        assert_eq!(stack_commit(&commit).label(), "qpvuntsm merge");
        commit.divergence = Some(vcs::Divergence::Copy(0));
        assert_eq!(stack_commit(&commit).label(), "qpvuntsm 1a2b3c4d merge");
        commit.divergence = None;
        assert_eq!(stack_commit(&commit).text, "merge");
        assert!(!stack_commit(&commit).placeholder);
        // jj log's text for a commit without a description, muted in its place.
        commit.change.summary = None;
        assert_eq!(stack_commit(&commit).label(), "qpvuntsm (no description set)");
        assert_eq!(stack_commit(&commit).text, "(no description set)");
        assert!(stack_commit(&commit).placeholder);
    }

    #[test]
    fn a_listed_copy_of_a_divergent_change_copies_the_change_id_with_its_number() {
        let copied = |divergence| {
            let commit = StackCommit { divergence, ..listed_commit() };
            let ids = stack_commit(&commit).lead.into_iter().map(|part| match part {
                Part::Id(_, id) => id.full.expect("the chip has a menu"),
                part => panic!("{part:?} is no ID"),
            });
            ids.collect::<Vec<_>>()
        };
        let full = |change: Option<&'static str>| FullId::Revision {
            change: change.map(Into::into),
            commit: "1a2b3c4d5e6f".into(),
        };
        assert_eq!(copied(None), [full(Some("qpvuntsmwlqt"))]);
        let copy = full(Some("qpvuntsmwlqt/2"));
        assert_eq!(copied(Some(vcs::Divergence::Copy(2))), [copy.clone(), copy]);
        assert_eq!(copied(Some(vcs::Divergence::Hidden)), [full(None), full(None)]);
    }

    #[test]
    fn a_listed_hidden_commit_shows_its_commit_id_and_copies_that_alone() {
        let row = stack_commit(&StackCommit { hidden: true, ..listed_commit() });
        assert_eq!(row.label(), "qpvuntsm 1a2b3c4d merge");
        let commit_alone = FullId::Revision { change: None, commit: "1a2b3c4d5e6f".into() };
        for part in row.lead {
            let Part::Id(_, id) = part else { panic!("{part:?} is no ID") };
            assert_eq!(id.full, Some(commit_alone.clone()));
        }
    }

    #[test]
    fn the_source_of_an_absorb_copies_the_number_of_its_copy_and_shows_its_change_id_only() {
        let row = absorb_keep(&change("wnvv", None), Some(vcs::Divergence::Copy(1)), 0, false);
        let full =
            FullId::Revision { change: Some("wnvvzzzz/1".into()), commit: "c-wnvv0000".into() };
        let id = ShortId { text: "wnvv".into(), unique: None, full: Some(full) };
        assert_eq!(row.lead, [Part::Id(IdKind::Change, id)]);
    }

    #[test]
    fn a_pick_target_says_whether_its_conflict_waits_and_is_inherited() {
        let region = RegionIx::new(1);
        assert_eq!(pick_label("Left", region, 3, PickNote::None), "Left in region 2 of 3");
        assert_eq!(pick_label("Left", region, 3, PickNote::Part), "Left in region 2 of 3, in part");
        assert_eq!(
            pick_label("Left", region, 3, PickNote::Unresolved),
            "Left in region 2 of 3, unresolved"
        );
        assert_eq!(
            pick_label("Left", region, 3, PickNote::Inherited),
            "Left in region 2 of 3, unresolved, inherited"
        );
    }

    /// `text` with the separator of the platform in its paths.
    fn native(text: &str) -> String {
        text.replace('/', std::path::MAIN_SEPARATOR_STR)
    }

    #[test]
    fn a_path_shows_the_separator_of_the_platform() {
        let row = split_file("src/deep/a.rs", [ChangeKind::Added]);
        assert_eq!(row.text, native("src/deep/a.rs"));
        assert_eq!(row.label(), native("src/deep/a.rs added"));
        assert_eq!(keep_file(Path::new("src/a.rs")), native("Keep src/a.rs"));
        assert_eq!(path_list(&["src/a.rs", "b.rs"]), native("src/a.rs, b.rs"));
        let note = stack_note(ExitCode::Resolved, "src/a.rs", "qpvuntsm").expect("a note");
        assert!(note.contains(&native("src/a.rs")), "{note}");
    }

    #[test]
    fn an_inherited_path_names_where_its_conflict_arises() {
        assert_eq!(
            stack_inherited("a.txt", "royxmykx", "mzvwutvl"),
            "a.txt inherits its conflict from mzvwutvl: resolve it there first"
        );
    }

    #[test]
    fn an_inherited_path_without_one_origin_names_none() {
        let path = StackPath {
            path: "src/a.rs".into(),
            origin: Origin::Unlisted,
            arises: None,
            untouched: false,
        };
        assert_eq!(stack_path(&path).label(), native("src/a.rs (inherited)"));
    }

    #[test]
    fn an_inherited_path_is_marked() {
        let path = |origin| {
            let arises = (origin != Origin::Here).then(|| "mzvwutvl".to_owned());
            StackPath { path: "src/a.rs".into(), origin, arises, untouched: false }
        };
        let listed = || Origin::Listed(vcs::CommitId::new("1a2b".to_owned()));
        assert_eq!(stack_path(&path(Origin::Here)).label(), native("src/a.rs"));
        assert_eq!(
            stack_path(&path(listed())).label(),
            native("src/a.rs (inherited from mzvwutvl)")
        );
        assert_eq!(
            stack_path(&path(Origin::Unlisted)).label(),
            native("src/a.rs (inherited from mzvwutvl)")
        );
        assert_eq!(stack_path(&path(listed())).text, native("src/a.rs"));
        assert_eq!(stack_path(&path(Origin::Here)).status, Some(pick_list::Status::Conflict));
        assert_eq!(stack_path(&path(Origin::Here)).shown, Shown::Path);
        assert!(!stack_path(&path(Origin::Here)).quiet);
        assert!(!stack_path(&path(listed())).quiet);
    }

    #[test]
    fn a_conflicted_file_is_quiet_only_when_its_conflict_is_inherited() {
        let file = || dir_file(&changed("src/a.rs", Change::Modified, Content::Text));
        let (own, inherited) = (conflicted_row(file(), false), conflicted_row(file(), true));
        assert_eq!((own.quiet, inherited.quiet), (false, true));
        assert_eq!((own.trail, inherited.trail), (None, Some("(inherited)".into())));
    }

    #[test]
    fn a_path_whose_conflict_is_its_parent_s_alone_is_quiet() {
        let path = StackPath {
            path: "src/a.rs".into(),
            origin: Origin::Listed(vcs::CommitId::new("1a2b".to_owned())),
            arises: Some("mzvwutvl".to_owned()),
            untouched: true,
        };
        assert!(stack_path(&path).quiet);
        assert_eq!(stack_path(&path).label(), native("src/a.rs (inherited from mzvwutvl)"));
    }

    fn changed(path: &str, change: Change, content: Content) -> ChangedFile {
        ChangedFile { path: path.into(), change, content }
    }

    #[test]
    fn a_listed_file_shows_its_change_as_an_icon_and_says_it_in_its_label() {
        let modified = dir_file(&changed("src/a.rs", Change::Modified, Content::Text));
        assert_eq!(
            modified,
            Row {
                status: Some(pick_list::Status::Modified),
                text: native("src/a.rs").into(),
                shown: Shown::Path,
                label: Some(native("src/a.rs modified").into()),
                ..Row::default()
            }
        );
        let deleted = dir_file(&changed("gone.txt", Change::Deleted, Content::Text));
        assert_eq!(
            (deleted.status, deleted.shown, deleted.label()),
            (Some(pick_list::Status::Deleted), Shown::Deleted, "gone.txt deleted".into())
        );
        let binary = dir_file(&changed("img.png", Change::Added, Content::Binary));
        assert_eq!(
            (binary.status, binary.trail.clone(), binary.label()),
            (Some(pick_list::Status::Added), Some("binary".into()), "img.png added, binary".into())
        );
    }

    #[test]
    fn a_renamed_file_names_its_old_path_in_the_trail() {
        let renamed = Change::Renamed { from: "invoice/util.py".into() };
        let row = dir_file(&changed("invoice/helpers.py", renamed.clone(), Content::Text));
        assert_eq!(row.status, Some(pick_list::Status::Renamed));
        assert_eq!(row.trail, Some(native("from invoice/util.py").into()));
        assert_eq!(row.label(), native("invoice/helpers.py renamed from invoice/util.py"));
        let row = dir_file(&changed("b.bin", renamed, Content::Undecodable));
        assert_eq!(row.trail, Some(native("from invoice/util.py, undecodable").into()));
        assert_eq!(row.label(), native("b.bin renamed from invoice/util.py, undecodable"));
    }

    #[test]
    fn a_copied_file_shows_the_added_icon_and_names_its_source_in_the_trail() {
        let copied = Change::Copied { from: "invoice/totals.py".into() };
        let row = dir_file(&changed("invoice/tax.py", copied.clone(), Content::Text));
        assert_eq!(row.status, Some(pick_list::Status::Copied));
        assert_eq!(row.shown, Shown::Path);
        assert_eq!(row.trail, Some(native("copied from invoice/totals.py").into()));
        assert_eq!(row.label(), native("invoice/tax.py copied from invoice/totals.py"));
        let row = dir_file(&changed("b.bin", copied, Content::Binary));
        assert_eq!(row.trail, Some(native("copied from invoice/totals.py, binary").into()));
        assert_eq!(row.label(), native("b.bin copied from invoice/totals.py, binary"));
    }

    #[test]
    fn each_status_icon_has_a_tooltip_that_says_what_it_means() {
        use pick_list::Status;
        let tips = [
            Status::Added,
            Status::Modified,
            Status::Deleted,
            Status::Renamed,
            Status::Copied,
            Status::Conflict,
        ]
        .map(status_tooltip);
        assert_eq!(tips, ["Added", "Modified", "Deleted", "Moved", "Copied", "Conflicted",]);
    }

    #[test]
    fn the_summaries_count_what_each_window_lists() {
        assert_eq!(dirs_summary(1, None), "1 file");
        assert_eq!(dirs_summary(10, Some("@-")), "10 files against @-");
        assert_eq!(dirs_summary(0, None), "0 files");
        assert_eq!(history_summary(9), "9 versions");
        assert_eq!(stack_summary(1), "1 commit");
        assert_eq!(absorb_summary(2), "2 hunks");
    }

    #[test]
    fn the_note_after_a_merge_window_says_how_it_ended() {
        let note = |code| stack_note(code, "a.txt", "qpvuntsm");
        assert_eq!(note(ExitCode::Resolved).as_deref(), Some("Resolved a.txt in qpvuntsm"));
        assert_eq!(
            note(ExitCode::Conflicts).as_deref(),
            Some("Saved a.txt in qpvuntsm with conflicts")
        );
        assert_eq!(note(ExitCode::Cancelled), None);
        assert_eq!(
            note(ExitCode::Error).as_deref(),
            Some("The merge of a.txt in qpvuntsm ended with an error")
        );
    }

    #[test]
    fn the_descendants_question_counts_them() {
        assert_eq!(prompt::descendants_changed(1), "Saving changes the conflicts of 1 descendant.");
        assert_eq!(
            prompt::descendants_changed(3),
            "Saving changes the conflicts of 3 descendants."
        );
    }

    #[test]
    fn a_conflict_of_more_than_two_sides_shows_the_sides_jj_keeps() {
        let sides = Some(Sides { kept: 2, of: 3 });
        assert_eq!(
            conflict_badge(&with(25, 20, 5), Some(3), sides, BadgeForm::Full).as_deref(),
            Some("Conflict 3 of 20 · 2 of 3 sides · 5 unresolved")
        );
        assert_eq!(
            conflict_badge(&with(25, 20, 0), Some(3), sides, BadgeForm::Full).as_deref(),
            Some("Conflict 3 of 20 · 2 of 3 sides · all resolved")
        );
    }

    #[test]
    fn the_sides_show_only_while_the_caret_is_in_a_conflict() {
        let sides = Some(Sides { kept: 3, of: 4 });
        assert_eq!(
            conflict_badge(&with(25, 20, 5), None, sides, BadgeForm::Full).as_deref(),
            Some("5 of 20 unresolved")
        );
    }

    #[test]
    fn the_conflict_badge_leads_with_the_current_conflict() {
        assert_eq!(
            conflict_badge_at(Some(3), &with(25, 20, 5)).as_deref(),
            Some("Conflict 3 of 20 · 5 unresolved")
        );
        assert_eq!(
            conflict_badge_at(Some(20), &with(25, 20, 0)).as_deref(),
            Some("Conflict 20 of 20 · all resolved")
        );
        assert_eq!(
            conflict_badge_at(Some(1), &with(1, 1, 1)).as_deref(),
            Some("Conflict 1 of 1 · 1 unresolved")
        );
    }

    #[test]
    fn the_conflict_badge_counts_unresolved_out_of_all() {
        assert_eq!(
            conflict_badge_at(None, &with(12, 10, 5)).as_deref(),
            Some("5 of 10 unresolved")
        );
        assert_eq!(
            conflict_badge_at(None, &with(12, 10, 10)).as_deref(),
            Some("10 of 10 unresolved")
        );
        assert_eq!(conflict_badge_at(None, &with(1, 1, 1)).as_deref(), Some("1 of 1 unresolved"));
    }

    #[test]
    fn the_conflict_badge_says_when_every_conflict_is_resolved() {
        assert_eq!(conflict_badge_at(None, &with(12, 10, 0)).as_deref(), Some("All 10 resolved"));
        assert_eq!(conflict_badge_at(None, &with(1, 1, 0)).as_deref(), Some("Conflict resolved"));
    }

    #[test]
    fn a_merge_without_conflicts_has_no_badge() {
        assert_eq!(conflict_badge_at(None, &with(3, 0, 0)), None);
        assert_eq!(conflict_badge_at(None, &with(0, 0, 0)), None);
    }

    #[test]
    fn the_save_detail_counts_the_conflicts_left() {
        assert_eq!(
            prompt::save_unresolved_detail(1, Semantics::Jj),
            "1 conflict keeps its markers, so the merge stays unresolved."
        );
        assert_eq!(
            prompt::save_unresolved_detail(3, Semantics::Jj),
            "3 conflicts keep their markers, so the merge stays unresolved."
        );
    }

    #[test]
    fn under_git_the_save_detail_says_git_mergetool_reverts_the_file() {
        assert_eq!(
            prompt::save_unresolved_detail(2, Semantics::Git),
            "2 conflicts keep their markers, so the merge stays unresolved. git mergetool then \
             reverts the file; run it again to restore this session."
        );
    }

    #[test]
    fn the_go_to_line_prompt_names_the_last_line() {
        assert_eq!(go_to_line_prompt(42), "Go to line (1–42):");
        assert_eq!(go_to_line_prompt(0), "Go to line (1–1):");
    }

    #[test]
    fn counts_take_singular_and_plural_nouns() {
        assert_eq!(
            status(None, &with(1, 1, 0)),
            "no repo · git merge · 1 difference · 1 conflict · 0 unresolved · UTF-8 · LF · \
             whitespace significant"
        );
        assert_eq!(
            status(None, &with(0, 2, 2)),
            "no repo · git merge · 0 differences · 2 conflicts · 2 unresolved · UTF-8 · LF · \
             whitespace significant"
        );
    }

    #[test]
    fn an_encoding_mismatch_and_other_modes_show() {
        let s = Status {
            encoding: Encoding::Utf16Le,
            encoding_mismatch: true,
            line_ending: LineEnding::CrLf,
            whitespace: Whitespace::Trailing,
            ..with(3, 0, 0)
        };
        assert_eq!(
            status(None, &s),
            "no repo · git merge · 3 differences · 0 conflicts · 0 unresolved · UTF-16 LE (inputs differ) · \
             CRLF · trailing whitespace ignored"
        );
    }

    #[test]
    fn the_mode_leads_and_each_divergence_follows_it() {
        let jj = Status { semantics: Semantics::Jj, ..with(1, 0, 0) };
        assert!(
            status(None, &jj).starts_with("no repo · jj merge · 1 difference · "),
            "{}",
            status(None, &jj)
        );
        let jj_spaces = Status { whitespace: Whitespace::All, ..jj };
        assert_eq!(
            status(None, &jj_spaces),
            "no repo · jj merge · whitespace compared unlike jj · 1 difference · 0 conflicts · \
             0 unresolved · UTF-8 · LF · all whitespace ignored"
        );
        let jj_endings = Status { line_endings: LineEndingRule::Ignore, ..jj };
        assert_eq!(
            status(None, &jj_endings),
            "no repo · jj merge · whitespace compared unlike jj · 1 difference · 0 conflicts · \
             0 unresolved · UTF-8 · LF · line endings ignored"
        );
        let git_both =
            Status { same_change: SameChange::Keep, hunk_level: HunkLevel::Word, ..with(1, 0, 0) };
        assert!(
            status(None, &git_both).starts_with(
                "no repo · git merge by word · same changes kept, unlike git · words merged, unlike git · \
                 1 difference · "
            ),
            "{}",
            status(None, &git_both)
        );
        let jj_word = Status { hunk_level: HunkLevel::Word, same_change: SameChange::Keep, ..jj };
        assert!(
            status(None, &jj_word).starts_with("no repo · jj merge by word · 1 difference · "),
            "{}",
            status(None, &jj_word)
        );
    }

    #[test]
    fn the_menu_names_each_choice_by_its_sources() {
        let labels = Choice::ALL.map(|choice| menu_label(MenuAction::Take(choice)));
        assert_eq!(labels, ["None", "Base", "Left", "Right", "Left + Right", "Right + Left"]);
    }

    #[test]
    fn a_suggestion_names_its_choice() {
        assert_eq!(
            suggested_label(MenuAction::Take(Choice::LeftThenRight)).as_ref(),
            "Suggested: Left + Right"
        );
        assert_eq!(suggested_label(MenuAction::SortedUnion).as_ref(), "Suggested: Sorted Union");
        assert_eq!(
            suggested_label(MenuAction::CarryEdit { from: Choice::Right, line: 4 }).as_ref(),
            "Suggested: Carry Right's Edit to Line 4"
        );
        assert_eq!(
            suggested_label(MenuAction::DropDuplicate { line: 8 }).as_ref(),
            "Suggested: Drop Duplicate of Line 8"
        );
    }

    #[test]
    fn a_revision_title_names_the_revision_and_marks_a_missing_file() {
        let at = |revision, exists| revision_title(&LeftAt { revision, exists });
        let named = |name: &str| Revision::Named(name.to_owned());
        let operation = || Revision::Operation("01234567".to_owned());
        assert_eq!(at(named("main"), true), "main");
        assert_eq!(at(named("HEAD~1"), false), "HEAD~1 (no file)");
        assert_eq!(at(operation(), true), "@ at operation 01234567");
        assert_eq!(at(operation(), false), "@ at operation 01234567 (no file)");
        assert_eq!(no_file("gone.txt"), "gone.txt (no file)");
    }

    #[test]
    fn a_selections_status_counts_the_changes_kept() {
        let of = |differences, kept| {
            status(Some(RepoKind::Jj), &Status { kept: Some(kept), ..with(differences, 0, 0) })
        };
        assert_eq!(of(9, 4), "jj repo · 4 of 9 changes kept · UTF-8 · LF");
        assert_eq!(of(1, 0), "jj repo · 0 of 1 change kept · UTF-8 · LF");
        let executable =
            |on| status(None, &Status { kept: Some(1), executable: Some(on), ..with(1, 0, 0) });
        assert_eq!(executable(true), "no repo · 1 of 1 change kept · UTF-8 · LF · executable");
        assert_eq!(executable(false), "no repo · 1 of 1 change kept · UTF-8 · LF · not executable");
    }

    #[test]
    fn a_whole_versions_row_says_what_the_path_is() {
        let file = |content, bytes, executable| edit::Version::File { content, bytes, executable };
        let of = |version| whole_row(role(Role::Change), &version).label().to_string();
        let utf8 = edit::Content::Text(Encoding::Utf8);
        let bom = edit::Content::Text(Encoding::Utf8Bom);
        assert_eq!(of(edit::Version::Absent), "Change No file");
        assert_eq!(of(edit::Version::Link("../a".into())), "Change Link to ../a");
        assert_eq!(of(file(bom, 4, false)), "Change Text, UTF-8 with BOM 4 bytes");
        assert_eq!(of(file(utf8, 1, true)), "Change Text, UTF-8 executable · 1 byte");
        assert_eq!(of(file(utf8, 0, false)), "Change Empty file 0 bytes");
        assert_eq!(
            of(file(edit::Content::TooLarge, 9, false)),
            "Change File past the size limit 9 bytes"
        );
    }

    #[test]
    fn each_role_has_its_english_name() {
        let roles = [
            Role::Left,
            Role::Right,
            Role::Base,
            Role::Side(3),
            Role::BaseOf(2),
            Role::Result,
            Role::Parent,
            Role::Change,
            Role::Selected,
        ];
        assert_eq!(
            roles.map(role),
            ["Left", "Right", "Base", "Side 3", "Base 2", "Result", "Parent", "Change", "Selected"]
                .map(Cow::Borrowed)
        );
        assert_eq!(roles.map(role), roles.map(Role::english), "the view model's names agree");
    }

    #[test]
    fn a_deletion_names_its_line_count() {
        assert_eq!(deleted_label(1), "1 line deleted");
        assert_eq!(deleted_label(5), "5 lines deleted");
    }

    #[test]
    fn a_cell_label_names_its_line_or_its_deletion() {
        assert_eq!(cell_label("Left", Some((0, "fn a()")), None), "Left, line 1: fn a()");
        assert_eq!(cell_label("Left", None, None), "Left, no line");
        assert_eq!(cell_label("Left", None, Some(2)), "Left, no line: 2 lines deleted");
    }

    #[test]
    fn a_placeholder_names_who_deleted_or_that_nothing_was_picked() {
        assert_eq!(placeholder_label(3, ["Left"]), "3 lines deleted (Left)");
        assert_eq!(placeholder_label(1, ["Right"]), "1 line deleted (Right)");
        assert_eq!(placeholder_label(2, ["Left", "Right"]), "2 lines deleted (Left, Right)");
        assert_eq!(placeholder_label(4, []), "Nothing picked (4 lines dropped)");
        assert_eq!(placeholder_label(1, []), "Nothing picked (1 line dropped)");
    }
}
