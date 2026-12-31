//! `edit LEFT_DIR RIGHT_DIR OUTPUT_DIR`: the changes between two trees, each kept or dropped in
//! OUTPUT, as jj runs a diff editor once for a whole change (spec §6.1, §7.1).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use camino::Utf8Path;
use merge_content::ByteLimit;
use merge_core::document::{Command, FileChange, Labels, MergeDocument, Start};
use merge_core::journal::{InputHasher, InputHashes, Journal, RestoreError};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use vcs::VcsError;
/// The refusal of a sparse index, which git's listings cannot read.
pub use vcs_git::select::SparseIndex;
use vcs_git::select::{IndexSave, Pick, SelectError};

use crate::commit_select::CommitSink;
use crate::dir_diff::{self, DirDiffError};
use crate::edit::{self, Bits, Chosen, Lines, OnDisk, Target, Version};
use crate::invocation::Edit;
use crate::io::{ModeReader, WriteError};
use crate::origin::jj_diff_copy;
use crate::repo_path::PathError;
use crate::{RIGHT, SessionError};

/// The file jj writes into the trees after a change to say what the command does. jj removes
/// it before it reads the result.
const JJ_INSTRUCTIONS: &str = "JJ-INSTRUCTIONS";
/// How the paragraphs start that jj puts first in the note when it passes three directories.
/// They explain the panes of a tool that opens all three, which triad does not.
const JJ_PANE_NOTES: [&str; 2] =
    ["Please make your edits in this pane.", "You are using the experimental 3-pane diff editor"];
/// Between two paragraphs of the note.
const PARAGRAPH: &str = "\n\n";
/// The opening lines jj puts in the two panes when it supplies a separate output tree.
const JJ_RIGHT_NOTE: &[u8] =
    b"The content of this pane should NOT be edited. Any edits will be\nlost.\n\n";
const JJ_OUTPUT_NOTE: &[u8] = b"Please make your edits in this pane.\n\n";
/// The introductions jj uses when its right tree is also its output tree.
const JJ_TWO_PANE_NOTES: &[&[u8]] = &[
    b"You are editing changes in: ",
    b"You are moving changes from: ",
    b"You are restoring changes from: ",
    b"You are selecting changes from: ",
    b"You are splitting a commit into two: ",
    b"You are splitting the working-copy commit: ",
];

/// What becomes of an entry nothing is chosen for.
const KEPT: Chosen = Chosen::Side(RIGHT);

#[derive(Debug, thiserror::Error)]
pub enum TreeError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Directories(DirDiffError),
    #[error(transparent)]
    Write(#[from] WriteError),
    /// The selection keeps a file or link, and a path that needs a directory in its place.
    #[error("cannot keep both {file} and {below}: {file} would be a file and a directory")]
    Overlap { file: String, below: String },
    #[error(transparent)]
    Vcs(#[from] VcsError),
    /// Another program changed a path in git's index since the window read it.
    #[error("{0} changed in git's index since triad read it; nothing is written")]
    IndexChanged(PathBuf),
    /// Another program committed a path, or moved git's `HEAD`, since the window read it.
    #[error("{0} changed in git's HEAD since triad read it; nothing is written")]
    HeadChanged(PathBuf),
    /// Another program changed a file since the window read it.
    #[error("{0} changed on disk since triad read it; nothing is written")]
    FileChanged(PathBuf),
    /// Another program changed a file after the save wrote others.
    #[error("{0} changed on disk during the save and is not written; files before it are")]
    ChangedInSave(PathBuf),
    /// A path given to a command that reads the working tree, below a symbolic link there.
    #[error("{} is behind the symbolic link {}", .path.display(), .link.display())]
    BehindLink { path: PathBuf, link: PathBuf },
    /// Changes whose token differs from the one that `--listed-at` gives: the region numbers
    /// of the command file may name other changes.
    #[error(
        "the changes differ from listing {token}; run {command} --inspect again with the same paths"
    )]
    ListingChanged { command: &'static str, token: String },
    /// A command that writes git's index, in a jj repository.
    #[error("{command} needs a git repository; in a jj repository, use {instead}")]
    NeedsGit { command: &'static str, instead: &'static str },
    /// A command that writes jj commits, in a git repository.
    #[error("{command} needs a jj repository")]
    NeedsJj { command: &'static str },
}

impl TreeError {
    /// Whether the save that failed may have written some of its paths.
    #[must_use]
    pub fn partly_written(&self) -> bool {
        matches!(self, Self::Write(_) | Self::ChangedInSave(_))
    }
}

impl From<SelectError> for TreeError {
    fn from(error: SelectError) -> Self {
        match error {
            SelectError::Vcs(error) => Self::Vcs(error),
            SelectError::Changed(path) => Self::IndexChanged(path.into()),
            SelectError::HeadChanged(path) => Self::HeadChanged(path.into()),
            SelectError::Overlap { file, below } => {
                Self::Overlap { file: file.into_string(), below: below.into_string() }
            }
        }
    }
}

impl From<PathError> for TreeError {
    fn from(error: PathError) -> Self {
        match error {
            PathError::Vcs(error) => Self::Vcs(error),
            PathError::Read { path, source } => SessionError::Read { path, source }.into(),
        }
    }
}

impl From<DirDiffError> for TreeError {
    /// [`SessionError::Read`] says why a read failed, which [`DirDiffError::Read`] leaves to
    /// its source.
    fn from(error: DirDiffError) -> Self {
        match error {
            DirDiffError::Read { path, source } => SessionError::Read { path, source }.into(),
            error => Self::Directories(error),
        }
    }
}

/// Whether `edit` names two trees. File by file, jj passes a directory on both sides for a
/// path neither tree holds as a file, such as a submodule: that is one path.
#[must_use]
pub fn is_tree(edit: &Edit, cwd: &Path) -> bool {
    let is_dir = |path: &Path| path.symlink_metadata().is_ok_and(|found| found.is_dir());
    let one_path = jj_diff_copy(&edit.output, cwd).is_some_and(|path| !path.as_os_str().is_empty());
    is_dir(&edit.left) && is_dir(&edit.right) && !one_path
}

/// A command on one entry of a tree, as the recovery journal holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The entry's index, which the trees' hash fixes.
    pub entry: usize,
    pub command: Command,
}

/// What a journal on a tree checks besides the files. The entries' documents are not built to
/// hash them, so the version of triad stands in for how each one aligns.
#[must_use]
pub fn start() -> Start {
    Start {
        options: edit::options(FileChange::None),
        alignment: format!("triad {}", env!("CARGO_PKG_VERSION")),
    }
}

/// A path that differs between the trees.
#[derive(Debug)]
pub struct Entry {
    path: PathBuf,
    target: Target,
}

impl Entry {
    /// The path below each tree.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What is at the path before the change and after it.
    #[must_use]
    pub fn versions(&self) -> &[Version; 2] {
        self.target.versions()
    }

    /// Whether the path is kept or dropped whole, having no lines to choose from.
    #[must_use]
    pub fn whole(&self) -> bool {
        self.target.whole()
    }

    /// What a save of `chosen` puts at the path.
    pub(crate) fn pick(&self, chosen: &Chosen) -> Result<Pick, SessionError> {
        self.target.pick(chosen)
    }

    /// Whether the file of the version on `side` is executable, or of the other version when
    /// that side has no file.
    pub(crate) fn executable(&self, side: usize) -> bool {
        let versions = self.versions();
        let bit = |side: usize| versions[side].executable();
        bit(side).or_else(|| bit(1 - side)).unwrap_or_default()
    }

    /// The path as the repository names it.
    pub(crate) fn git_path(&self) -> Result<&Utf8Path, VcsError> {
        Utf8Path::from_path(&self.path).ok_or_else(|| VcsError::NotUtf8(self.path.clone()))
    }

    #[must_use]
    pub fn change(&self) -> Change {
        match self.versions() {
            [Version::Absent, _] => Change::Added,
            [_, Version::Absent] => Change::Deleted,
            _ => Change::Modified,
        }
    }
}

/// What a change does to a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Modified,
    Deleted,
}

/// The paths that differ between two trees, ordered by path, component by component, and what
/// takes the selection.
#[derive(Debug)]
pub struct Tree {
    roots: Edit,
    entries: Vec<Entry>,
    instructions: Option<String>,
    labels: Labels,
    limit: ByteLimit,
    sink: Sink,
    /// The directory that holds copies of both versions; none for trees the caller made.
    copies: Option<TempDir>,
}

/// What takes a selection.
#[derive(Debug)]
pub(crate) enum Sink {
    /// OUTPUT, the caller's copy of the tree after the change.
    Output,
    /// git's index. OUTPUT, the working tree, is not touched.
    Index {
        index: IndexSave,
        /// For a stage, each file a version was read from, by its path. An unstage reads no
        /// file.
        files: Option<BTreeMap<PathBuf, OnDisk>>,
    },
    /// jj commits. OUTPUT, the working copy, follows `@`.
    Commit(Box<CommitSink>),
    /// OUTPUT, git's working tree, which other programs write too.
    WorkingTree {
        /// Each entry by its path, as triad read it or last wrote it. One that another
        /// program made too large by then has none, and counts as changed.
        held: Mutex<BTreeMap<PathBuf, OnDisk>>,
        /// The index as triad read it, whose versions a dropped change brings back.
        index: IndexSave,
    },
}

impl Sink {
    pub(crate) fn working_tree(index: IndexSave) -> Self {
        Self::WorkingTree { held: Mutex::default(), index }
    }
}

impl Tree {
    /// List the paths that differ between `roots`' LEFT and RIGHT, the text of each file read
    /// within `limit`. jj's note at the root is left out ([`holds_note`]).
    ///
    /// # Errors
    ///
    /// [`TreeError`] when one of the three is no directory, or a path cannot be read.
    pub fn read(roots: Edit, limit: ByteLimit) -> Result<Self, TreeError> {
        let metadata = std::fs::metadata(&roots.output)
            .map_err(|source| SessionError::Read { path: roots.output.clone(), source })?;
        if !metadata.is_dir() {
            return Err(DirDiffError::NotADirectory(roots.output).into());
        }
        let mut paths: BTreeSet<PathBuf> = dir_diff::paths_below(&roots.left)?.collect();
        let noted = !paths.contains(Path::new(JJ_INSTRUCTIONS)) && holds_note(&roots)?;
        let instructions = noted.then(|| instructions(&roots.output, limit)).flatten();
        let after = dir_diff::paths_below(&roots.right)?;
        paths.extend(after.filter(|path| !noted || path != Path::new(JJ_INSTRUCTIONS)));
        let entries = changed(
            &roots,
            paths.into_iter().map(|path| (path, Bits::Files(ModeReader::Jj))),
            limit,
        )?;
        let sink = Sink::Output;
        let labels = Labels::none();
        Ok(Self { roots, entries, instructions, labels, limit, sink, copies: None })
    }

    /// The trees at `roots`' LEFT and RIGHT, which `copies` holds, over `paths` alone, each
    /// with where its executable bits are, into `sink`.
    pub(crate) fn copied(
        roots: Edit,
        paths: Vec<(PathBuf, Bits)>,
        sink: Sink,
        copies: TempDir,
        limit: ByteLimit,
    ) -> Result<Self, TreeError> {
        let entries = changed(&roots, paths, limit)?;
        if let Sink::WorkingTree { held, .. } = &sink {
            let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
            for Entry { path, target } in &entries {
                if let Some(found) = target.after(limit)? {
                    held.insert(path.clone(), found);
                }
            }
        }
        let (instructions, labels, copies) = (None, Labels::none(), Some(copies));
        Ok(Self { roots, entries, instructions, labels, limit, sink, copies })
    }

    /// This tree with `note` in place of jj's, and the versions before and after the change
    /// named by `sides`.
    #[must_use]
    pub fn described(self, note: String, [before, after]: [&str; 2]) -> Self {
        let labels = Labels::three_way(before, before, after);
        Self { instructions: Some(note), labels, ..self }
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The directory that holds copies of both versions; none for trees the caller made.
    #[must_use]
    pub fn copies(&self) -> Option<&Path> {
        self.copies.as_ref().map(TempDir::path)
    }

    /// Whether the selection goes into jj commits. The write gives them new content, so the tree
    /// takes only one.
    #[must_use]
    pub fn goes_to_commits(&self) -> bool {
        matches!(self.sink, Sink::Commit(_))
    }

    /// Remove the copies, for a process that ends without running destructors. The tree can
    /// not be read or written after it.
    pub fn remove_copies(&self) {
        if let Some(dir) = self.copies()
            && let Err(error) = std::fs::remove_dir_all(dir)
        {
            // The selection is settled; the copies stay until the system clears its directory.
            tracing::warn!(%error, dir = %dir.display(), "cannot remove the copies");
        }
    }

    /// The name of each version, where it has one.
    #[must_use]
    pub fn labels(&self) -> &Labels {
        &self.labels
    }

    /// The note on what the command does with the selection. jj's comes without what it says of
    /// panes: its first paragraph names the command and the commits.
    #[must_use]
    pub fn instructions(&self) -> Option<&str> {
        self.instructions.as_deref()
    }

    /// The index of the entry at `path` below the trees.
    #[must_use]
    pub fn position(&self, path: &Path) -> Option<usize> {
        self.entries.binary_search_by(|entry| entry.path.as_path().cmp(path)).ok()
    }

    /// The document that chooses among the changes of entry `ix`, every one kept, its texts
    /// read within `limit`.
    ///
    /// # Errors
    ///
    /// [`SessionError`] when a version cannot be read.
    pub fn document(&self, ix: usize, limit: ByteLimit) -> Result<MergeDocument, SessionError> {
        let Entry { path, target } = &self.entries[ix];
        let edit = below(&self.roots, path);
        let (target, lines) = target.reread(&edit, limit)?;
        edit::document(&edit, &target, lines, self.labels.clone(), limit)
    }

    /// A hash of every entry: its path and its two versions. Slow: it reads the files.
    ///
    /// # Errors
    ///
    /// [`SessionError::Read`] when a file cannot be read.
    pub fn hashes(&self) -> Result<InputHashes, SessionError> {
        let mut hasher = InputHasher::default();
        for Entry { path, target } in &self.entries {
            hasher.part(path.as_os_str().as_encoded_bytes());
            target.hash(&mut hasher)?;
        }
        Ok(hasher.finish())
    }

    /// The commands of `journal` by entry, in order.
    ///
    /// # Errors
    ///
    /// [`RestoreError`] when the journal has another format, or was written for trees with
    /// other `hashes` or by another version of triad.
    pub fn commands(
        &self,
        journal: &Journal<Step>,
        hashes: &InputHashes,
    ) -> Result<BTreeMap<usize, Vec<Command>>, RestoreError> {
        journal.check(hashes, &start())?;
        let mut commands: BTreeMap<usize, Vec<Command>> = BTreeMap::new();
        for Step { entry, command } in journal.commands() {
            if *entry >= self.entries.len() {
                return Err(RestoreError::Inputs);
            }
            commands.entry(*entry).or_default().push(command.clone());
        }
        Ok(commands)
    }

    /// Write the selection: for each entry what `chosen` holds at its index, and every
    /// change kept where it holds nothing. Removals go first, so a file can take the place of
    /// a directory. A path that already is as chosen is not written. git's index takes every
    /// path in one write.
    ///
    /// # Errors
    ///
    /// [`TreeError::Overlap`], [`TreeError::IndexChanged`], [`TreeError::HeadChanged`] and
    /// [`TreeError::FileChanged`] before anything is written. [`TreeError::Write`] for the
    /// first path that cannot be written, and [`TreeError::ChangedInSave`] for one that changed
    /// since the write began: the paths before it stay written, and the next write does the
    /// rest.
    pub fn write(&self, chosen: &BTreeMap<usize, Chosen>) -> Result<(), TreeError> {
        let (kept, gone): (Vec<_>, Vec<_>) = self
            .entries
            .iter()
            .enumerate()
            .map(|(ix, entry)| (entry, chosen.get(&ix).unwrap_or(&KEPT)))
            .partition(|(entry, chosen)| entry.target.leaves_file(chosen));
        let files: BTreeSet<&Path> = kept.iter().map(|(entry, _)| entry.path()).collect();
        for path in &files {
            if let Some(file) = path.ancestors().skip(1).find(|dir| files.contains(dir)) {
                return Err(TreeError::Overlap {
                    file: dir_diff::display(file),
                    below: dir_diff::display(path),
                });
            }
        }
        match &self.sink {
            Sink::Output => write_files(&kept, &gone, |entry, chosen, write| {
                Ok(write(entry, chosen, &|| Ok(()))?)
            }),
            Sink::Commit(commits) => commits.write(kept.into_iter().chain(gone)),
            Sink::Index { index, files } => {
                // The save takes the picks in its turn, so the check sees each write before it.
                index.save(gone.into_iter().chain(kept).map(|(entry, chosen)| {
                    if let Some(files) = files {
                        check_file(&entry.path, &entry.target, files.get(&entry.path))?;
                    }
                    Ok((entry.git_path()?.to_owned(), entry.target.pick(chosen)?))
                }))
            }
            Sink::WorkingTree { held, index } => {
                let paths: Vec<_> =
                    self.entries.iter().map(Entry::git_path).collect::<Result<_, _>>()?;
                // Until the last file is written: what a dropped change brings back stays the
                // index's version.
                let _hold = index.hold(paths)?;
                // A panic in another save leaves hashes that at worst refuse this one.
                let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
                for Entry { path, target } in &self.entries {
                    check_file(path, target, held.get(path))?;
                }
                // A save that fails leaves the files it did not reach as they were held.
                write_files(&kept, &gone, |entry, chosen, write| {
                    let Entry { path, target } = entry;
                    // Again: the writes before it take time.
                    check_file(path, target, held.get(path)).map_err(|error| match error {
                        TreeError::FileChanged(path) => TreeError::ChangedInSave(path),
                        error => error,
                    })?;
                    let before_replace = || {
                        check_file(path, target, held.get(path)).map_err(|error| WriteError {
                            path: target.output().to_owned(),
                            source: std::io::Error::other(error),
                        })
                    };
                    write(entry, chosen, &before_replace).map_err(|error| {
                        match error
                            .source
                            .get_ref()
                            .and_then(|source| source.downcast_ref::<TreeError>())
                        {
                            Some(TreeError::FileChanged(_)) => {
                                TreeError::ChangedInSave(path.clone())
                            }
                            _ => TreeError::Write(error),
                        }
                    })?;
                    held.remove(path);
                    if let Some(found) = target.saved(chosen, self.limit)? {
                        held.insert(path.clone(), found);
                    }
                    Ok(())
                })
            }
        }
    }
}

/// The entries of `paths` whose versions differ.
fn changed(
    roots: &Edit,
    paths: impl IntoIterator<Item = (PathBuf, Bits)>,
    limit: ByteLimit,
) -> Result<Vec<Entry>, SessionError> {
    let mut entries = Vec::new();
    for (path, bits) in paths {
        let (target, _) = read_entry(&below(roots, &path), &path, bits, limit)?;
        if target.changes()? {
            entries.push(Entry { path, target });
        }
    }
    Ok(entries)
}

/// Read the versions at `edit`, which is `path` in each of the trees.
fn read_entry(
    edit: &Edit,
    path: &Path,
    bits: Bits,
    limit: ByteLimit,
) -> Result<(Target, Lines), SessionError> {
    let depth = depth(path);
    for side in [&edit.left, &edit.right] {
        edit::check_kind(side, depth)?;
    }
    Target::read(edit, depth, bits, limit)
}

/// Refuse the file at `path`, where `target` goes, unless it still is as `known`.
fn check_file(path: &Path, target: &Target, known: Option<&OnDisk>) -> Result<(), TreeError> {
    match known {
        Some(known) if target.output_is(known)? => Ok(()),
        _ => Err(TreeError::FileChanged(path.to_owned())),
    }
}

/// Runs once the replacement is ready, just before it takes OUTPUT's place; an error stops it.
type BeforeReplace<'a> = dyn Fn() -> Result<(), WriteError> + 'a;
/// Makes OUTPUT what is chosen for an entry.
type WriteEntry = fn(&Entry, &Chosen, &BeforeReplace<'_>) -> Result<(), WriteError>;

/// Remove the files `gone`, then write the files `kept`. `each` gets an entry, its choice and
/// what writes it.
fn write_files(
    kept: &[(&Entry, &Chosen)],
    gone: &[(&Entry, &Chosen)],
    mut each: impl FnMut(&Entry, &Chosen, WriteEntry) -> Result<(), TreeError>,
) -> Result<(), TreeError> {
    for (entry, chosen) in gone {
        each(entry, chosen, |entry, _, before_replace| {
            before_replace()?;
            entry.target.remove()
        })?;
    }
    for (entry, chosen) in kept {
        each(entry, chosen, |entry, chosen, before_replace| {
            entry.target.make_room()?;
            entry.target.write_chosen(chosen, before_replace)
        })?;
    }
    Ok(())
}

/// Whether [`JJ_INSTRUCTIONS`] in the trees after a change is jj's note, where the tree before
/// it holds no such file. With separate trees each pane's note has a different introduction.
/// When RIGHT is OUTPUT, jj puts its command instructions there without a pane introduction.
fn holds_note(roots: &Edit) -> Result<bool, SessionError> {
    let [right, output] = [&roots.right, &roots.output].map(|root| root.join(JJ_INSTRUCTIONS));
    let is_file = |path: &Path| path.symlink_metadata().is_ok_and(|found| found.is_file());
    if !is_file(&output) {
        return Ok(false);
    }
    if roots.right == roots.output {
        let most = JJ_TWO_PANE_NOTES.iter().map(|start| start.len()).max().unwrap_or_default();
        let prefix = note_prefix(&output, most)?;
        return Ok(JJ_TWO_PANE_NOTES.iter().any(|start| prefix.starts_with(start)));
    }
    Ok(note_prefix(&output, JJ_OUTPUT_NOTE.len())? == JJ_OUTPUT_NOTE
        && (!is_file(&right) || note_prefix(&right, JJ_RIGHT_NOTE.len())? == JJ_RIGHT_NOTE))
}

fn note_prefix(path: &Path, len: usize) -> Result<Vec<u8>, SessionError> {
    let mut prefix = Vec::with_capacity(len);
    std::fs::File::open(path)
        .and_then(|file| file.take(len as u64).read_to_end(&mut prefix))
        .map_err(|source| SessionError::Read { path: path.to_owned(), source })?;
    Ok(prefix)
}

/// jj's note in the tree at `output`. One that cannot be read is left out: the selection does
/// not need it.
fn instructions(output: &Path, limit: ByteLimit) -> Option<String> {
    let bytes = limit
        .read_file(&output.join(JJ_INSTRUCTIONS))
        .inspect_err(|error| tracing::warn!(%error, "cannot read jj's instructions"))
        .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let shown: Vec<&str> = text
        .split(PARAGRAPH)
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .filter(|paragraph| !JJ_PANE_NOTES.iter().any(|note| paragraph.starts_with(note)))
        .collect();
    (!shown.is_empty()).then(|| shown.join(PARAGRAPH))
}

/// `path` in each of the trees at `roots`.
fn below(roots: &Edit, path: &Path) -> Edit {
    Edit {
        left: roots.left.join(path),
        right: roots.right.join(path),
        output: roots.output.join(path),
        title: None,
    }
}

/// How many directories `path` is below its tree's root.
pub(crate) fn depth(path: &Path) -> usize {
    path.components().count().saturating_sub(1)
}
