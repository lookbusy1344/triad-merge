//! The session layer under both front ends: the merge semantics, repository discovery,
//! conflict loading, line origins, the recovery journal, tool installation, and reading and
//! writing a merge's files. The CLI and the GUI build on it. No GUI and no argument parser.
//! The settings and key bindings it applies live in `merge-config`.

pub mod backend;
pub mod commit_select;
pub mod converge_json;
pub mod converge_report;
pub mod diff_session;
pub mod diff_tool;
pub mod dir_diff;
pub mod edit;
pub mod edit_tree;
pub mod ending;
pub mod env;
pub mod git_select;
pub mod image;
pub mod install;
pub mod invocation;
pub mod io;
pub mod jj_config;
pub mod jj_native;
pub mod native;
pub mod origin;
pub mod own_writes;
pub mod recovery;
pub mod replay;
mod repo_path;
pub mod repository;
pub mod resolve;
pub mod route_json;
pub mod semantics;
pub mod session;
pub mod stamp;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::io::{WriteError, write_atomic, write_atomic_checked};
use camino::Utf8PathBuf;
use merge_content::{ByteLimit, LimitError};
use merge_core::boundaries::Boundaries;
use merge_core::document::{
    LabelCountError, Labels, MarkerStyle, MergeDocument, MergeOptions, Output, OutputEnding,
};
use merge_core::merge3::{Inputs, LEFT, RIGHT, Semantics};
use merge_core::text::{DecodeError, EncodeError, Encoding, Text};
use merge_syntax::boundaries::SyntaxBoundaries;
use merge_syntax::language::Language;
use vcs::VcsError;

use crate::env::Env;
use crate::invocation::{DiffFlags, MergeFiles, SemanticsFlags, Window};
use crate::repository::RunRepository;
use crate::resolve::Destination;
use crate::semantics::{Caller, Mode, SemanticsError, choose};
use merge_config::settings::Settings;

/// The application's name in the platform's directories.
pub const APPLICATION: &str = "triad";

/// The process exit codes of spec §6.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ExitCode {
    /// Output written, fully resolved. Also a printed help text.
    Resolved = 0,
    /// Output written with conflict markers. Also: `inspect` found conflicts, or
    /// `diff --inspect` found differences.
    Conflicts = 1,
    /// Cancelled; nothing written.
    Cancelled = 2,
    Error = 3,
}

impl ExitCode {
    /// The code a process exited with, if it is one of these.
    #[must_use]
    pub fn from_code(code: i32) -> Option<Self> {
        [Self::Resolved, Self::Conflicts, Self::Cancelled, Self::Error]
            .into_iter()
            .find(|&c| i32::from(c as u8) == code)
    }
}

impl From<ExitCode> for std::process::ExitCode {
    fn from(code: ExitCode) -> Self {
        Self::from(code as u8)
    }
}

/// A command line that needs a window, and the settings it runs with.
#[derive(Debug)]
pub struct WindowForm {
    pub window: Window,
    pub settings: Settings,
    /// The config file's lines that could not be used, for the window's banner.
    pub settings_errors: Vec<String>,
    /// The run's working directory, which relative paths and repository discovery start
    /// from; none when the process has none.
    pub cwd: Option<PathBuf>,
    /// The run's repository, open when a step before the window read it. The window's line
    /// origins take it, so a run opens it once.
    pub repo: RunRepository,
    /// The listing a jj-native form made before its window opened, which the window shows
    /// first; none for the other forms.
    pub listing: Option<jj_native::Listing>,
    /// The directory of the recovery journals; none for no journal.
    pub journal_dir: Option<PathBuf>,
}

/// Why a session step failed.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("cannot read {}: {source}", path.display())]
    Read { path: PathBuf, source: std::io::Error },
    #[error("{}: {source}", path.display())]
    Decode { path: PathBuf, source: DecodeError },
    #[error("cannot save {}: {source}", path.display())]
    Encode { path: PathBuf, source: EncodeError },
    #[error(transparent)]
    Labels(#[from] LabelCountError),
    #[error(transparent)]
    Markers(#[from] MarkerLimitError),
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error(transparent)]
    Semantics(#[from] SemanticsError),
    #[error(transparent)]
    JjConfig(#[from] vcs_jj::config::ConfigError),
    #[error("{}: {source}", path.display())]
    Commands { path: PathBuf, source: replay::ReplayError },
    /// A merge whose token differs from the one that `--listed-at` gives: the region numbers
    /// of the command file may name other regions.
    #[error("the merge differs from listing {token}; {}", listed_by.advice())]
    ListingChanged { token: String, listed_by: replay::ListedBy },
    /// Both sides of a diff save to one file and hold different text: neither is written.
    #[error("cannot save {}: both sides are this file, with different edits", path.display())]
    SameFile { path: PathBuf },
    /// The file holds a text that another program wrote, which the user has not seen. It is
    /// not written.
    #[error("cannot save {}: it changed on disk", path.display())]
    ChangedOnDisk { path: PathBuf },
    /// OUTPUT's directory is missing or not a directory, so no save could write it.
    #[error("cannot write {}: {}: {source}", path.display(), dir.display())]
    OutputDir { path: PathBuf, dir: PathBuf, source: std::io::Error },
}

/// The semantics, same-change rule and hunk level of a merge in the run's repository `repo`,
/// writing `output` from `cwd`; `inspect` has no output. A flag wins over the settings file. The semantics then come from the caller
/// ([`semantics::choose`]); under jj's, the other two fall back to jj's config. jj's config is
/// read only when a flag or setting leaves one of them open.
///
/// # Errors
///
/// [`SessionError::Semantics`] for git semantics in a jj repository, and
/// [`SessionError::JjConfig`] when jj's config cannot be read.
pub fn choose_semantics(
    flags: SemanticsFlags,
    settings: &Settings,
    repo: &RunRepository,
    output: Option<&Path>,
    cwd: Option<&Path>,
    env: &Env,
) -> Result<Mode, SessionError> {
    let caller = Caller::new(repo, cwd, output);
    let semantics = choose(flags.choice.unwrap_or(settings.semantics), &caller)?;
    let given =
        (flags.same_change.or(settings.same_change), flags.hunk_level.or(settings.hunk_level));
    let jj = match (given, semantics) {
        ((Some(_), Some(_)), _) | (_, Semantics::Git) => jj_config::JjMerge::default(),
        (_, Semantics::Jj) => jj_config::merge_config(env, caller.jj_root())?,
    };
    let mode = Mode {
        semantics,
        same_change: given.0.or(jj.same_change).unwrap_or_default(),
        hunk_level: given.1.or(jj.hunk_level).unwrap_or_default(),
    };
    tracing::debug!(?caller, ?mode, "chose the merge semantics");
    Ok(mode)
}

/// [`choose_semantics`] and [`choose_marker_style`], set in `options`: the one step that
/// settles a merge's semantics before its window opens or its headless run starts.
///
/// # Errors
///
/// As [`choose_semantics`].
pub fn apply_semantics(
    options: &mut MergeOptions,
    flags: SemanticsFlags,
    settings: &Settings,
    repo: &mut RunRepository,
    output: Option<&Path>,
    cwd: Option<&Path>,
    env: &Env,
) -> Result<(), SessionError> {
    let Mode { semantics, same_change, hunk_level } =
        choose_semantics(flags, settings, repo, output, cwd, env)?;
    options.semantics = semantics;
    options.same_change = same_change;
    options.hunk_level = hunk_level;
    options.marker_style = choose_marker_style(semantics, settings, repo);
    Ok(())
}

/// What a window that opens a merge of its own settles it by: the run's settings and
/// environment, as `resolve` takes them. Copies share the settings.
#[derive(Debug, Clone, Default)]
pub struct MergeRules {
    settings: Arc<Settings>,
    env: Env,
}

impl MergeRules {
    #[must_use]
    pub fn new(settings: Settings, env: Env) -> Self {
        Self { settings: Arc::new(settings), env }
    }

    /// The options of `resolve FILE` run from `cwd`, without flags, in `repo`.
    ///
    /// # Errors
    ///
    /// As [`apply_semantics`].
    pub fn options(
        &self,
        repo: &mut RunRepository,
        cwd: &Path,
        file: &Path,
    ) -> Result<MergeOptions, SessionError> {
        let settings = self.settings.as_ref();
        let mut options = DiffFlags::default().merge_options(settings, &MergeOptions::default());
        let flags = SemanticsFlags::default();
        apply_semantics(&mut options, flags, settings, repo, Some(file), Some(cwd), &self.env)?;
        Ok(options)
    }
}

/// The markers of a merge under `semantics` ([`semantics::marker_style`]), with the style
/// the run's repository's config sets ([`vcs::Repository::conflict_style`]): git's
/// `merge.conflictStyle`. Only git's semantics read it, and they never run in a jj
/// repository. The repository stays open for the steps after.
#[must_use]
pub fn choose_marker_style(
    semantics: Semantics,
    settings: &Settings,
    repo: &mut RunRepository,
) -> MarkerStyle {
    semantics::marker_style(semantics, settings.conflict_style, || {
        repo.kind()?;
        repo.require()
            .and_then(vcs::Repository::conflict_style)
            .inspect_err(|error| {
                tracing::warn!(%error, "the conflict style is unread; the markers are diff3");
            })
            .ok()?
    })
}

/// The platform cache directory's journal folder (spec §6.2).
#[must_use]
pub fn journal_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", APPLICATION).map(|dirs| dirs.cache_dir().join("journal"))
}

/// A merge's language (spec §4.3): the one its names give, else the one the first line of
/// a side, then of a base, names.
#[must_use]
pub fn language(names: Option<Language>, inputs: &Inputs) -> Option<Language> {
    names.or_else(|| {
        Language::of_scripts(inputs.sides().iter().chain(inputs.bases()).map(Text::content))
    })
}

/// The conflict markers of a merge would take more bytes than one input may hold. Their
/// width grows with the inputs' longest marker-like line (spec §4.4), so a line of
/// `<` repeated past half the limit would otherwise multiply into every conflict.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "conflict markers {width} characters wide would take {} bytes, past the {} MiB limit ({})",
    .bytes.actual,
    .bytes.mib(),
    merge_content::KEY
)]
pub struct MarkerLimitError {
    /// The markers' width in characters.
    pub width: usize,
    /// The bytes every conflict's markers take ([`MergeDocument::marker_bytes`]), and the
    /// limit.
    pub bytes: LimitError,
}

/// Why a merge's inputs did not open as a document.
#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error(transparent)]
    Labels(#[from] LabelCountError),
    #[error(transparent)]
    Markers(#[from] MarkerLimitError),
}

impl From<DocumentError> for SessionError {
    fn from(error: DocumentError) -> Self {
        match error {
            DocumentError::Labels(error) => Self::Labels(error),
            DocumentError::Markers(error) => Self::Markers(error),
        }
    }
}

/// `inputs` aligned under `options`, with the syntax boundaries of the merge's [`language`].
/// The markers of all its conflicts together may take as many bytes as one input may: with
/// the inputs, the output stays within the limit once per input and once more.
pub(crate) fn align(
    inputs: Inputs,
    options: MergeOptions,
    labels: Labels,
    names: Option<Language>,
    limit: ByteLimit,
) -> Result<MergeDocument, DocumentError> {
    let boundaries = language(names, &inputs).map(SyntaxBoundaries::new);
    let doc = MergeDocument::new_bounded(
        inputs,
        options,
        labels,
        boundaries.as_ref().map(|b| b as &dyn Boundaries),
    )?;
    check_markers(&doc, limit)?;
    Ok(doc)
}

/// Refuse `doc` when its markers take more than `limit` ([`MarkerLimitError`]): a merge
/// opened here is checked, and a document rebuilt elsewhere, such as a journal's replay
/// under the options it recorded, is checked through this.
///
/// # Errors
///
/// [`MarkerLimitError`] when the markers take more than `limit`.
pub fn check_markers(doc: &MergeDocument, limit: ByteLimit) -> Result<(), MarkerLimitError> {
    limit
        .check(doc.marker_bytes())
        .map_err(|bytes| MarkerLimitError { width: doc.marker_length(), bytes })
}

/// Read and decode the inputs, each within `limit`, and align them, with the syntax
/// boundaries of the language the names give, else the inputs' first lines, when the
/// options turn them on (spec §4.3).
///
/// # Errors
///
/// [`SessionError`] when an input cannot be read or decoded, or the labels do not fit.
pub fn load(
    files: &MergeFiles,
    options: MergeOptions,
    labels: Labels,
    names: Option<Language>,
    limit: ByteLimit,
) -> Result<MergeDocument, SessionError> {
    let base = read_text(&files.base, limit)?;
    let left = read_text(&files.left, limit)?;
    let right = read_text(&files.right, limit)?;
    Ok(align(Inputs::three_way(base, left, right), options, labels, names, limit)?)
}

/// Why a save of a conflict the VCS holds failed (spec §6.2, §7.4).
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The output encoding cannot hold a character of the result: nothing was written, and
    /// nothing recorded.
    #[error(transparent)]
    Encode(#[from] EncodeError),
    /// Nothing was written, and nothing recorded.
    #[error(transparent)]
    Write(#[from] WriteError),
    /// The output is written, ending the merge with `code`, but the repository did not
    /// record the save. [`resolve::Record::resave`] records it again without writing.
    #[error("{path} is written, but the repository did not record the save: {source}")]
    Record {
        /// The conflicted path, relative to the repository root.
        path: Utf8PathBuf,
        code: ExitCode,
        #[source]
        source: VcsError,
    },
    /// The save deletes the file, but the conflict changed outside triad, the file holds content
    /// that the repository does not, or the repository cannot be read: the file stays.
    #[error("cannot write {path}: {source}")]
    Delete {
        /// The conflicted path, relative to the repository root.
        path: Utf8PathBuf,
        #[source]
        source: VcsError,
    },
    /// The repository refused the result for a jj commit's conflict: nothing was written.
    #[error("cannot write {path} into its commit: {source}")]
    Commit {
        /// The conflicted path, relative to the repository root.
        path: Utf8PathBuf,
        #[source]
        source: VcsError,
    },
}

/// What a save wrote: the merge's exit code, and what the repository did with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub code: ExitCode,
    pub recorded: Recorded,
}

/// What the repository did with a written save (spec §7.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// The repository holds the save, or has nothing of it to hold.
    Held,
    /// jj holds the save in its commit, but could not check out the working copy after it:
    /// the working copy is stale. `jj workspace update-stale` updates it.
    StaleWorkingCopy,
    /// The conflict changed outside triad since it loaded, so the repository is left as it
    /// is: git's index after `git add`, `git merge --abort`, a commit or a new conflict.
    LeftAlone,
}

impl Recorded {
    fn of(record: vcs::SaveRecord) -> Self {
        match record {
            vcs::SaveRecord::Recorded => Self::Held,
            vcs::SaveRecord::LeftAlone => Self::LeftAlone,
        }
    }
}

/// The result in the output encoding, with conflict markers for unresolved regions and line
/// endings made as asked, and the exit code that goes with it. It holds no borrow of its
/// document, so a thread of its own can write it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedOutput {
    bytes: Vec<u8>,
    code: ExitCode,
    /// The result's text is empty. A byte order mark may still fill `bytes`.
    empty: bool,
    /// The side a selection takes the file itself from (`FileChange`).
    file: usize,
}

impl EncodedOutput {
    /// `document`'s result as a save writes it, its line endings made as `ending` says.
    ///
    /// # Errors
    ///
    /// [`EncodeError`] when the output encoding cannot hold a character of the result.
    pub fn new(document: &MergeDocument, ending: OutputEnding) -> Result<Self, EncodeError> {
        let encoding = document.output_encoding();
        let (text, code) = match document.output_with(ending) {
            Output::Resolved(text) => (text, ExitCode::Resolved),
            Output::Conflicted(text) => (text, ExitCode::Conflicts),
        };
        let empty = text.is_empty();
        // UTF-8 without a mark encodes as the text's own bytes: take them, not a copy.
        let encoded = match encoding.encode(&text)? {
            Cow::Owned(bytes) => Some(bytes),
            Cow::Borrowed(_) => None,
        };
        let bytes = encoded.unwrap_or_else(|| text.into_bytes());
        let file = if document.file_kept() == Some(false) { LEFT } else { RIGHT };
        Ok(Self { bytes, code, empty, file })
    }

    /// The bytes a save writes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The exit code a save of this output ends the merge with.
    #[must_use]
    pub fn code(&self) -> ExitCode {
        self.code
    }

    /// Whether the result is resolved and holds no text.
    fn resolved_empty(&self) -> bool {
        self.empty && self.code == ExitCode::Resolved
    }

    /// Write the bytes to `output` atomically, and nothing else.
    ///
    /// # Errors
    ///
    /// [`WriteError`] when `output` cannot be written; it is then unchanged.
    pub fn write(&self, output: &Path) -> Result<ExitCode, WriteError> {
        write_atomic(output, &self.bytes)?;
        let resolved = self.code == ExitCode::Resolved;
        tracing::info!(output = %output.display(), resolved, "wrote the merge");
        Ok(self.code)
    }

    /// Save to `destination`. A file is written, then the save is recorded in the
    /// repository when the destination names the conflict there (spec §7.4): through `run`,
    /// the run's repository, which then reads at the save's operation, or without one in the
    /// conflict's repository opened afresh. A jj commit's conflict takes the bytes into the
    /// commit, and `run` plays no part. Where a side of the conflict deleted the file, a
    /// resolved result without text removes it.
    ///
    /// # Errors
    ///
    /// [`SaveError::Write`] when the file cannot be written; it is then unchanged and nothing
    /// is recorded. [`SaveError::Record`] when the file is written but the repository
    /// refuses the record, or `run` holds another repository than the conflict's.
    /// [`SaveError::Delete`] when the result deletes the file, but the conflict changed
    /// outside triad or the file holds content that the repository does not: the file and the
    /// conflict are then unchanged.
    /// [`SaveError::Commit`] when the repository refuses the result for the commit.
    pub fn save(
        &self,
        destination: &Destination,
        run: Option<&mut RunRepository>,
    ) -> Result<Written, SaveError> {
        let (path, record) = match destination {
            Destination::File { path, record } => (path, record),
            Destination::Selection(target) => {
                target.write(self)?;
                return Ok(Written { code: self.code, recorded: Recorded::Held });
            }
            Destination::Commit(commit) => {
                const WRITE: bool = false;
                let rewrite = commit.write(&self.bytes, WRITE).map_err(|source| {
                    SaveError::Commit { path: commit.path().to_owned(), source }
                })?;
                let recorded =
                    if rewrite.stale { Recorded::StaleWorkingCopy } else { Recorded::Held };
                return Ok(Written { code: self.code, recorded });
            }
        };
        let Some(record) = record else {
            return Ok(Written { code: self.write(path)?, recorded: Recorded::Held });
        };
        let code = if record.deletes(self) {
            record.delete(path)?;
            tracing::info!(output = %path.display(), "removed the file");
            self.code
        } else {
            let code = self.write(path)?;
            record.wrote(&self.bytes);
            code
        };
        let recorded = match run {
            Some(run) => record.saved_in(run, code),
            None => record.saved(code),
        }
        .map_err(|source| record.unrecorded(code, source))?;
        Ok(Written { code, recorded })
    }
}

/// Write `chunks`, pieces of one text split at `char` boundaries such as a rope's, to `path`
/// in `encoding` with its byte order mark, as [`write_atomic`] does. No piece is copied
/// into one string first. `before_replace` runs between the write of the temporary file and
/// its rename over `path`.
///
/// # Errors
///
/// [`SessionError::Encode`] when `encoding` cannot hold a character of the text,
/// [`SessionError::Write`] when `path` cannot be written, and the error `before_replace`
/// returns. `path` is then unchanged.
pub(crate) fn save_text<'t, C>(
    path: &Path,
    encoding: Encoding,
    chunks: C,
    before_replace: &dyn Fn() -> Result<(), SessionError>,
) -> Result<(), SessionError>
where
    C: IntoIterator<Item = &'t str> + Clone,
{
    encoding
        .holds(chunks.clone())
        .map_err(|source| SessionError::Encode { path: path.to_owned(), source })?;
    write_atomic_checked(path, before_replace, |out| {
        out.write_all(encoding.bom())?;
        chunks.into_iter().try_for_each(|chunk| {
            // `holds` checked every character, so this encodes; an error stays typed.
            let bytes = encoding.encode_chunk(chunk).map_err(std::io::Error::other)?;
            out.write_all(&bytes)
        })
    })?;
    tracing::info!(path = %path.display(), "saved");
    Ok(())
}

/// `bytes`, read within `limit`, as text of at most its number of lines
/// ([`ByteLimit::max_lines`]).
///
/// # Errors
///
/// As [`Text::decode_within`].
pub(crate) fn decode_text(bytes: Vec<u8>, limit: ByteLimit) -> Result<Text, DecodeError> {
    Text::decode_within(bytes, limit.max_lines())
}

/// Read and decode one input of at most `limit` bytes.
///
/// # Errors
///
/// [`SessionError::Read`] when the file cannot be read or passes `limit`,
/// [`SessionError::Decode`] when it is binary or not valid text.
pub fn read_text(path: &Path, limit: ByteLimit) -> Result<Text, SessionError> {
    let bytes = read_bytes(path, limit)?;
    decode_text(bytes, limit)
        .map_err(|source| SessionError::Decode { path: path.to_owned(), source })
}

/// The bytes of the file at `path`, at most `limit` of them.
///
/// # Errors
///
/// [`SessionError::Read`] when the file cannot be read or passes `limit`.
pub fn read_bytes(path: &Path, limit: ByteLimit) -> Result<Vec<u8>, SessionError> {
    limit.read_file(path).map_err(|source| SessionError::Read { path: path.to_owned(), source })
}

/// Check that `output`'s directory exists, so a merge refuses an output no save could write
/// before it opens (spec §6.2). A bare file name lies in the working directory.
///
/// # Errors
///
/// [`SessionError::OutputDir`] when the directory is missing, cannot be read, or is not a
/// directory.
pub fn check_output_dir(output: &Path) -> Result<(), SessionError> {
    let dir = output.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let error =
        |source| SessionError::OutputDir { path: output.to_owned(), dir: dir.to_owned(), source };
    let metadata = std::fs::metadata(dir).map_err(error)?;
    if metadata.is_dir() { Ok(()) } else { Err(error(std::io::ErrorKind::NotADirectory.into())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Text {
        Text::decode(s.as_bytes().to_vec()).expect("decodes")
    }

    /// 256 MiB is 268,435,456 bytes, one line for each 32 of them.
    const DEFAULT_MAX_LINES: usize = 8_388_608;

    #[test]
    fn a_file_past_the_line_limit_is_refused_and_one_at_it_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        let read = |lines: usize| {
            std::fs::write(&path, "\n".repeat(lines)).unwrap();
            read_text(&path, ByteLimit::DEFAULT)
        };
        assert_eq!(read(DEFAULT_MAX_LINES).unwrap().line_count(), DEFAULT_MAX_LINES);
        let error = read(DEFAULT_MAX_LINES + 1).unwrap_err();
        assert!(
            matches!(
                &error,
                SessionError::Decode {
                    path: at,
                    source: DecodeError::TooManyLines { lines: 8_388_609, limit: DEFAULT_MAX_LINES },
                } if *at == path
            ),
            "{error:?}"
        );
    }

    #[test]
    fn the_names_language_wins_over_the_inputs_shebang() {
        let inputs = Inputs::three_way(text("#!/bin/sh\n"), text("#!/bin/sh\n"), text("a\n"));
        assert_eq!(language(Some(Language::Rust), &inputs), Some(Language::Rust));
        assert_eq!(language(None, &inputs), Some(Language::Bash));
    }

    #[test]
    fn the_sides_shebangs_count_before_the_bases() {
        let python = "#!/usr/bin/env python3\n";
        let inputs = Inputs::three_way(text("#!/bin/sh\n"), text("a\n"), text(python));
        assert_eq!(language(None, &inputs), Some(Language::Python));
        let inputs = Inputs::three_way(text("#!/bin/sh\n"), text("a\n"), text("b\n"));
        assert_eq!(language(None, &inputs), Some(Language::Bash));
        let inputs = Inputs::three_way(text("a\n"), text("b\n"), text(""));
        assert_eq!(language(None, &inputs), None);
    }

    #[test]
    fn a_load_without_a_named_language_bounds_the_merge_by_the_inputs_shebang() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, body: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\nf() {{\n{body}}}\n")).unwrap();
            path
        };
        let files = MergeFiles {
            base: write("BASE", "    a\n"),
            left: write("LEFT", "    p && {\n        b\n    }\n    c\n"),
            right: write("RIGHT", "    q || {\n        d\n    }\n    e\n"),
        };
        let options = MergeOptions {
            refine: merge_core::merge3::Refine::Deep,
            syntax_boundaries: true,
            ..MergeOptions::default()
        };
        let doc = load(&files, options, Labels::none(), None, ByteLimit::DEFAULT).unwrap();
        // Unchanged, conflict, unchanged: the shared `}` stays inside the conflict. As plain
        // text it splits off between two conflicts, in five regions.
        assert_eq!(doc.regions().len(), 3);
    }

    /// A merge whose left input opens with a run of `run` `<`, under a 1 MiB limit: its
    /// markers are `run + 1` wide.
    fn load_with_run(run: usize) -> Result<MergeDocument, SessionError> {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, body: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, body).unwrap();
            path
        };
        let files = MergeFiles {
            base: write("BASE", "a\n"),
            left: write("LEFT", &format!("{}\n", "<".repeat(run))),
            right: write("RIGHT", "b\n"),
        };
        let limit = ByteLimit::from_mib(1).unwrap();
        load(&files, MergeOptions::default(), Labels::none(), None, limit)
    }

    #[test]
    fn markers_up_to_one_files_limit_load_and_past_it_are_refused() {
        // Four bare marker lines and their newlines: 4 × 262_143 + 4 = 1 MiB.
        const AT_LIMIT: usize = 262_142;
        let doc = load_with_run(AT_LIMIT).expect("markers of 1 MiB fit");
        assert_eq!(doc.marker_bytes(), 1_048_576);
        match load_with_run(AT_LIMIT + 1) {
            Err(SessionError::Markers(error)) => assert_eq!(
                error,
                MarkerLimitError {
                    width: 262_144,
                    bytes: LimitError { actual: 1_048_580, limit: 1_048_576 }
                }
            ),
            other => panic!("expected a marker limit error, got {other:?}"),
        }
    }

    /// Lines of `é\n`, more than one rope chunk holds.
    const LINES: usize = 3000;

    #[test]
    fn a_text_is_saved_chunk_by_chunk_after_its_byte_order_mark() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.txt");
        save_text(&path, Encoding::Utf16LeBom, std::iter::repeat_n("é\n", LINES), &|| Ok(()))
            .unwrap();
        // `é\n` is E9 00 0A 00 in UTF-16LE.
        let expected = [&[0xFF, 0xFE][..], &[0xE9, 0x00, 0x0A, 0x00].repeat(LINES)].concat();
        assert_eq!(std::fs::read(&path).unwrap(), expected);
        save_text(&path, Encoding::Utf8Bom, ["a", "é\n"], &|| Ok(())).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [0xEF, 0xBB, 0xBF, b'a', 0xC3, 0xA9, b'\n']);
    }

    #[test]
    fn a_windows_1252_text_saves_one_byte_per_character() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.txt");
        save_text(&path, Encoding::Windows1252, ["caf", "é \u{201C}q\u{201D}\n"], &|| Ok(()))
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"caf\xE9 \x93q\x94\n");
    }

    #[test]
    fn a_character_the_encoding_cannot_hold_refuses_the_save_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.txt");
        std::fs::write(&path, b"before\n").unwrap();
        // `ł` sits on line 3, in the third chunk.
        let error =
            save_text(&path, Encoding::Windows1252, ["a\n", "b\n", "Zdzisław\n"], &|| Ok(()))
                .expect_err("Windows-1252 has no byte for `ł`");
        assert!(
            matches!(&error, SessionError::Encode { path: p, source }
            if *p == path
                && *source
                    == EncodeError {
                        encoding: Encoding::Windows1252,
                        character: 'ł',
                        line: 3,
                    }),
            "{error:?}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"before\n");
    }

    #[test]
    fn a_text_saved_into_a_missing_directory_names_the_path_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing").join("out.txt");
        match save_text(&path, Encoding::Utf8, ["a\n"], &|| Ok(())) {
            Err(SessionError::Write(WriteError { path: named, .. })) => assert_eq!(named, path),
            other => panic!("expected a write error, got {other:?}"),
        }
        assert!(!dir.path().join("missing").exists());
    }

    fn fixture(case: &str, file: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/core").join(case).join(file)
    }

    fn files(case: &str) -> MergeFiles {
        MergeFiles {
            base: fixture(case, "base"),
            left: fixture(case, "left"),
            right: fixture(case, "right"),
        }
    }

    #[test]
    fn load_gives_the_automatic_merge() {
        let doc = fixture_doc("clean-merge");
        assert_eq!(doc.output(), Output::Resolved("A\nb\nC\n".to_owned()));
    }

    /// The directory error `check_output_dir` gives for `output`.
    fn output_dir_error(output: &Path) -> (PathBuf, std::io::ErrorKind) {
        match check_output_dir(output).expect_err("the directory cannot hold the output") {
            SessionError::OutputDir { path, dir, source } => {
                assert_eq!(path, output);
                (dir, source.kind())
            }
            other => panic!("an output directory error, got {other:?}"),
        }
    }

    #[test]
    fn an_output_in_a_missing_directory_is_rejected() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let missing = tmp.path().join("missing");
        let output = missing.join("out.txt");
        assert_eq!(output_dir_error(&output), (missing, std::io::ErrorKind::NotFound));
    }

    #[test]
    fn an_output_under_a_file_is_rejected() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("file");
        std::fs::write(&file, "x").expect("write");
        let output = file.join("out.txt");
        assert_eq!(output_dir_error(&output), (file, std::io::ErrorKind::NotADirectory));
    }

    #[test]
    fn a_new_output_in_an_existing_directory_is_accepted() {
        let tmp = tempfile::tempdir().expect("tempdir");
        check_output_dir(&tmp.path().join("new.txt")).expect("the directory exists");
    }

    #[test]
    fn a_bare_output_name_lies_in_the_working_directory() {
        check_output_dir(Path::new("new.txt")).expect("the working directory exists");
    }

    #[test]
    fn load_names_the_file_it_cannot_read() {
        use merge_core::document::{Labels, MergeOptions};

        let mut files = files("clean-merge");
        files.right = fixture("clean-merge", "missing");
        let error = load(&files, MergeOptions::default(), Labels::none(), None, ByteLimit::DEFAULT)
            .expect_err("right is missing");
        assert!(
            matches!(&error, SessionError::Read { path, source }
                if *path == files.right && source.kind() == std::io::ErrorKind::NotFound),
            "{error:?}"
        );
    }

    /// The fixture `name` loaded with the default options and no labels.
    fn fixture_doc(name: &str) -> MergeDocument {
        use merge_core::document::{Labels, MergeOptions};
        load(&files(name), MergeOptions::default(), Labels::none(), None, ByteLimit::DEFAULT)
            .expect("the fixture loads")
    }

    #[test]
    fn save_writes_the_markers_and_gives_exit_1_for_a_conflict() {
        let doc = fixture_doc("conflict-bare-markers");
        let tmp = tempfile::tempdir().expect("tempdir");
        let output = tmp.path().join("out");
        assert_eq!(
            EncodedOutput::new(&doc, OutputEnding::Keep).unwrap().write(&output).expect("written"),
            ExitCode::Conflicts
        );
        assert_eq!(
            std::fs::read(&output).expect("output"),
            b"a\n<<<<<<<\nL\n|||||||\nb\n=======\nR\n>>>>>>>\nc\n"
        );
    }

    #[test]
    fn save_converts_line_endings_in_the_output_encoding() {
        let doc = fixture_doc("conflict-bare-markers");
        let tmp = tempfile::tempdir().expect("tempdir");
        let output = tmp.path().join("out");
        assert_eq!(
            EncodedOutput::new(&doc, OutputEnding::CrLf).unwrap().write(&output).expect("written"),
            ExitCode::Conflicts
        );
        assert_eq!(
            std::fs::read(&output).expect("output"),
            b"a\r\n<<<<<<<\r\nL\r\n|||||||\r\nb\r\n=======\r\nR\r\n>>>>>>>\r\nc\r\n"
        );
    }

    #[test]
    fn save_gives_exit_0_when_resolved_and_names_a_path_it_cannot_write() {
        let doc = fixture_doc("clean-merge");
        let tmp = tempfile::tempdir().expect("tempdir");
        let output = tmp.path().join("out");
        assert_eq!(
            EncodedOutput::new(&doc, OutputEnding::Keep).unwrap().write(&output).expect("written"),
            ExitCode::Resolved
        );
        assert_eq!(std::fs::read(&output).expect("output"), b"A\nb\nC\n");
        let missing = tmp.path().join("no-such-dir").join("out");
        let error = EncodedOutput::new(&doc, OutputEnding::Keep)
            .unwrap()
            .write(&missing)
            .expect_err("no directory");
        assert!(matches!(&error, WriteError { path, .. } if *path == missing), "{error:?}");
    }

    #[test]
    fn an_encoded_output_outlives_its_document_and_writes_as_save_does() {
        let doc = fixture_doc("conflict-bare-markers");
        let encoded = EncodedOutput::new(&doc, OutputEnding::CrLf).unwrap();
        drop(doc);
        let tmp = tempfile::tempdir().expect("tempdir");
        let output = tmp.path().join("out");
        assert_eq!(encoded.write(&output).expect("written"), ExitCode::Conflicts);
        assert_eq!(
            std::fs::read(&output).expect("output"),
            b"a\r\n<<<<<<<\r\nL\r\n|||||||\r\nb\r\n=======\r\nR\r\n>>>>>>>\r\nc\r\n"
        );
        let missing = tmp.path().join("no-such-dir").join("out");
        let error = encoded.write(&missing).expect_err("no directory");
        assert!(matches!(&error, WriteError { path, .. } if *path == missing), "{error:?}");
    }

    #[test]
    fn a_stray_byte_in_one_input_leaves_the_others_bytes_unchanged() {
        // Left adds a line holding the byte FF, which is not UTF-8; right changes line 1.
        // `café` stays C3 A9 in the output, as git's byte-level merge keeps it.
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let files = MergeFiles {
            base: write("base", b"a\nb\ncaf\xC3\xA9\nz\n"),
            left: write("left", b"a\nb\ncaf\xC3\xA9\nz\n\xFF\n"),
            right: write("right", b"A\nb\ncaf\xC3\xA9\nz\n"),
        };
        let doc = load(&files, MergeOptions::default(), Labels::none(), None, ByteLimit::DEFAULT)
            .unwrap();
        let encoded = EncodedOutput::new(&doc, OutputEnding::Keep).unwrap();
        assert_eq!(encoded.code(), ExitCode::Resolved);
        assert_eq!(encoded.bytes(), b"A\nb\ncaf\xC3\xA9\nz\n\xFF\n");
    }

    #[test]
    fn an_encoded_resolved_output_gives_exit_0() {
        let doc = fixture_doc("clean-merge");
        let tmp = tempfile::tempdir().expect("tempdir");
        let output = tmp.path().join("out");
        let encoded = EncodedOutput::new(&doc, OutputEnding::Keep).unwrap();
        assert_eq!(encoded.write(&output).expect("written"), ExitCode::Resolved);
        assert_eq!(std::fs::read(&output).expect("output"), b"A\nb\nC\n");
    }

    #[test]
    fn process_codes_map_back_to_exit_codes() {
        let codes: Vec<Option<ExitCode>> = (-1..=4).map(ExitCode::from_code).collect();
        assert_eq!(
            codes,
            [
                None,
                Some(ExitCode::Resolved),
                Some(ExitCode::Conflicts),
                Some(ExitCode::Cancelled),
                Some(ExitCode::Error),
                None
            ]
        );
    }

    #[test]
    fn exit_codes_follow_the_spec() {
        let codes = [ExitCode::Resolved, ExitCode::Conflicts, ExitCode::Cancelled, ExitCode::Error]
            .map(|c| c as u8);
        assert_eq!(codes, [0, 1, 2, 3]);
    }
}
