//! `stage`, `unstage` and `discard` (spec §7.6): git's versions of the changed paths, laid out
//! as two trees in a temporary directory, as jj lays out a change for its diff editor, and
//! the [`Tree`] that chooses between them.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use vcs::{RepoKind, VcsError};
use vcs_git::GitRepository;
pub use vcs_git::select::{Action, Skipped};
use vcs_git::select::{Version, Versions};

use crate::edit::{Bits, OnDisk};
use crate::edit_tree::{Sink, Tree, TreeError, depth};
use crate::invocation::{Edit, Select};
use crate::io::{self, ModeReader, WriteError};
use crate::repository::RunRepository;
use crate::resolve::absolute;

const LEFT_DIR: &str = "left";
const RIGHT_DIR: &str = "right";
const TEMPORARY_PREFIX: &str = "triad-select-";

/// The command's name, as the command line takes it.
#[must_use]
pub const fn command(action: Action) -> &'static str {
    match action {
        Action::Stage => "stage",
        Action::Unstage => "unstage",
        Action::Discard => "discard",
    }
}

/// The jj command that makes the same choice in a jj repository, which has no index.
const fn in_jj(action: Action) -> &'static str {
    match action {
        Action::Stage => "jj split --tool triad",
        Action::Unstage => "jj squash -i --tool triad",
        Action::Discard => "jj restore -i --tool triad",
    }
}

/// A changed path the selection leaves as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub path: Utf8PathBuf,
    pub why: Skipped,
}

impl fmt::Display for Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let why = match self.why {
            Skipped::Conflict => "it has a conflict; triad-merge resolve takes it",
            Skipped::Submodule => "it is a submodule or another repository",
            Skipped::TooLarge => "it is past max-file-size-mib",
            Skipped::Link => "it is a symbolic link, and core.symlinks is off",
            Skipped::Special => "it is no regular file",
        };
        write!(f, "{} is left out: {why}", self.path)
    }
}

/// What a command chooses among.
#[derive(Debug)]
pub struct Selection {
    /// The changed paths, each version copied; none when there is nothing to choose.
    pub tree: Tree,
    pub left: Vec<Left>,
}

/// Copy the versions `select` chooses between in the git repository `run`, its paths relative
/// to `cwd`. [`Tree::write`] then puts the selection into the index, or for a discard into
/// the working tree.
///
/// # Errors
///
/// [`TreeError::NeedsGit`] in a jj repository, [`TreeError::Vcs`] outside any repository, for
/// a path outside it, or when git's data cannot be read, and [`TreeError::Write`] when a
/// version cannot be copied.
pub fn open(cwd: &Path, select: &Select, run: &mut RunRepository) -> Result<Selection, TreeError> {
    let Select { action, paths } = select;
    if run.kind() == Some(RepoKind::Jj) {
        return Err(TreeError::NeedsGit { command: command(*action), instead: in_jj(*action) });
    }
    let limit = run.discovery().limit();
    let root = run.require()?.root().to_owned();
    let repo = GitRepository::open(&root)?.with_limit(limit);
    let within =
        paths.iter().map(|path| inside(&cwd.join(path), &root)).collect::<Result<Vec<_>, _>>()?;
    let changes = repo.selectable(*action, &within)?;

    let fail = |source| WriteError { path: std::env::temp_dir(), source };
    let copies = tempfile::Builder::new().prefix(TEMPORARY_PREFIX).tempdir().map_err(fail)?;
    let sides = [LEFT_DIR, RIGHT_DIR].map(|side| copies.path().join(side));
    for side in &sides {
        std::fs::create_dir(side).map_err(fail)?;
    }
    let mut listed: Vec<(PathBuf, Bits)> = Vec::new();
    let mut left = Vec::new();
    let mut files = (*action == Action::Stage).then(BTreeMap::new);
    for path in changes.paths() {
        // Before the version is read: a file edited in between then differs at the save. The
        // file of a path left out may fail to read.
        let file = files.is_some().then(|| {
            OnDisk::read(root.join(path).as_std_path(), depth(path.as_std_path()), limit.bytes())
        });
        match changes.versions(path)? {
            Versions::Skipped(why) => left.push(Left { path: path.clone(), why }),
            Versions::Both(versions) => {
                if let (Some(files), Some(file)) = (&mut files, file)
                    && let Some(file) = file?
                {
                    files.insert(path.into(), file);
                }
                let bits = match action {
                    Action::Stage | Action::Unstage => {
                        Bits::Recorded(versions.each_ref().map(Version::executable))
                    }
                    Action::Discard => Bits::Files(ModeReader::Git),
                };
                for (side, version) in sides.iter().zip(versions) {
                    let copy = side.join(path);
                    copy_out(&version, bits, &copy)
                        .map_err(|source| WriteError { path: copy, source })?;
                }
                listed.push((path.into(), bits));
            }
        }
    }
    let [before, after] = sides;
    let roots = Edit { left: before, right: after, output: root.into(), title: None };
    let sink = match action {
        Action::Stage | Action::Unstage => Sink::Index { index: changes.index_save()?, files },
        Action::Discard => Sink::working_tree(changes.index_save()?),
    };
    Ok(Selection { tree: Tree::copied(roots, listed, sink, copies, limit)?, left })
}

/// `path` relative to the repository's `root`. A link there is the path itself, not where it
/// leads, as git takes it.
fn inside(path: &Path, root: &Utf8Path) -> Result<Utf8PathBuf, VcsError> {
    let whole = absolute(path)?;
    let named = match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => {
            let dir = absolute(dir)?;
            Utf8PathBuf::from_path_buf(dir.as_std_path().join(name)).map_err(VcsError::NotUtf8)?
        }
        _ => whole.clone(),
    };
    let relative = |path: &Utf8Path| path.strip_prefix(root).map(Utf8Path::to_owned).ok();
    match relative(&named).or_else(|| relative(&whole)) {
        Some(path) => Ok(path),
        None => Err(VcsError::OutsideRepository(whole)),
    }
}

/// Write `version` to `path` in a new tree, its executable bit on the file when `bits` are
/// there. The copy is temporary, so it is not synced.
fn copy_out(version: &Version, bits: Bits, path: &Path) -> std::io::Result<()> {
    if *version != Version::Absent
        && let Some(dir) = path.parent()
    {
        std::fs::create_dir_all(dir)?;
    }
    match version {
        Version::Absent => Ok(()),
        Version::File { bytes, executable } => {
            std::fs::write(path, bytes)?;
            match bits {
                Bits::Files(_) => io::set_executable(path, *executable),
                Bits::Recorded(_) => Ok(()),
            }
        }
        Version::Link(target) => io::symlink(target, path),
    }
}
