//! The text of an error a window shows, in the run's language (spec §6.5, `DESIGN.md` §E3.6).
//! Each error triad defines for a window has a message per variant, and its sources are named
//! the same way. Text from jj-lib, gix, GPUI, serde and the system keeps its own English.
//! Errors that mark a bug in triad, and those of the command line alone, keep their English
//! `Display`, so a bug report reads the same everywhere.

use std::error::Error;
use std::io;
use std::path::Path;

use merge_core::journal::{JOURNAL_VERSION, ParseError, RestoreError};
use merge_core::markers::MarkerError;
use merge_core::merge3::ShapeError;
use merge_core::text::{BINARY_SNIFF_BYTES, DecodeError, EncodeError};
use merge_session::diff_tool::DiffToolError;
use merge_session::dir_diff::DirDiffError;
use merge_session::edit_tree::{SparseIndex, TreeError};
use merge_session::io::WriteError;
use merge_session::jj_config::ConfigError;
use merge_session::jj_native::{GitSplitError, JjError, PartsError, Undoable};
use merge_session::native::NativeError;
use merge_session::resolve::ResolveError;
use merge_session::semantics::SemanticsError;
use merge_session::session::{CannotSave, PreviewError, Refused};
use merge_session::{MarkerLimitError, SaveError, SessionError};
use vcs::split::SplitError;
use vcs::{EntryKind, VcsError};

use crate::i18n::{self, Arg, Locale};
use crate::load_error::LoadError;
use crate::resolve_queue::QueueError;
use crate::window::OpenError;

/// `error` and its sources as the run's language says them.
pub(crate) fn describe(error: &(dyn Error + 'static)) -> String {
    describe_in(i18n::current(), error)
}

/// `error` and its sources in `locale`. A path, a label or a library's message may hold any
/// character: each hidden one shows as its escape (spec §5), whichever message names it.
pub(crate) fn describe_in(locale: Locale, error: &(dyn Error + 'static)) -> String {
    merge_core::unusual::escaped_owned(Namer { locale }.name(error))
}

struct Namer {
    locale: Locale,
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

impl Namer {
    fn say(&self, id: &str, args: &[(&str, Arg<'_>)]) -> String {
        i18n::format_in(self.locale, id, args).into_owned()
    }

    /// The message `id` about `path`.
    fn about(&self, id: &str, path: &str) -> String {
        self.say(id, &[("path", path.into())])
    }

    /// The message `id` about `path`, with `source` as its detail.
    fn about_with(&self, id: &str, path: &str, source: &(dyn Error + 'static)) -> String {
        let detail = self.name(source);
        self.say(id, &[("path", path.into()), ("detail", Arg::Text(&detail))])
    }

    fn name(&self, error: &(dyn Error + 'static)) -> String {
        macro_rules! named_as {
            ($($ty:ty => $by:ident),* $(,)?) => {
                $(if let Some(error) = error.downcast_ref::<$ty>() {
                    return self.$by(error);
                })*
            };
        }
        if let Some(&error) = error.downcast_ref::<CannotSave>() {
            return self.cannot_save(error);
        }
        if let Some(&error) = error.downcast_ref::<PartsError>() {
            return self.parts(error);
        }
        if error.is::<SparseIndex>() {
            return self.say("err-sparse-index", &[]);
        }
        if let Some(error) = error.downcast_ref::<LoadError>() {
            return self.name(error.cause());
        }
        named_as!(
            merge_content::LimitError => content_limit,
            MarkerLimitError => marker_limit,
            SessionError => session,
            SaveError => save,
            WriteError => write,
            Refused => refused,
            PreviewError => preview,
            VcsError => vcs,
            SplitError => split,
            GitSplitError => git_split,
            JjError => jj,
            ConfigError => jj_config,
            NativeError => native,
            ResolveError => resolve,
            TreeError => tree,
            DirDiffError => dir_diff,
            DiffToolError => diff_tool,
            SemanticsError => semantics,
            DecodeError => decode,
            EncodeError => encode,
            MarkerError => markers,
            ShapeError => shape,
            ParseError => journal_parse,
            RestoreError => journal_restore,
            OpenError => open,
            QueueError => queue,
            io::Error => io,
        );
        error.to_string()
    }

    fn content_limit(&self, error: &merge_content::LimitError) -> String {
        let count = |n: u64| Arg::Count(usize::try_from(n).unwrap_or(usize::MAX));
        self.say(
            "err-content-limit",
            &[("actual", count(error.actual)), ("mib", count(error.mib()))],
        )
    }

    fn marker_limit(&self, error: &MarkerLimitError) -> String {
        let count = |n: u64| Arg::Count(usize::try_from(n).unwrap_or(usize::MAX));
        self.say(
            "err-marker-limit",
            &[
                ("width", Arg::Count(error.width)),
                ("actual", count(error.bytes.actual)),
                ("mib", count(error.bytes.mib())),
            ],
        )
    }

    fn session(&self, error: &SessionError) -> String {
        match error {
            SessionError::Read { path, source } => {
                self.about_with("err-cannot-read", &shown(path), source)
            }
            SessionError::Decode { path, source } => {
                self.about_with("err-in", &shown(path), source)
            }
            SessionError::Encode { path, source } => {
                self.about_with("err-cannot-save", &shown(path), source)
            }
            SessionError::Write(error) => self.write(error),
            SessionError::Markers(error) => self.marker_limit(error),
            SessionError::Semantics(error) => self.semantics(error),
            SessionError::JjConfig(error) => self.jj_config(error),
            SessionError::SameFile { path } => self.about("err-same-file", &shown(path)),
            SessionError::OutputDir { path, dir, source } => {
                let detail = self.about_with("err-in", &shown(dir), source);
                self.say(
                    "err-cannot-write",
                    &[("path", shown(path).as_str().into()), ("detail", Arg::Text(&detail))],
                )
            }
            // Label counts and command files come from the command line. The diff window asks
            // about a file that changed on disk.
            SessionError::Labels(_)
            | SessionError::ChangedOnDisk { .. }
            | SessionError::Commands { .. }
            | SessionError::ListingChanged { .. } => error.to_string(),
        }
    }

    fn save(&self, error: &SaveError) -> String {
        match error {
            SaveError::Encode(error) => self.encode(error),
            SaveError::Write(error) => self.write(error),
            SaveError::Record { path, source, .. } => {
                self.about_with("err-not-recorded", path.as_str(), source)
            }
            SaveError::Delete { path, source } | SaveError::Commit { path, source } => {
                self.about_with("err-cannot-write", path.as_str(), source)
            }
        }
    }

    fn write(&self, error: &WriteError) -> String {
        self.about_with("err-cannot-write", &shown(&error.path), &error.source)
    }

    fn refused(&self, error: &Refused) -> String {
        match error {
            Refused::Saving => self.say("err-save-writing", &[]),
            Refused::Ended => self.say("err-session-ended", &[]),
            Refused::ReadOnly => self.say("err-read-only", &[]),
            Refused::Core(_) => error.to_string(),
        }
    }

    fn cannot_save(&self, error: CannotSave) -> String {
        match error {
            CannotSave::NoOutput => self.say("err-no-output", &[]),
            CannotSave::Saving => self.say("err-save-running", &[]),
            CannotSave::Ended => self.say("err-session-ended", &[]),
            CannotSave::ReadOnly => self.say("err-read-only", &[]),
        }
    }

    fn preview(&self, error: &PreviewError) -> String {
        match error {
            PreviewError::Encode(error) => self.encode(error),
            PreviewError::Vcs(error) => self.vcs(error),
        }
    }

    fn vcs(&self, error: &VcsError) -> String {
        let rev = |id, rev: &str| self.say(id, &[("rev", rev.into())]);
        let at =
            |id, path: &str, at: &str| self.say(id, &[("path", path.into()), ("rev", at.into())]);
        match error {
            VcsError::Limit(error) => self.content_limit(error),
            VcsError::NotARepository(path) => self.about("err-not-a-repository", path.as_str()),
            VcsError::NotUtf8(path) => self.about("err-not-utf8-path", &shown(path)),
            VcsError::NoWorkingCopy(path) => self.about("err-no-working-copy", path.as_str()),
            VcsError::OutsideRepository(path) => {
                self.about("err-outside-repository", path.as_str())
            }
            VcsError::StaleWorkingCopy(path) => self.about("err-stale-file", path.as_str()),
            VcsError::StaleWorkspace(path) => self.about("err-stale-workspace", path.as_str()),
            VcsError::UnknownRevision(name) => rev("err-unknown-revision", name),
            VcsError::AmbiguousRevision(name) => rev("err-ambiguous-revision", name),
            VcsError::Immutable(name) => rev("err-immutable", name),
            VcsError::Conflicted { path, rev } => at("err-conflicted-at", path.as_str(), rev),
            VcsError::NotConflicted { path, rev } => {
                at("err-not-conflicted-at", path.as_str(), rev)
            }
            VcsError::ShallowHistory { path, commit } => self.say(
                "err-shallow-history",
                &[("path", path.as_str().into()), ("commit", commit.into())],
            ),
            VcsError::ConflictMoved => self.say("err-conflict-moved", &[]),
            VcsError::UnstoredFile => self.say("err-unstored-file", &[]),
            VcsError::NoIndex(name) => self.say("err-no-index", &[("name", (*name).into())]),
            VcsError::BadConfig { key, value } => {
                let value = format!("{value:?}");
                self.say("err-bad-config", &[("key", (*key).into()), ("value", Arg::Text(&value))])
            }
            VcsError::Backend { context, source } => {
                let detail = self.name(source.as_ref());
                self.say(
                    "err-backend",
                    &[("context", (*context).into()), ("detail", Arg::Text(&detail))],
                )
            }
        }
    }

    fn split(&self, error: &SplitError) -> String {
        match error {
            SplitError::NotAHunk(change) => {
                self.say("err-not-a-hunk", &[("change", (*change).into())])
            }
            SplitError::NoLine { change, side, line } => self.say(
                "err-no-line",
                &[("change", (*change).into()), ("side", (*side).into()), ("line", (*line).into())],
            ),
            SplitError::NoLines { change, side } => {
                self.say("err-no-lines", &[("change", (*change).into()), ("side", (*side).into())])
            }
            SplitError::NoChange { change, count } => self
                .say("err-no-change", &[("change", (*change).into()), ("count", (*count).into())]),
            SplitError::NoCommit { commit, count } => self
                .say("err-no-commit", &[("commit", (*commit).into()), ("count", (*count).into())]),
            SplitError::EmptyCommit(commit) => {
                self.say("err-empty-commit", &[("commit", (*commit).into())])
            }
            SplitError::DraggedPath(path) => {
                self.say("err-dragged-path", &[("path", path.as_str().into())])
            }
        }
    }

    fn parts(&self, error: PartsError) -> String {
        match error {
            PartsError::ChangesMoved => self.say("err-commit-changes-moved", &[]),
            PartsError::SameCommit => self.say("err-same-commit", &[]),
        }
    }

    fn git_split(&self, error: &GitSplitError) -> String {
        match error {
            GitSplitError::NeedsJj(command) => self.needs_jj(command),
            GitSplitError::InProgress(command) => {
                self.say("err-git-in-progress", &[("command", (*command).into())])
            }
            GitSplitError::Conflicted => self.say("err-index-conflicted", &[]),
            GitSplitError::Moved(id) => self.say("err-working-copy-moved", &[("id", id.into())]),
            GitSplitError::Signing => self.say("err-cannot-sign", &[]),
            GitSplitError::NoIdentity => self.say("err-git-no-identity", &[]),
            GitSplitError::StagedOnly(path) => self.about("err-git-staged-only", path.as_str()),
            GitSplitError::HeadNotRestored { commit, index, restore } => {
                let [index, restore] = [index, restore].map(|error| self.vcs(error));
                self.say(
                    "err-git-head-not-restored",
                    &[
                        ("commit", commit.into()),
                        ("index", Arg::Text(&index)),
                        ("restore", Arg::Text(&restore)),
                    ],
                )
            }
        }
    }

    fn jj(&self, error: &JjError) -> String {
        match error {
            JjError::NotAFileConflict(path) => self.about("err-not-a-file-conflict", path.as_str()),
            JjError::NotInSolution(path) => self.about("err-not-in-solution", path.as_str()),
            JjError::UnknownOperation { op, reason } => {
                self.say("err-unknown-operation", &[("op", op.into()), ("reason", reason.into())])
            }
            JjError::NoWorkingCopyAt(op) => {
                self.say("err-no-working-copy-at", &[("op", op.into())])
            }
            JjError::NotADestination(rev) => {
                self.say("err-not-a-destination", &[("rev", rev.into())])
            }
            JjError::WholePathChanged { change, commit } => self.say(
                "err-whole-path-changed",
                &[("change", (*change).into()), ("commit", commit.as_str().into())],
            ),
            JjError::LinesIntoExisting(change) => {
                self.say("err-lines-into-existing", &[("change", (*change).into())])
            }
            JjError::ParallelWithChildren(commit) => {
                self.say("err-parallel-with-children", &[("commit", commit.as_str().into())])
            }
            JjError::HiddenSource(rev) => {
                self.say("err-hidden-source", &[("rev", rev.as_str().into())])
            }
            JjError::CrossedChanges(change) => {
                self.say("err-crossed-changes", &[("change", change.as_str().into())])
            }
            JjError::SeveralDivergent(changes) => {
                let named = changes.join(", ");
                self.say(
                    "err-several-divergent",
                    &[("count", changes.len().into()), ("changes", Arg::Text(&named))],
                )
            }
            JjError::NotACopy { copy, change } => {
                self.say("err-not-a-copy", &[("copy", copy.into()), ("change", change.into())])
            }
            JjError::CopyDescends(copy) => self.say("err-copy-descends", &[("copy", copy.into())]),
            JjError::RepositoryMoved(op) => self.say("err-repository-moved", &[("op", op.into())]),
            JjError::DivergencesMoved(op) => {
                self.say("err-divergences-moved", &[("op", op.into())])
            }
            JjError::NotListingToken(token) => {
                self.say("err-not-listing-token", &[("token", token.into())])
            }
            JjError::ListingChanged(token) => {
                self.say("err-listing-changed", &[("token", token.into())])
            }
            JjError::ChangedSince(Undoable::Absorb) => self.say("err-changed-since-absorb", &[]),
            JjError::ChangedSince(Undoable::Split) => self.say("err-changed-since-split", &[]),
            JjError::EditedWhileStale => self.say("err-edited-while-stale", &[]),
            JjError::ChangedSincePreview(op) => {
                self.say("err-changed-since-preview", &[("op", op.into())])
            }
            JjError::ChangedDuringWrite => self.say("err-changed-during-write", &[]),
            JjError::ConflictChanged { path, change } => self.say(
                "err-conflict-changed",
                &[("path", path.as_str().into()), ("change", change.into())],
            ),
            JjError::SidesChanged { path, before, after } => self.say(
                "err-sides-changed",
                &[
                    ("path", path.as_str().into()),
                    ("before", (*before).into()),
                    ("after", (*after).into()),
                ],
            ),
        }
    }

    fn jj_config(&self, error: &ConfigError) -> String {
        match error {
            ConfigError::Load { path, source } => {
                self.about_with("err-jj-config-load", &shown(path), source)
            }
            ConfigError::Read { path, source } => {
                self.about_with("err-cannot-read", &shown(path), source)
            }
            ConfigError::BadId { path } => self.about("err-jj-config-id", &shown(path)),
            ConfigError::Value { key, path, source } => {
                let detail = self.name(source);
                let (key, detail) = (Arg::Text(key), Arg::Text(&detail));
                match path {
                    Some(path) => {
                        let path = shown(path);
                        self.say(
                            "err-jj-config-value-in",
                            &[("path", Arg::Text(&path)), ("key", key), ("detail", detail)],
                        )
                    }
                    None => self.say("err-jj-config-value", &[("key", key), ("detail", detail)]),
                }
            }
            ConfigError::Get(_) => self.say("err-jj-config-get", &[]),
            ConfigError::Update(_) => self.say("err-jj-config-set", &[]),
            ConfigError::Secure(_) => self.say("err-jj-config-find", &[]),
            ConfigError::AutoTrack { text, .. } => {
                let text = format!("{text:?}");
                self.say("err-auto-track", &[("text", Arg::Text(&text))])
            }
            ConfigError::Ignores(_) => self.say("err-git-ignores", &[]),
            ConfigError::Workspace(_) => self.say("err-jj-workspace", &[]),
        }
    }

    fn native(&self, error: &NativeError) -> String {
        match error {
            NativeError::Find { path, source } => {
                self.about_with("err-cannot-find", &shown(path), source)
            }
            NativeError::Vcs(error) => self.vcs(error),
            NativeError::Decode { path, rev, source } => {
                let detail = self.name(source);
                self.say(
                    "err-at-rev",
                    &[
                        ("path", path.as_str().into()),
                        ("rev", rev.into()),
                        ("detail", Arg::Text(&detail)),
                    ],
                )
            }
            NativeError::NeedsJj(command) => self.needs_jj(command),
            NativeError::NeverChanged(path) => self.about("err-never-changed", path.as_str()),
            NativeError::ParallelChanges { path, changes, example } => self.say(
                "err-parallel-changes",
                &[
                    ("path", path.as_str().into()),
                    ("changes", Arg::Text(&changes.join(", "))),
                    ("example", example.into()),
                ],
            ),
        }
    }

    fn needs_jj(&self, command: &str) -> String {
        self.say("err-needs-jj", &[("command", command.into())])
    }

    fn resolve(&self, error: &ResolveError) -> String {
        match error {
            ResolveError::Vcs(error) => self.vcs(error),
            ResolveError::NotConflicted(path) => self.about("err-not-conflicted", path.as_str()),
            ResolveError::StillConflicted(path) => {
                self.about("err-still-conflicted", path.as_str())
            }
            ResolveError::NoResolvedFile(path) => self.about("err-no-resolved-file", path.as_str()),
            ResolveError::NotText { path, source: DecodeError::Binary, .. } => {
                self.about("err-term-binary", path.as_str())
            }
            ResolveError::NotText { path, term, source } => {
                let detail = self.name(source);
                self.say(
                    "err-term-not-text",
                    &[
                        ("path", path.as_str().into()),
                        ("term", term.into()),
                        ("detail", Arg::Text(&detail)),
                    ],
                )
            }
            ResolveError::NotAFile { path, term, kind } => {
                let kind = self.say(
                    match kind {
                        EntryKind::Symlink => "err-kind-symlink",
                        EntryKind::Submodule => "err-kind-submodule",
                        EntryKind::Directory => "err-kind-directory",
                    },
                    &[],
                );
                self.say(
                    "err-term-not-a-file",
                    &[
                        ("path", path.as_str().into()),
                        ("term", term.into()),
                        ("kind", Arg::Text(&kind)),
                    ],
                )
            }
            ResolveError::DeletedEverywhere(path) => {
                self.about("err-deleted-everywhere", path.as_str())
            }
            ResolveError::EmptyOrDeleted(path) => self.about("err-empty-or-deleted", path.as_str()),
            ResolveError::ResolvedInWorkingTree(path) => {
                self.about("err-resolved-in-tree", path.as_str())
            }
            ResolveError::WorkingTreeNotText { path, source } => {
                self.about_with("err-tree-not-text", path.as_str(), source)
            }
            ResolveError::Read { path, source } => {
                self.about_with("err-cannot-read", path.as_str(), source)
            }
            ResolveError::Decode { path, source } => {
                self.about_with("err-in", path.as_str(), source)
            }
            ResolveError::Markers { path, source } => {
                self.about_with("err-in", path.as_str(), source)
            }
            ResolveError::Shape { path, source } => {
                self.about_with("err-in", path.as_str(), source)
            }
            ResolveError::MarkerLimit { path, source } => {
                self.about_with("err-in", path.as_str(), source)
            }
            // Labels that do not fit, and resolutions of a conflict's own regions that do not
            // apply, are bugs in triad, named as the code names them.
            ResolveError::Labels(_) | ResolveError::Take(_) => error.to_string(),
            ResolveError::NeedsJj(command) => self.needs_jj(command),
        }
    }

    fn tree(&self, error: &TreeError) -> String {
        match error {
            TreeError::Session(error) => self.session(error),
            TreeError::Directories(error) => self.dir_diff(error),
            TreeError::Write(error) => self.write(error),
            TreeError::Overlap { file, below } => {
                self.say("err-overlap", &[("file", Arg::Text(file)), ("below", Arg::Text(below))])
            }
            TreeError::Vcs(error) => self.vcs(error),
            TreeError::IndexChanged(path) => self.about("err-index-changed", &shown(path)),
            TreeError::HeadChanged(path) => self.about("err-head-changed", &shown(path)),
            TreeError::FileChanged(path) => self.about("err-file-changed", &shown(path)),
            TreeError::ChangedInSave(path) => self.about("err-changed-in-save", &shown(path)),
            TreeError::BehindLink { path, link } => {
                let (path, link) = (shown(path), shown(link));
                self.say(
                    "err-behind-link",
                    &[("path", Arg::Text(&path)), ("link", Arg::Text(&link))],
                )
            }
            // The command line refuses a listing before a window opens.
            TreeError::ListingChanged { .. } => error.to_string(),
            TreeError::NeedsJj { command } => self.needs_jj(command),
            TreeError::NeedsGit { command, instead } => self.say(
                "err-needs-git",
                &[("command", (*command).into()), ("instead", (*instead).into())],
            ),
        }
    }

    fn dir_diff(&self, error: &DirDiffError) -> String {
        match error {
            DirDiffError::NotADirectory(path) => self.about("err-not-a-directory", &shown(path)),
            DirDiffError::Mixed { dir, other } => {
                let (dir, other) = (shown(dir), shown(other));
                self.say("err-mixed", &[("dir", Arg::Text(&dir)), ("other", Arg::Text(&other))])
            }
            DirDiffError::Read { path, .. } => self.about("err-cannot-read-plain", &shown(path)),
            DirDiffError::Vcs(error) => self.vcs(error),
        }
    }

    fn diff_tool(&self, error: &DiffToolError) -> String {
        match error {
            DiffToolError::Vcs(error) => self.vcs(error),
            DiffToolError::Read { path, .. } => self.about("err-cannot-read-plain", &shown(path)),
        }
    }

    fn semantics(&self, error: &SemanticsError) -> String {
        match error {
            SemanticsError::GitInJjRepository(path) => self.about("err-git-in-jj", &shown(path)),
            SemanticsError::GitInJjResolve(path) => {
                self.about("err-git-in-jj-resolve", &shown(path))
            }
        }
    }

    fn decode(&self, error: &DecodeError) -> String {
        let at = |id, offset: usize| self.say(id, &[("offset", offset.into())]);
        match error {
            DecodeError::Binary => self.say("err-binary", &[("bytes", BINARY_SNIFF_BYTES.into())]),
            DecodeError::InvalidUtf8 { offset } => at("err-invalid-utf8", *offset),
            DecodeError::InvalidUtf16 { offset } => at("err-invalid-utf16", *offset),
            DecodeError::OddUtf16Length => self.say("err-odd-utf16", &[]),
            DecodeError::TooManyLines { lines, limit } => self.say(
                "err-too-many-lines",
                &[("lines", Arg::Count(*lines)), ("limit", Arg::Count(*limit))],
            ),
        }
    }

    fn encode(&self, error: &EncodeError) -> String {
        let encoding = crate::strings::encoding(error.encoding);
        let character = format!("{:?}", error.character);
        let code = format!("{:04X}", u32::from(error.character));
        self.say(
            "err-encode",
            &[
                ("encoding", Arg::Text(&encoding)),
                ("character", Arg::Text(&character)),
                ("code", Arg::Text(&code)),
                ("line", error.line.into()),
            ],
        )
    }

    fn markers(&self, error: &MarkerError) -> String {
        let at = |id, line: usize| self.say(id, &[("line", line.into())]);
        match *error {
            MarkerError::NoMarkers => self.say("err-no-markers", &[]),
            MarkerError::TooManyLines { lines, limit, .. } => {
                self.decode(&DecodeError::TooManyLines { lines, limit })
            }
            MarkerError::Unclosed { line } => at("err-unclosed", line),
            MarkerError::Nested { line } => at("err-nested", line),
            MarkerError::OutOfOrder { line } => at("err-out-of-order", line),
            MarkerError::NoSeparator { line } => at("err-no-separator", line),
            MarkerError::BadDiffLine { line } => at("err-bad-diff-line", line),
            MarkerError::Shape { line, sides, bases } => self.say(
                "err-marker-shape",
                &[("line", line.into()), ("sides", sides.into()), ("bases", bases.into())],
            ),
            MarkerError::MixedArity { line, expected, found } => self.say(
                "err-mixed-arity",
                &[("line", line.into()), ("expected", expected.into()), ("found", found.into())],
            ),
            MarkerError::TooManySides { line, sides, max } => self.say(
                "err-too-many-sides",
                &[("line", line.into()), ("sides", sides.into()), ("max", max.into())],
            ),
        }
    }

    fn shape(&self, error: &ShapeError) -> String {
        self.say("err-shape", &[("sides", error.sides.into()), ("bases", error.bases.into())])
    }

    fn journal_parse(&self, error: &ParseError) -> String {
        match error {
            ParseError::NoHeader => self.say("err-journal-header", &[]),
            ParseError::Line { index, source } => {
                let detail = self.name(source);
                self.say(
                    "err-journal-line",
                    &[("index", (*index).into()), ("detail", Arg::Text(&detail))],
                )
            }
        }
    }

    fn journal_restore(&self, error: &RestoreError) -> String {
        match error {
            RestoreError::Version { found } => {
                let (found, expected) = (found.to_string(), JOURNAL_VERSION.to_string());
                self.say(
                    "err-journal-version",
                    &[("found", Arg::Text(&found)), ("expected", Arg::Text(&expected))],
                )
            }
            RestoreError::Inputs => self.say("err-journal-inputs", &[]),
            RestoreError::Alignment => self.say("err-journal-alignment", &[]),
            RestoreError::Command { index, source } => {
                let detail = self.name(source);
                self.say(
                    "err-journal-command",
                    &[("index", (*index).into()), ("detail", Arg::Text(&detail))],
                )
            }
            RestoreError::Labels(_) => error.to_string(),
        }
    }

    fn open(&self, error: &OpenError) -> String {
        match error {
            OpenError::Window(source) => {
                let detail = source.to_string();
                self.say("err-cannot-open-window", &[("detail", Arg::Text(&detail))])
            }
            // Neither reaches a window: a pane count marks a bug, and a closed parent shows nothing.
            OpenError::Panes(_) | OpenError::ParentClosed => error.to_string(),
        }
    }

    fn queue(&self, error: &QueueError) -> String {
        match error {
            QueueError::Session(error) => self.session(error),
            QueueError::Resolve(error) => self.resolve(error),
            QueueError::Open(error) => self.open(error),
            QueueError::Labels(_) => error.to_string(),
        }
    }

    /// A system error by its kind; an error the code wraps in one, by its own text.
    fn io(&self, error: &io::Error) -> String {
        if let Some(inner) = error.get_ref() {
            return self.name(inner);
        }
        let id = match error.kind() {
            io::ErrorKind::NotFound => "err-io-not-found",
            io::ErrorKind::PermissionDenied => "err-io-permission",
            io::ErrorKind::AlreadyExists => "err-io-exists",
            io::ErrorKind::IsADirectory => "err-io-is-directory",
            io::ErrorKind::NotADirectory => "err-io-not-directory",
            io::ErrorKind::StorageFull => "err-io-full",
            io::ErrorKind::ReadOnlyFilesystem => "err-io-read-only",
            _ => return error.to_string(),
        };
        self.say(id, &[])
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use merge_core::document::LabelCountError;
    use merge_core::text::Encoding;

    use super::*;

    fn write_error(kind: io::ErrorKind) -> WriteError {
        WriteError { path: PathBuf::from("out.c"), source: io::Error::from(kind) }
    }

    fn not_text(source: DecodeError) -> ResolveError {
        ResolveError::NotText { path: "a.bin".into(), term: "side 1".to_owned(), source }
    }

    /// Errors with no repository behind them, one per kind of message: plain, with a path,
    /// with counts, with a nested source and with a system error inside.
    fn samples() -> Vec<Box<dyn Error + 'static>> {
        vec![
            Box::new(MarkerError::Unclosed { line: 7 }),
            Box::new(MarkerError::MixedArity { line: 9, expected: 2, found: 3 }),
            Box::new(MarkerError::TooManySides { line: 3, sides: 17, max: 16 }),
            Box::new(MarkerError::Shape { line: 4, sides: 1, bases: 1 }),
            Box::new(DecodeError::Binary),
            Box::new(DecodeError::InvalidUtf8 { offset: 12 }),
            Box::new(not_text(DecodeError::Binary)),
            Box::new(not_text(DecodeError::InvalidUtf8 { offset: 12 })),
            Box::new(DecodeError::TooManyLines { lines: 9_000_000, limit: 8_388_608 }),
            Box::new(ShapeError { sides: 3, bases: 1 }),
            Box::new(EncodeError { encoding: Encoding::Windows1252, character: 'é', line: 2 }),
            Box::new(EncodeError { encoding: Encoding::Utf16Le, character: '\u{1F600}', line: 1 }),
            Box::new(VcsError::UnknownRevision("abc".to_owned())),
            Box::new(VcsError::NotARepository("/tmp/x".into())),
            Box::new(VcsError::ShallowHistory { path: "a.txt".into(), commit: "abc1234".into() }),
            Box::new(VcsError::BadConfig { key: "merge.conflictStyle", value: "Merge".to_owned() }),
            Box::new(SplitError::NoChange { change: 4, count: 3 }),
            Box::new(JjError::ChangedDuringWrite),
            Box::new(JjError::SeveralDivergent(vec!["kxyz".into(), "mnop".into()])),
            Box::new(JjError::CrossedChanges("kxyz".into())),
            Box::new(JjError::NotACopy { copy: "main".into(), change: "kxyz".into() }),
            Box::new(JjError::CopyDescends("abc12345".into())),
            Box::new(SemanticsError::GitInJjRepository(PathBuf::from("repo"))),
            Box::new(CannotSave::NoOutput),
            Box::new(Refused::Saving),
            Box::new(Refused::Ended),
            Box::new(CannotSave::Ended),
            Box::new(RestoreError::Version { found: JOURNAL_VERSION + 1 }),
            Box::new(RestoreError::Inputs),
            Box::new(MarkerLimitError {
                width: 262_144,
                bytes: merge_content::LimitError { actual: 1_048_580, limit: 1_048_576 },
            }),
            Box::new(SessionError::Read {
                path: PathBuf::from("in.c"),
                source: io::Error::other(DecodeError::OddUtf16Length),
            }),
            Box::new(SaveError::Encode(EncodeError {
                encoding: Encoding::Windows1252,
                character: '€',
                line: 3,
            })),
        ]
    }

    /// An error no message names, such as a library's, that quotes outside text.
    #[derive(Debug, thiserror::Error)]
    #[error("bad revset `a\u{202E}b`")]
    struct Quoting;

    #[test]
    fn hidden_characters_in_an_unnamed_error_show_as_escapes() {
        assert_eq!(describe_in(Locale::En, &Quoting), r"bad revset `a\u202eb`");
    }

    #[test]
    fn english_reads_as_each_errors_display() {
        for error in samples() {
            assert_eq!(describe_in(Locale::En, error.as_ref()), error.to_string());
        }
    }

    #[test]
    fn a_system_error_reads_by_its_kind() {
        let error = write_error(io::ErrorKind::NotFound);
        assert_eq!(
            describe_in(Locale::En, &error),
            "cannot write out.c: no such file or directory"
        );
        assert_eq!(
            describe_in(Locale::Es, &error),
            "no se puede escribir out.c: no existe el archivo o directorio"
        );
        let error = write_error(io::ErrorKind::PermissionDenied);
        assert_eq!(
            describe_in(Locale::Ja, &error),
            "out.c に書き込めません: アクセスが拒否されました"
        );
    }

    #[test]
    fn a_system_error_of_another_kind_keeps_its_own_text() {
        let error = write_error(io::ErrorKind::Interrupted);
        assert_eq!(
            describe_in(Locale::Es, &error),
            "no se puede escribir out.c: operation interrupted"
        );
    }

    #[test]
    fn an_output_in_a_missing_directory_names_the_directory() {
        let error = SessionError::OutputDir {
            path: PathBuf::from("target/out.c"),
            dir: PathBuf::from("target"),
            source: io::Error::from(io::ErrorKind::NotFound),
        };
        assert_eq!(
            describe_in(Locale::Es, &error),
            "no se puede escribir target/out.c: target: no existe el archivo o directorio"
        );
    }

    #[test]
    fn a_binary_side_of_a_conflict_names_only_its_file() {
        let binary = not_text(DecodeError::Binary);
        assert_eq!(
            describe_in(Locale::En, &binary),
            "a.bin is a binary file, so triad cannot merge it"
        );
        assert_eq!(
            describe_in(Locale::Es, &binary),
            "a.bin es un archivo binario, así que triad no puede fusionarlo"
        );
        assert_eq!(
            describe_in(Locale::En, &not_text(DecodeError::InvalidUtf8 { offset: 12 })),
            "a.bin: side 1 is not text: invalid UTF-8 at byte 12"
        );
    }

    #[test]
    fn an_error_wrapped_in_a_system_error_reads_as_itself() {
        let error = SessionError::Read {
            path: PathBuf::from("in.c"),
            source: io::Error::other(DecodeError::InvalidUtf8 { offset: 5 }),
        };
        assert_eq!(
            describe_in(Locale::Es, &error),
            "no se puede leer in.c: UTF-8 no válido en el byte 5"
        );
    }

    #[test]
    fn japanese_orders_and_counts_in_japanese() {
        assert_eq!(
            describe_in(Locale::Ja, &MarkerError::MixedArity { line: 9, expected: 2, found: 3 }),
            "9 行目: 2 面の競合の後に 3 面の競合があります"
        );
        assert_eq!(
            describe_in(Locale::Ja, &SplitError::NoChange { change: 4, count: 3 }),
            "変更 4 はありません。変更は 3 件です"
        );
    }

    #[test]
    fn spanish_names_the_kind_of_entry_and_keeps_paths_and_names() {
        let error = SaveError::Encode(EncodeError {
            encoding: Encoding::Windows1252,
            character: '€',
            line: 3,
        });
        assert_eq!(
            describe_in(Locale::Es, &error),
            "Windows-1252 no puede contener '€' (U+20AC) en la línea 3"
        );
        assert_eq!(
            describe_in(Locale::Es, &VcsError::UnknownRevision("abc".to_owned())),
            "revisión desconocida abc"
        );
    }

    #[test]
    fn a_background_load_names_its_cause_in_the_runs_language() {
        let session = LoadError::from(SessionError::SameFile { path: PathBuf::from("a.txt") });
        assert_eq!(
            describe_in(Locale::Es, &session),
            "no se puede guardar a.txt: ambos lados son este archivo, con cambios distintos"
        );
        let native = LoadError::from(NativeError::Vcs(VcsError::UnknownRevision("abc".to_owned())));
        assert_eq!(describe_in(Locale::Es, &native), "revisión desconocida abc");
    }

    #[test]
    fn a_bug_keeps_its_english_display() {
        let error =
            QueueError::Labels(LabelCountError { label_sides: 3, label_bases: 2, sides: 2 });
        assert_eq!(describe_in(Locale::Ja, &error), error.to_string());
    }
}
