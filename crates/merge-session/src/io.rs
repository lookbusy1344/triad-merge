//! Atomic file writes (spec §6.2): the target holds either its old bytes or all the new ones.

use std::borrow::Cow;
use std::fs;
use std::io::{self, BufRead as _, Read, Write};
use std::path::{Path, PathBuf};

use tempfile::{Builder, NamedTempFile};

/// Requested mode of a new file, before the umask, as `open(2)` callers such as
/// `std::fs::write` ask for.
#[cfg(unix)]
const NEW_FILE_MODE: u32 = 0o666;

/// Longest chain of links a write follows, as on Linux.
const MAX_LINKS: usize = 40;

/// Who may read a written file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    /// An existing file's permissions, or those of any new file.
    Shared,
    /// The owner alone.
    Private,
    /// An existing file's permissions, or those of any new file, with the executable bit as
    /// given. A link at the path is replaced, not followed.
    File { executable: bool },
}

#[derive(Debug, thiserror::Error)]
#[error("cannot write {}: {source}", path.display())]
pub struct WriteError {
    pub path: PathBuf,
    #[source]
    pub source: io::Error,
}

/// Write `bytes` to a temporary file beside `path`, then rename it over `path`. An existing
/// file keeps its permissions; a new one gets the permissions of any newly created file. A
/// link at `path` stays: the file it names takes the bytes. The rename makes a new file, so
/// hard links to the old one keep its bytes, and its owner, extended attributes and ACLs go.
///
/// # Errors
///
/// [`WriteError`] when the temporary file cannot be created, written or renamed, or `path` is
/// a loop of links. `path` is then unchanged and the temporary file is gone.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    write_replacing(path, Access::Shared, |file| file.write_all(bytes))
}

/// Write what `write` writes, buffered, as [`write_atomic`] does. `before_replace` runs
/// between the write of the temporary file and its rename over `path`.
///
/// # Errors
///
/// As [`write_atomic`], and the errors `write` and `before_replace` return. `path` is then
/// unchanged.
pub(crate) fn write_atomic_checked<E: From<WriteError>>(
    path: &Path,
    before_replace: &dyn Fn() -> Result<(), E>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<(), E> {
    write_replacing_checked(path, Access::Shared, before_replace, |file| {
        let mut buffered = io::BufWriter::new(file);
        write(&mut buffered)?;
        buffered.flush()
    })
}

/// Write `bytes` as [`write_atomic`] does, for a file only its owner reads: on Unix the file
/// ends with mode 0600, whatever mode an existing file has.
///
/// # Errors
///
/// As [`write_atomic`].
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    write_replacing(path, Access::Private, |file| file.write_all(bytes))
}

/// Make `path` a regular file holding `bytes`, executable or not, in place of the file or link
/// there. An existing file keeps its other permissions. Its directory is made when missing.
///
/// # Errors
///
/// As [`write_atomic`], a directory at `path` included.
pub(crate) fn write_file(
    path: &Path,
    bytes: &[u8],
    executable: bool,
    before_replace: &dyn Fn() -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    make_parent(path)?;
    write_replacing_checked(path, Access::File { executable }, before_replace, |file| {
        file.write_all(bytes)
    })
}

/// Make `path` a copy of the file `from` as [`write_file`] does, a buffer at a time, so a file
/// of any size copies.
///
/// # Errors
///
/// As [`write_file`], and when `from` cannot be read.
pub(crate) fn copy_file(
    from: &Path,
    path: &Path,
    executable: bool,
    before_replace: &dyn Fn() -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    make_parent(path)?;
    write_replacing_checked(path, Access::File { executable }, before_replace, |file| {
        io::copy(&mut fs::File::open(from)?, file).map(|_| ())
    })
}

/// Make `path` a symbolic link to `target`, in place of the file or link there. Its directory
/// is made when missing.
///
/// # Errors
///
/// [`WriteError`] when the link cannot be made, or a directory is at `path`. `path` is then
/// unchanged.
pub(crate) fn write_link(
    target: &Path,
    path: &Path,
    before_replace: &dyn Fn() -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    let fail = |source| WriteError { path: path.to_owned(), source };
    make_parent(path)?;
    let dir = path.parent().unwrap_or(Path::new(""));
    let link = Builder::new().make_in(dir, |link| symlink(target, link)).map_err(fail)?;
    before_replace()?;
    link.persist(path).map_err(|e| fail(e.error))?;
    sync_dir_of(path);
    Ok(())
}

/// Remove the file or link at `path`. A directory there is no file, so it stays.
///
/// # Errors
///
/// [`WriteError`] when the file cannot be removed.
pub(crate) fn remove_file(path: &Path) -> Result<(), WriteError> {
    let fail = |source| WriteError { path: path.to_owned(), source };
    match metadata_of(path).map_err(fail)? {
        Some(metadata) if !metadata.is_dir() => {
            fs::remove_file(path).map_err(fail)?;
            sync_dir_of(path);
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The metadata of what is at `path`, a link's its own; none when nothing is there, a parent
/// that is no directory included.
pub(crate) fn metadata_of(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Whether `path` is a regular file, executable or not to `reader`, that holds the bytes `bytes` gives.
pub(crate) fn file_holds(
    path: &Path,
    bytes: &mut dyn Read,
    executable: bool,
    reader: ModeReader,
) -> io::Result<bool> {
    let found = metadata_of(path)?
        .is_some_and(|found| found.is_file() && is_executable(&found, reader) == executable);
    Ok(found && same_bytes(path, bytes)?)
}

/// Whether the file at `path` holds the bytes `bytes` gives.
pub(crate) fn same_bytes(path: &Path, bytes: &mut dyn Read) -> io::Result<bool> {
    let mut file = io::BufReader::new(fs::File::open(path)?);
    let mut bytes = io::BufReader::new(bytes);
    loop {
        let (held, wanted) = (file.fill_buf()?, bytes.fill_buf()?);
        let len = held.len().min(wanted.len());
        if held[..len] != wanted[..len] {
            return Ok(false);
        }
        if len == 0 {
            return Ok(held.is_empty() && wanted.is_empty());
        }
        file.consume(len);
        bytes.consume(len);
    }
}

/// Remove the directory at `path` when it and every directory below it are empty.
///
/// # Errors
///
/// [`WriteError`] when something else is in one, and nothing is removed, or when a directory
/// cannot be removed.
pub(crate) fn remove_empty_dir(path: &Path) -> Result<(), WriteError> {
    let fail = |source| WriteError { path: path.to_owned(), source };
    if !metadata_of(path).map_err(fail)?.is_some_and(|found| found.is_dir()) {
        return Ok(());
    }
    let mut dirs = vec![path.to_owned()];
    let mut read = 0;
    while let Some(dir) = dirs.get(read) {
        let entries = fs::read_dir(dir).map_err(fail)?;
        for entry in entries {
            let entry = entry.map_err(fail)?;
            if !entry.file_type().map_err(fail)?.is_dir() {
                return Err(fail(io::ErrorKind::DirectoryNotEmpty.into()));
            }
            dirs.push(entry.path());
        }
        read += 1;
    }
    // Each directory is listed before those below it.
    dirs.iter().rev().try_for_each(fs::remove_dir).map_err(fail)
}

/// The symbolic link nearest `path` among the `depth` directories above it, if any is one.
pub(crate) fn link_above(path: &Path, depth: usize) -> io::Result<Option<&Path>> {
    for dir in path.ancestors().skip(1).take(depth) {
        if metadata_of(dir)?.is_some_and(|metadata| metadata.is_symlink()) {
            return Ok(Some(dir));
        }
    }
    Ok(None)
}

/// Whose rule says which files are executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModeReader {
    /// Those anyone may execute.
    Jj,
    /// Those their owner may execute.
    Git,
}

fn make_parent(path: &Path) -> Result<(), WriteError> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .map_err(|source| WriteError { path: path.to_owned(), source })
}

cfg_select! {
    unix => {
        use std::os::unix::fs::PermissionsExt as _;

        /// Make a symbolic link, the second path, to the first.
        pub(crate) use std::os::unix::fs::symlink;

        /// The permission bits that let the owner, the group and others execute a file.
        const EXECUTE_BITS: u32 = 0o111;
        /// The bits that let each read it.
        const READ_BITS: u32 = 0o444;
        /// The places between who may read and who may execute.
        const READ_TO_EXECUTE: u32 = 2;

        /// The bit that lets the owner execute it.
        const OWNER_EXECUTES: u32 = 0o100;

        /// Whether the file is executable to `reader`.
        pub(crate) fn is_executable(metadata: &fs::Metadata, reader: ModeReader) -> bool {
            let bits = match reader {
                ModeReader::Jj => EXECUTE_BITS,
                ModeReader::Git => OWNER_EXECUTES,
            };
            metadata.permissions().mode() & bits != 0
        }

        /// `permissions` with the file executable by everyone who may read it, or by no one.
        fn with_executable(permissions: &fs::Permissions, executable: bool) -> fs::Permissions {
            let mode = permissions.mode();
            let execute = if executable { (mode & READ_BITS) >> READ_TO_EXECUTE } else { 0 };
            fs::Permissions::from_mode(mode & !EXECUTE_BITS | execute)
        }
    }
    _ => {
        /// Windows files hold no executable bit.
        pub(crate) fn is_executable(_: &fs::Metadata, _: ModeReader) -> bool {
            false
        }

        fn with_executable(permissions: &fs::Permissions, _: bool) -> fs::Permissions {
            permissions.clone()
        }

        /// Make `link` a symbolic link to `target`.
        pub(crate) fn symlink(target: &Path, link: &Path) -> io::Result<()> {
            std::os::windows::fs::symlink_file(target, link)
        }
    }
}

/// Make the file at `path` executable, or not, in place.
pub(crate) fn set_executable(path: &Path, executable: bool) -> io::Result<()> {
    fs::set_permissions(path, with_executable(&fs::metadata(path)?.permissions(), executable))
}

fn write_replacing(
    path: &Path,
    access: Access,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(), WriteError> {
    write_replacing_checked(path, access, &|| Ok(()), write)
}

fn write_replacing_checked<E: From<WriteError>>(
    path: &Path,
    access: Access,
    before_replace: &dyn Fn() -> Result<(), E>,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(), E> {
    let fail = |source| WriteError { path: path.to_owned(), source };
    let target = match access {
        Access::File { .. } => Cow::Borrowed(path),
        Access::Shared | Access::Private => link_target(path).map_err(fail)?,
    };
    let mut temp = temp_file_beside(&target, access).map_err(fail)?;
    // The mode goes on before any byte, so the new contents are never more readable than
    // the old.
    let existing = match access {
        Access::Private => None,
        Access::Shared => metadata_of(&target).map_err(fail)?.map(|m| m.permissions()),
        Access::File { executable } => {
            let existing = metadata_of(&target).map_err(fail)?.filter(fs::Metadata::is_file);
            let new = match existing {
                Some(existing) => existing.permissions(),
                None => temp.as_file().metadata().map_err(fail)?.permissions(),
            };
            Some(with_executable(&new, executable))
        }
    };
    if let Some(permissions) = existing {
        temp.as_file().set_permissions(permissions).map_err(fail)?;
    }
    write(temp.as_file_mut()).map_err(fail)?;
    temp.as_file().sync_all().map_err(fail)?;
    before_replace()?;
    // On failure the error owns the temporary file, which deletes it when dropped.
    temp.persist(&target).map_err(|e| fail(e.error))?;
    sync_dir_of(&target);
    Ok(())
}

// Sync the directory holding `path`, so the rename that put the file there survives a crash.
// The file holds its bytes already; a failure only leaves the rename unsynced, so it is logged
// and the write stands. `std` opens no directory handle to sync on Windows.
cfg_select! {
    unix => {
        fn sync_dir_of(path: &Path) {
            let dir = match path.parent() {
                Some(dir) if !dir.as_os_str().is_empty() => dir,
                _ => Path::new("."),
            };
            if let Err(error) = fs::File::open(dir).and_then(|dir| dir.sync_all()) {
                tracing::warn!(%error, dir = %dir.display(), "cannot sync the directory after a write");
            }
        }
    }
    _ => {
        fn sync_dir_of(_: &Path) {}
    }
}

/// The file `path` names: `path`, or the end of its chain of links. That file may not exist.
pub(crate) fn link_target(path: &Path) -> io::Result<Cow<'_, Path>> {
    let mut at = Cow::Borrowed(path);
    for _ in 0..MAX_LINKS {
        match fs::symlink_metadata(&at) {
            Ok(metadata) if metadata.is_symlink() => {
                let link = fs::read_link(&at)?;
                // An absolute link replaces the directory; a relative one starts from it.
                at = Cow::Owned(at.parent().unwrap_or(Path::new("")).join(link));
            }
            Ok(_) => return Ok(at),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(at),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many levels of links"))
}

/// A temporary file in `path`'s directory, so the rename stays on one file system. A bare file
/// name has the empty parent, which resolves against the working directory.
fn temp_file_beside(path: &Path, access: Access) -> io::Result<NamedTempFile> {
    let dir = path.parent().unwrap_or(Path::new(""));
    match access {
        Access::Shared | Access::File { .. } => new_file_builder().tempfile_in(dir),
        // `tempfile` makes its files owner-only.
        Access::Private => Builder::new().tempfile_in(dir),
    }
}

/// A builder whose files get the mode of a newly created file, not `tempfile`'s owner-only one.
fn new_file_builder() -> Builder<'static, 'static> {
    cfg_select! {
        unix => {
            use std::os::unix::fs::PermissionsExt;
            let mut builder = Builder::new();
            builder.permissions(fs::Permissions::from_mode(NEW_FILE_MODE));
            builder
        }
        _ => Builder::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        const PERMISSION_BITS: u32 = 0o777;
        fs::metadata(path).expect("exists").permissions().mode() & PERMISSION_BITS
    }

    #[cfg(unix)]
    #[test]
    fn a_new_private_file_is_owner_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("private");
        write_private(&path, b"new\n").expect("written");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(fs::read(&path).expect("readable"), b"new\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_private_write_narrows_a_readable_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("private");
        fs::write(&path, b"old\n").expect("written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("set");
        write_private(&path, b"new\n").expect("written");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(fs::read(&path).expect("readable"), b"new\n");
    }

    #[test]
    fn a_private_write_that_fails_names_the_path_and_leaves_no_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("missing").join("private");
        let error = write_private(&path, b"new\n").expect_err("no such directory");
        assert_eq!(error.path, path);
        assert_eq!(error.source.kind(), io::ErrorKind::NotFound);
        assert!(!path.exists());
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("dir lists")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writes_a_new_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("out.txt");
        write_atomic(&path, b"a\nb\n").expect("write");
        assert_eq!(fs::read(&path).expect("read"), b"a\nb\n");
        assert_eq!(entries(dir.path()), ["out.txt"]);
    }

    #[test]
    fn replaces_an_existing_file_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("out.txt");
        fs::write(&path, b"old contents that are longer\n").expect("seed");
        write_atomic(&path, b"new\n").expect("write");
        assert_eq!(fs::read(&path).expect("read"), b"new\n");
        assert_eq!(entries(dir.path()), ["out.txt"]);
    }

    #[test]
    fn writes_empty_output() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("out.txt");
        fs::write(&path, b"x").expect("seed");
        write_atomic(&path, b"").expect("write");
        assert_eq!(fs::read(&path).expect("read"), b"");
    }

    #[test]
    fn a_missing_directory_fails_with_not_found() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("missing").join("out.txt");
        let error = write_atomic(&path, b"x").expect_err("no directory");
        assert_eq!(
            (error.path.as_path(), error.source.kind()),
            (path.as_path(), io::ErrorKind::NotFound)
        );
        assert_eq!(entries(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn a_failed_rename_leaves_the_target_and_no_temporary_file() {
        // A directory cannot be replaced by a file.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("out");
        fs::create_dir(&path).expect("target directory");
        fs::write(path.join("kept"), b"k").expect("seed");
        let error = write_atomic(&path, b"x").expect_err("target is a directory");
        assert_eq!(error.path, path);
        assert_eq!(entries(dir.path()), ["out"]);
        assert_eq!(entries(&path), ["kept"]);
    }

    #[cfg(unix)]
    mod unix {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        const PERMISSION_BITS: u32 = 0o7777;
        const EXECUTABLE: u32 = 0o755;
        const PRIVATE: u32 = 0o600;
        const SHARED: u32 = 0o664;
        const READ_ONLY_DIR: u32 = 0o555;

        fn mode(path: &Path) -> u32 {
            fs::metadata(path).expect("metadata").permissions().mode() & PERMISSION_BITS
        }

        #[test]
        fn an_existing_file_keeps_its_permissions() {
            let dir = tempfile::tempdir().expect("tempdir");
            for (name, wanted) in [("exe", EXECUTABLE), ("private", PRIVATE), ("shared", SHARED)] {
                let path = dir.path().join(name);
                fs::write(&path, b"old").expect("seed");
                fs::set_permissions(&path, fs::Permissions::from_mode(wanted)).expect("chmod");
                write_atomic(&path, b"new").expect("write");
                assert_eq!(mode(&path), wanted, "{name}");
            }
        }

        /// The modes of the files in `dir` other than `except`.
        fn other_modes(dir: &Path, except: &Path) -> Vec<u32> {
            fs::read_dir(dir)
                .expect("dir lists")
                .map(|entry| entry.expect("entry").path())
                .filter(|path| path != except)
                .map(|path| mode(&path))
                .collect()
        }

        #[test]
        fn the_temporary_file_has_the_targets_permissions_before_any_byte_goes_in() {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("private");
            fs::write(&path, b"old").expect("seed");
            fs::set_permissions(&path, fs::Permissions::from_mode(PRIVATE)).expect("chmod");
            let mut seen = Vec::new();
            write_atomic_checked(&path, &|| Ok::<_, WriteError>(()), |out| {
                seen = other_modes(dir.path(), &path);
                out.write_all(b"secret")
            })
            .expect("write");
            assert_eq!(seen, [PRIVATE]);
            assert_eq!(mode(&path), PRIVATE);
        }

        #[test]
        fn a_new_file_gets_the_permissions_of_any_new_file() {
            let dir = tempfile::tempdir().expect("tempdir");
            let reference = dir.path().join("reference");
            fs::write(&reference, b"r").expect("reference");
            let path = dir.path().join("out.txt");
            write_atomic(&path, b"x").expect("write");
            assert_eq!(mode(&path), mode(&reference));
        }

        #[test]
        fn a_read_only_directory_fails_and_leaves_the_target() {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("out.txt");
            fs::write(&path, b"old").expect("seed");
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(READ_ONLY_DIR))
                .expect("chmod dir");
            let result = write_atomic(&path, b"new");
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(EXECUTABLE))
                .expect("restore dir");
            let error = result.expect_err("directory is read-only");
            assert_eq!(
                (error.path.as_path(), error.source.kind()),
                (path.as_path(), io::ErrorKind::PermissionDenied)
            );
            assert_eq!(fs::read(&path).expect("read"), b"old");
            assert_eq!(entries(dir.path()), ["out.txt"]);
        }

        fn link_to(target: &str, link: &Path) {
            std::os::unix::fs::symlink(target, link).expect("link");
        }

        fn link_text(link: &Path) -> String {
            fs::read_link(link).expect("still a link").to_str().expect("utf-8").to_owned()
        }

        #[test]
        fn a_link_stays_and_the_file_it_names_changes() {
            let dir = tempfile::tempdir().expect("tempdir");
            let (file, link) = (dir.path().join("file"), dir.path().join("link"));
            fs::write(&file, b"old").expect("seed");
            link_to("file", &link);
            write_atomic(&link, b"new").expect("write");
            assert_eq!(link_text(&link), "file");
            assert_eq!(fs::read(&file).expect("read"), b"new");
            assert_eq!(entries(dir.path()), ["file", "link"]);
        }

        #[test]
        fn a_relative_link_resolves_against_the_links_directory() {
            let dir = tempfile::tempdir().expect("tempdir");
            let (real, links) = (dir.path().join("real"), dir.path().join("links"));
            fs::create_dir_all(&real).expect("real");
            fs::create_dir_all(&links).expect("links");
            let file = real.join("file");
            fs::write(&file, b"old").expect("seed");
            let link = links.join("link");
            link_to("../real/file", &link);
            write_atomic(&link, b"new").expect("write");
            assert_eq!(link_text(&link), "../real/file");
            assert_eq!(fs::read(&file).expect("read"), b"new");
            assert_eq!(entries(&real), ["file"]);
            assert_eq!(entries(&links), ["link"]);
        }

        #[test]
        fn a_chain_of_links_reaches_the_file() {
            let dir = tempfile::tempdir().expect("tempdir");
            let file = dir.path().join("file");
            fs::write(&file, b"old").expect("seed");
            link_to("file", &dir.path().join("second"));
            let first = dir.path().join("first");
            link_to("second", &first);
            write_atomic(&first, b"new").expect("write");
            assert_eq!(link_text(&first), "second");
            assert_eq!(link_text(&dir.path().join("second")), "file");
            assert_eq!(fs::read(&file).expect("read"), b"new");
        }

        #[test]
        fn a_dangling_link_creates_the_file_it_names() {
            let dir = tempfile::tempdir().expect("tempdir");
            let link = dir.path().join("link");
            link_to("file", &link);
            write_atomic(&link, b"new").expect("write");
            assert_eq!(link_text(&link), "file");
            assert_eq!(fs::read(dir.path().join("file")).expect("read"), b"new");
        }

        #[test]
        fn a_linked_file_keeps_its_permissions() {
            let dir = tempfile::tempdir().expect("tempdir");
            let (file, link) = (dir.path().join("file"), dir.path().join("link"));
            fs::write(&file, b"old").expect("seed");
            fs::set_permissions(&file, fs::Permissions::from_mode(PRIVATE)).expect("chmod");
            link_to("file", &link);
            write_atomic(&link, b"new").expect("write");
            assert_eq!(mode(&file), PRIVATE);
        }

        #[test]
        fn the_temporary_file_goes_beside_the_linked_file() {
            // The link's directory is read-only; only the file's directory is written.
            let dir = tempfile::tempdir().expect("tempdir");
            let (real, links) = (dir.path().join("real"), dir.path().join("links"));
            fs::create_dir_all(&real).expect("real");
            fs::create_dir_all(&links).expect("links");
            let link = links.join("link");
            link_to("../real/file", &link);
            fs::set_permissions(&links, fs::Permissions::from_mode(READ_ONLY_DIR))
                .expect("chmod dir");
            let result = write_atomic(&link, b"new");
            fs::set_permissions(&links, fs::Permissions::from_mode(EXECUTABLE))
                .expect("restore dir");
            result.expect("the file's directory is writable");
            assert_eq!(fs::read(real.join("file")).expect("read"), b"new");
        }

        #[test]
        fn a_hard_link_keeps_the_old_bytes() {
            // The rename puts a new file at the path; the other name still holds the old one.
            let dir = tempfile::tempdir().expect("tempdir");
            let (file, other) = (dir.path().join("file"), dir.path().join("other"));
            fs::write(&file, b"old").expect("seed");
            fs::hard_link(&file, &other).expect("hard link");
            write_atomic(&file, b"new").expect("write");
            assert_eq!(fs::read(&file).expect("read"), b"new");
            assert_eq!(fs::read(&other).expect("read"), b"old");
        }

        #[test]
        fn a_loop_of_links_fails_and_leaves_them() {
            let dir = tempfile::tempdir().expect("tempdir");
            let (one, two) = (dir.path().join("one"), dir.path().join("two"));
            link_to("two", &one);
            link_to("one", &two);
            let error = write_atomic(&one, b"new").expect_err("no file at the end");
            assert_eq!(error.path, one);
            assert_eq!(link_text(&one), "two");
            assert_eq!(link_text(&two), "one");
            assert_eq!(entries(dir.path()), ["one", "two"]);
        }
    }
}
