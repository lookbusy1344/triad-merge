//! The paths that a command takes, relative to the root of the repository. The names of a path
//! lead there as git takes them: `..` removes the name before it, and a link is the path itself.

use std::ffi::{OsStr, OsString};
use std::fs::{DirEntry, Metadata};
use std::path::{Component, Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use vcs::VcsError;

use crate::edit_tree::depth;
use crate::io;
use crate::resolve::absolute;

/// Why a path has no place in the repository.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PathError {
    #[error(transparent)]
    Vcs(#[from] VcsError),
    #[error("cannot read {}: {source}", .path.display())]
    Read { path: PathBuf, source: std::io::Error },
}

/// A path by its names.
#[derive(Debug)]
pub(crate) struct Named {
    /// The path relative to the root.
    pub path: Utf8PathBuf,
    /// The symbolic link in the working tree that the path is behind.
    pub behind: Option<PathBuf>,
}

/// `path`, from the directory `cwd`, relative to `root`.
pub(crate) fn named(cwd: &Path, path: &Path, root: &Utf8Path) -> Result<Named, PathError> {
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
        return Ok(Named { path: Utf8PathBuf::new(), behind: None });
    };
    let in_tree = root.as_std_path().join(below);
    let behind = io::link_above(&in_tree, depth(below))
        .map_err(|source| PathError::Read { path: in_tree.clone(), source })?
        .map(Path::to_owned);
    let names = if behind.is_some() {
        below.to_owned()
    } else {
        // The directories as the disk spells them, where it ignores case.
        match absolute(&root.as_std_path().join(dir))?.strip_prefix(root) {
            Ok(dir) => dir.as_std_path().join(name),
            Err(_) => below.to_owned(),
        }
    };
    let path = Utf8PathBuf::from_path_buf(names).map_err(VcsError::NotUtf8)?;
    Ok(Named { path, behind })
}

/// Each of `paths`, from the directory `cwd`, relative to `root`, for a command that lists the
/// changes of a commit or of the whole working tree. A path behind a link is the path that a
/// commit holds. Each name that is on disk is as the disk spells it, where the disk ignores case.
pub(crate) fn relative_to(
    root: &Utf8Path,
    cwd: &Path,
    paths: &[PathBuf],
) -> Result<Vec<Utf8PathBuf>, PathError> {
    paths.iter().map(|path| spelled(root, named(cwd, path, root)?.path)).collect()
}

/// `path`, relative to `root`, as the disk spells its names, up to the first link. The names
/// after a link stay as they are.
fn spelled(root: &Utf8Path, path: Utf8PathBuf) -> Result<Utf8PathBuf, PathError> {
    let resolved = |path: &Utf8Path| absolute(root.join(path).as_std_path());
    let first_link = path.ancestors().filter(|at| root.join(at).is_symlink()).last();
    let Some((link, dir)) = first_link.and_then(|link| Some((link, link.parent()?))) else {
        let whole = resolved(&path)?;
        return Ok(whole.strip_prefix(root).map_or(path, Utf8Path::to_owned));
    };
    let name = name_on_disk(root.join(link).as_std_path())
        .map_err(|source| PathError::Read { path: root.join(link).into(), source })?;
    let Some(name) = name else {
        return Ok(path);
    };
    let name = Utf8PathBuf::from_path_buf(name.into()).map_err(VcsError::NotUtf8)?;
    let on_disk = resolved(dir)?.join(name);
    let Ok(on_disk) = on_disk.strip_prefix(root) else {
        return Ok(path);
    };
    let after = path.components().skip(link.components().count());
    Ok(on_disk.components().chain(after).collect())
}

/// The name of the link at `path` in its directory, without a read of its target. None when the
/// link is gone.
fn name_on_disk(path: &Path) -> std::io::Result<Option<OsString>> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(None);
    };
    let entries = std::fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    if entries.iter().any(|entry| entry.file_name() == name) {
        return Ok(Some(name.to_owned()));
    }
    let link = path.symlink_metadata()?;
    Ok(entries.iter().find(|entry| is_entry(entry, name, &link)).map(DirEntry::file_name))
}

cfg_select! {
    unix => {
        /// Whether `entry` is the one that the disk finds for `name`, whose metadata is `link`.
        fn is_entry(entry: &DirEntry, _name: &OsStr, link: &Metadata) -> bool {
            use std::os::unix::fs::{DirEntryExt as _, MetadataExt as _};
            entry.ino() == link.ino()
        }
    }
    _ => {
        /// Whether `entry` is the one that the disk finds for `name`: only the case is different.
        fn is_entry(entry: &DirEntry, name: &OsStr, _link: &Metadata) -> bool {
            let folded = |name: &OsStr| name.to_string_lossy().to_lowercase();
            folded(&entry.file_name()) == folded(name)
        }
    }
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
