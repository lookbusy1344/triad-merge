//! The two files `diff LEFT RIGHT` compares, as `git difftool` and `jj diff --tool` pass
//! them, and the save of a diff window's sides (spec §6.1, §7.1).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use camino::Utf8Path;
use merge_content::ByteLimit;
use merge_core::diff2::Rope;
use merge_core::text::{Encoding, Text};
use vcs::{Repository, RevSpec, VcsError};

use crate::origin::{
    GIT_DIFFTOOL_RIGHT, GitCopy, JJ_DIFF_RIGHT, git_diff_copy, jj_diff_copy, jj_diff_side,
};
use crate::own_writes::FileText;
use crate::repository::{RunRepository, WorkingCopy};
use crate::{SessionError, decode_text, read_text, save_text};

/// The files `diff LEFT RIGHT` compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPair {
    pub paths: [PathBuf; 2],
    /// A side whose file is absent opens empty and read-only, titled so.
    pub absent: [Option<String>; 2],
    pub readonly: [bool; 2],
}

/// The tool whose temporary directory holds a side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// `jj diff --tool`.
    Jj,
    /// `git difftool`.
    Git,
}

/// Whether a save writes a side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Editable,
    /// The caller made it read-only, such as `--readonly-left`.
    ReadOnly,
    /// A copy the tool deletes after the run, with no file that keeps its edits: read-only,
    /// though the caller left it editable (spec §7.1).
    Temporary(Tool),
}

impl Access {
    #[must_use]
    pub const fn read_only(self) -> bool {
        !matches!(self, Self::Editable)
    }
}

/// One side of a tool diff, read.
#[derive(Debug, Clone)]
pub enum ToolSide {
    /// The file at `path`, which a save writes when it is editable.
    File { path: PathBuf, text: Text, access: Access },
    /// No file: an empty, read-only side titled `title`.
    Absent { title: String, text: Text },
}

/// Read `pair`'s sides from the working directory `cwd`, in the run's repository `repo`. A
/// right side that copies jj's working copy reads the working-copy file, and the left
/// turns read-only, since jj drops edits to its copies. Any other copy the tool deletes
/// after the run opens read-only too (spec §7.1).
///
/// # Errors
///
/// [`SessionError`] when a side cannot be read or decoded.
pub fn read_pair(
    pair: &ToolPair,
    repo: &mut RunRepository,
    cwd: &Path,
) -> Result<[ToolSide; 2], SessionError> {
    read_pair_from(pair, [None, None], repo, cwd)
}

/// Read `pair`'s sides as [`read_pair`] does, but a side with bytes in `read` decodes those
/// bytes, and its file is not opened again. A pipe gives its bytes one time, so `diff LEFT
/// RIGHT` reads each side one time and gives the bytes here. When the right side stands for
/// jj's working copy, the working-copy file replaces its bytes.
///
/// # Errors
///
/// [`SessionError`] when a side cannot be read or decoded.
pub fn read_pair_from(
    pair: &ToolPair,
    [left_read, right_read]: [Option<Vec<u8>>; 2],
    repo: &mut RunRepository,
    cwd: &Path,
) -> Result<[ToolSide; 2], SessionError> {
    let ToolPair { paths: [left, right], absent: [left_absent, right_absent], readonly } = pair;
    let [readonly_left, readonly_right] = *readonly;
    let working_copy = (!readonly_right && right_absent.is_none())
        .then(|| working_copy_file(repo, right, cwd))
        .flatten();
    let (right_file, right_read, readonly_left) = match working_copy {
        Some(file) => (file, None, true),
        None => (right.clone(), right_read, readonly_left),
    };
    let limit = repo.discovery().limit();
    let left_access = access(repo, left, readonly_left, cwd);
    let right_access = access(repo, &right_file, readonly_right, cwd);
    Ok([
        side(left.clone(), left_read, left_absent.clone(), left_access, limit)?,
        side(right_file, right_read, right_absent.clone(), right_access, limit)?,
    ])
}

/// How the side at `path` opens: read-only when the caller says so or when it is a copy the
/// tool deletes.
fn access(repo: &mut RunRepository, path: &Path, read_only: bool, cwd: &Path) -> Access {
    if read_only {
        Access::ReadOnly
    } else if jj_diff_copy(path, cwd).is_some() {
        Access::Temporary(Tool::Jj)
    } else {
        match git_diff_copy(path, cwd) {
            None => Access::Editable,
            Some(GitCopy::Dir { side: GIT_DIFFTOOL_RIGHT, path: below }) => {
                let keeps = git_keeps(repo, &cwd.join(path), &below).unwrap_or_else(|error| {
                    // Read-only loses no edit.
                    tracing::warn!(%error, "cannot tell whether git keeps the right side");
                    false
                });
                if keeps { Access::Editable } else { Access::Temporary(Tool::Git) }
            }
            Some(GitCopy::Blob | GitCopy::Dir { .. }) => Access::Temporary(Tool::Git),
        }
    }
}

/// Whether `git difftool -d` keeps edits to the right file `copy`, at `path` in the
/// repository: the file matches the working tree, so git linked it there, or with
/// `--no-symlinks` copied it and copies it back after the run.
fn git_keeps(repo: &mut RunRepository, copy: &Path, path: &Path) -> Result<bool, DiffToolError> {
    let read_error = |source| DiffToolError::Read { path: copy.to_path_buf(), source };
    let limit = repo.discovery().limit();
    let Some(open) = repo.open()? else {
        return Ok(false);
    };
    let Some(on_disk) = regular_file(&open.root().as_std_path().join(path), limit)? else {
        return Ok(false);
    };
    Ok(limit.read_file(copy).map_err(read_error)? == on_disk)
}

/// The working-copy file that `right` copies, when it is jj's right-side copy. Only a path
/// in jj's temporary directory opens `repo`.
fn working_copy_file(repo: &mut RunRepository, right: &Path, cwd: &Path) -> Option<PathBuf> {
    jj_diff_copy(right, cwd)?;
    let limit = repo.discovery().limit();
    let found = match repo.open() {
        Ok(Some(open)) => jj_working_copy(open, right, cwd, limit),
        Ok(None) => Ok(None),
        Err(error) => Err(error.into()),
    };
    found.unwrap_or_else(|error| {
        // The window still opens on jj's copy, and its banner says edits there are lost.
        tracing::warn!(%error, "cannot tell whether the right side is the working copy");
        None
    })
}

/// The side at `path`, from `read` or else from the file, of at most `limit` bytes, or an
/// empty read-only side titled `absent`.
fn side(
    path: PathBuf,
    read: Option<Vec<u8>>,
    absent: Option<String>,
    access: Access,
    limit: ByteLimit,
) -> Result<ToolSide, SessionError> {
    match absent {
        None => {
            let text = match read {
                Some(bytes) => match decode_text(bytes, limit) {
                    Ok(text) => text,
                    Err(source) => return Err(SessionError::Decode { path, source }),
                },
                None => read_text(&path, limit)?,
            };
            Ok(ToolSide::File { text, path, access })
        }
        Some(title) => Text::decode(Vec::new())
            .map(|text| ToolSide::Absent { title, text })
            .map_err(|source| SessionError::Decode { path, source }),
    }
}

/// A side of a diff window to write: its text as it stands, in its file's encoding.
#[derive(Debug, Clone)]
pub struct SideSave {
    pub path: PathBuf,
    pub encoding: Encoding,
    pub text: Rope,
    /// The texts that the file can hold for the write to replace it: the last one that the
    /// user saw or saved, and those of the saves that started before.
    pub expected: Vec<FileText>,
}

impl SideSave {
    /// Refuse a file that holds a text which is neither expected nor the text to write. A
    /// missing file loses nothing, and the write itself refuses what is not a file.
    fn check_unchanged(&self) -> Result<(), SessionError> {
        let fail = |source| SessionError::Read { path: self.path.clone(), source };
        match std::fs::metadata(&self.path) {
            Ok(found) if found.is_file() => {}
            Ok(_) => return Ok(()),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(());
            }
            Err(error) => return Err(fail(error)),
        }
        // A rope clone shares its chunks.
        let written = FileText::from_rope(self.text.clone(), self.encoding);
        for text in self.expected.iter().chain([&written]) {
            if text.is_in(&self.path).map_err(fail)? {
                return Ok(());
            }
        }
        Err(SessionError::ChangedOnDisk { path: self.path.clone() })
    }
}

/// What a diff window's save did: each side's write, in order, and the snapshot of jj's
/// working copy, none when it took none.
#[derive(Debug)]
pub struct Saved {
    pub written: Vec<Result<(), SessionError>>,
    pub snapshot: Option<Result<(), VcsError>>,
}

/// Write each of `sides` to its path, then snapshot `working_copy` when a write succeeded,
/// as a jj command would (spec §6.1). A failed write leaves the other sides written. Sides
/// that resolve to one file, by path or through symbolic links, and hold different text are
/// not written: either write would replace the other's edits. A side whose file holds a text
/// that is not in [`SideSave::expected`] is not written: another program changed the file.
#[must_use]
pub fn save(sides: &[SideSave], working_copy: Option<&WorkingCopy>) -> Saved {
    let files: Vec<PathBuf> = sides.iter().map(|side| file_of(&side.path)).collect();
    let clashes = |at: usize| {
        sides.iter().zip(&files).enumerate().any(|(other, (side, file))| {
            other != at && *file == files[at] && !same_text(side, &sides[at])
        })
    };
    let written: Vec<_> = sides
        .iter()
        .enumerate()
        .map(|(at, side)| {
            if clashes(at) {
                return Err(SessionError::SameFile { path: side.path.clone() });
            }
            save_text(&side.path, side.encoding, side.text.chunks(), &|| side.check_unchanged())
        })
        .collect();
    let snapshot =
        working_copy.filter(|_| written.iter().any(Result::is_ok)).map(WorkingCopy::snapshot);
    Saved { written, snapshot }
}

/// The file a save of `path` writes, as the atomic write finds it: the end of its chain of
/// links, which may not exist, with its directory made canonical; else `path` itself.
/// Comparing these finds two sides that write one file, even through a dangling link.
fn file_of(path: &Path) -> PathBuf {
    let Ok(target) = crate::io::link_target(path) else {
        return path.to_path_buf();
    };
    // A bare name lies in the working directory, as the write's temporary file does.
    let parent = target.parent().filter(|parent| !parent.as_os_str().is_empty());
    dunce::canonicalize(parent.unwrap_or(Path::new(".")))
        .ok()
        .zip(target.file_name())
        .map_or_else(|| target.to_path_buf(), |(directory, name)| directory.join(name))
}

/// Whether two sides write the same bytes.
fn same_text(a: &SideSave, b: &SideSave) -> bool {
    a.encoding == b.encoding && a.text == b.text
}

#[derive(Debug, thiserror::Error)]
pub enum DiffToolError {
    #[error(transparent)]
    Vcs(#[from] VcsError),
    #[error("cannot read {}", .path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// The working-copy file that the right side of `jj diff --tool`, `right`, is a copy of, so
/// edits to that side can be saved there. `right` is taken from `cwd` when relative.
///
/// It is the file at `right`'s repository path in `repo`'s working tree when `right` lies in
/// the right side of jj's `jj-diff-<random>` directory and the copy holds the bytes of both
/// the regular file on disk and that file in the working-copy commit `@`. jj passes no
/// revisions, so the bytes stand in for them. git has no working-copy commit, so `None` there
/// and in every other case. Each file read holds at most `limit` bytes.
///
/// # Errors
///
/// [`DiffToolError`] when the repository, the copy or the file on disk cannot be read, or
/// passes `limit`.
pub fn jj_working_copy(
    repo: &dyn Repository,
    right: &Path,
    cwd: &Path,
    limit: ByteLimit,
) -> Result<Option<PathBuf>, DiffToolError> {
    let Some((JJ_DIFF_RIGHT, path)) = jj_diff_side(right, cwd) else {
        return Ok(None);
    };
    let Some(path) = Utf8Path::from_path(&path).filter(|path| !path.as_str().is_empty()) else {
        return Ok(None);
    };
    let file = repo.root().join(path).into_std_path_buf();
    let Some(on_disk) = regular_file(&file, limit)? else {
        return Ok(None);
    };
    let copy = cwd.join(right);
    let copied =
        limit.read_file(&copy).map_err(|source| DiffToolError::Read { path: copy, source })?;
    if copied != on_disk {
        return Ok(None);
    }
    let Some(working_copy) = repo.working_copy_id()? else {
        return Ok(None);
    };
    match repo.file_at(path, &RevSpec::Commit(working_copy)) {
        Ok(at) => Ok(at.is_some_and(|at| at == copied).then_some(file)),
        // A conflicted file holds no one side's bytes.
        Err(VcsError::Conflicted { .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The bytes of `path`, at most `limit`, when it is a regular file; `None` when it is missing
/// or anything else.
fn regular_file(path: &Path, limit: ByteLimit) -> Result<Option<Vec<u8>>, DiffToolError> {
    let read_error = |source| DiffToolError::Read { path: path.to_path_buf(), source };
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => limit.read_file(path).map(Some).map_err(read_error),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(read_error(error)),
    }
}
