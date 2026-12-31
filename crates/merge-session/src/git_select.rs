//! `stage`, `unstage` and `discard` (spec §7.6): git's versions of the changed paths, laid out
//! as two trees in a temporary directory, as jj lays out a change for its diff editor, and
//! the [`Tree`] that chooses between them.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use merge_content::ByteLimit;
use merge_content::digest::Digest;
use tempfile::TempDir;
use vcs::{RepoKind, VcsError};
use vcs_git::GitRepository;
pub use vcs_git::select::{Action, Skipped};
use vcs_git::select::{Version, Versions};

use crate::SessionError;
use crate::edit::{Bits, OnDisk};
use crate::edit_tree::{self, Sink, Tree, TreeError, depth};
use crate::invocation::{Edit, Select, SelectProposal};
use crate::io::{self, ModeReader, WriteError};
use crate::replay::{self, PathReplay};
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

impl Left {
    /// Why the path is left out.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self.why {
            Skipped::Conflict => "it has a conflict; triad-merge resolve takes it",
            Skipped::Submodule => "it is a submodule or another repository",
            Skipped::TooLarge => "it is past max-file-size-mib",
            Skipped::Link => "it is a symbolic link, and core.symlinks is off",
            Skipped::Special => "it is no regular file",
        }
    }
}

impl fmt::Display for Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is left out: {}", self.path, self.reason())
    }
}

/// What a command chooses among.
#[derive(Debug)]
pub struct Selection {
    /// The changed paths, each version copied; none when there is nothing to choose.
    pub tree: Tree,
    pub left: Vec<Left>,
    /// Each path that the proposal names, after its commands, by the index of its entry.
    pub proposed: BTreeMap<usize, PathReplay>,
}

impl Selection {
    /// The token that `--inspect` prints: a digest of `action`, and of the path and both
    /// versions of each change. It holds the version of triad, which fixes how a path
    /// divides into regions. A command file numbers the regions of the changes with this
    /// token only. Slow: it reads the files.
    ///
    /// # Errors
    ///
    /// [`SessionError::Read`] when a version cannot be read.
    pub fn listing(&self, action: Action) -> Result<String, SessionError> {
        let mut digest = Digest::default();
        digest.field(command(action).as_bytes());
        digest.field(edit_tree::start().alignment.as_bytes());
        for hash in self.tree.hashes()?.iter() {
            digest.field(hash.as_bytes());
        }
        Ok(digest.hex())
    }

    /// Refuse these changes for `action` when their token is not `token`.
    ///
    /// # Errors
    ///
    /// [`TreeError::ListingChanged`] for another token, and as [`Self::listing`].
    pub fn check_listing(&self, action: Action, token: &str) -> Result<(), TreeError> {
        if self.listing(action)? == token {
            Ok(())
        } else {
            Err(TreeError::ListingChanged { command: command(action), token: token.to_owned() })
        }
    }

    /// These changes with the commands of `proposal`, once each applies to its path. The
    /// paths' texts are read within `limit`.
    ///
    /// # Errors
    ///
    /// As [`replay::apply_tree_file`].
    pub fn with_proposal(
        self,
        proposal: &SelectProposal,
        limit: ByteLimit,
    ) -> Result<Self, SessionError> {
        let commands = &proposal.commands;
        let proposed = replay::apply_tree_file(&self.tree, commands, limit.for_own_files(), limit)?;
        Ok(Self { proposed, ..self })
    }
}

/// Copy the versions `select` chooses between in the git repository `run`, its paths relative
/// to `cwd`. [`Tree::write`] then puts the selection into the index, or for a discard into
/// the working tree.
///
/// # Errors
///
/// [`TreeError::NeedsGit`] in a jj repository, [`TreeError::Vcs`] outside any repository, for
/// a path outside it, or when git's data cannot be read, [`TreeError::BehindLink`] for a path
/// to stage or discard that lies behind a link in the working tree, and [`TreeError::Write`] when a
/// version cannot be copied.
pub fn open(cwd: &Path, select: &Select, run: &mut RunRepository) -> Result<Selection, TreeError> {
    let Select { action, paths } = select;
    if run.kind() == Some(RepoKind::Jj) {
        return Err(TreeError::NeedsGit { command: command(*action), instead: in_jj(*action) });
    }
    let limit = run.discovery().limit();
    let root = run.require()?.root().to_owned();
    let repo = GitRepository::open(&root)?
        .with_limit(limit)
        .with_write_queue(run.discovery().write_queue());
    let within = paths
        .iter()
        .map(|path| inside(cwd, path, &root, *action))
        .collect::<Result<Vec<_>, _>>()?;
    let changes = repo.selectable(*action, &within)?;

    let (copies, sides) = new_copies()?;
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
    let tree = Tree::copied(roots, listed, sink, copies, limit)?;
    Ok(Selection { tree, left, proposed: BTreeMap::new() })
}

/// `path`, from the directory `cwd`, relative to the repository's `root`. Its names lead there
/// as git takes them: `..` takes the name before it away, and a link is the path itself. Only
/// an unstage, which reads no file, takes a path behind a link.
fn inside(
    cwd: &Path,
    path: &Path,
    root: &Utf8Path,
    action: Action,
) -> Result<Utf8PathBuf, TreeError> {
    let path = without_dots(&absolute(cwd)?.as_std_path().join(path));
    // The outermost, since a link in the working tree can lead to the root too.
    let top = path
        .ancestors()
        .filter(|dir| dunce::canonicalize(dir).is_ok_and(|dir| dir == root.as_std_path()))
        .last();
    let Some(below) = top.and_then(|top| path.strip_prefix(top).ok()) else {
        return Err(VcsError::OutsideRepository(absolute(&path)?).into());
    };
    let (Some(dir), Some(name)) = (below.parent(), below.file_name()) else {
        return Ok(Utf8PathBuf::new());
    };
    let in_tree = root.as_std_path().join(below);
    let link = io::link_above(&in_tree, depth(below))
        .map_err(|source| SessionError::Read { path: in_tree.clone(), source })?;
    let named = match link {
        Some(link) if action != Action::Unstage => {
            return Err(TreeError::BehindLink { link: link.to_owned(), path: in_tree });
        }
        Some(_) => below.to_owned(),
        // The directories as the disk spells them, where it ignores case.
        None => match absolute(&root.as_std_path().join(dir))?.strip_prefix(root) {
            Ok(dir) => dir.as_std_path().join(name),
            Err(_) => below.to_owned(),
        },
    };
    Ok(Utf8PathBuf::from_path_buf(named).map_err(VcsError::NotUtf8)?)
}

/// The absolute `path` without `.` and `..`, whatever is on disk.
fn without_dots(path: &Path) -> PathBuf {
    path.components().fold(PathBuf::new(), |mut whole, component| {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                whole.pop();
            }
            component => whole.push(component),
        }
        whole
    })
}

/// A temporary directory, with an empty tree for each version in it.
pub(crate) fn new_copies() -> Result<(TempDir, [PathBuf; 2]), WriteError> {
    let fail = |source| WriteError { path: std::env::temp_dir(), source };
    let copies = tempfile::Builder::new().prefix(TEMPORARY_PREFIX).tempdir().map_err(fail)?;
    let sides = [LEFT_DIR, RIGHT_DIR].map(|side| copies.path().join(side));
    for side in &sides {
        std::fs::create_dir(side).map_err(fail)?;
    }
    Ok((copies, sides))
}

/// Write `version` to `path` in a new tree, its executable bit on the file when `bits` are
/// there. The copy is temporary, so it is not synced.
pub(crate) fn copy_out(version: &Version, bits: Bits, path: &Path) -> std::io::Result<()> {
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
