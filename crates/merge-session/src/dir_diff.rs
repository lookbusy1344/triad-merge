//! The files that differ between two directories, for `diff LEFT_DIR RIGHT_DIR` (spec §6.1).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use merge_content::ByteLimit;
use merge_core::rename::{self, Candidate};
use merge_core::text::{DecodeError, Text, count_lines};
use vcs::VcsError;
use vcs_git::BlobId;

use crate::backend::{BACKENDS, Backend, Git};

#[derive(Debug, thiserror::Error)]
pub enum DirDiffError {
    #[error("{} is not a directory", .0.display())]
    NotADirectory(PathBuf),
    #[error("diff takes two files or two directories: {} is a directory, {} is not", .dir.display(), .other.display())]
    Mixed { dir: PathBuf, other: PathBuf },
    #[error("cannot read {}", .path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Vcs(#[from] VcsError),
}

/// What `diff LEFT RIGHT` compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pair {
    Files,
    Directories,
}

/// Whether `left` and `right` are two directories or two files. A path that cannot be read
/// counts as a file, so reading it reports why.
///
/// # Errors
///
/// [`DirDiffError::Mixed`] when one is a directory and the other is not.
pub fn pair(left: &Path, right: &Path) -> Result<Pair, DirDiffError> {
    match (left.is_dir(), right.is_dir()) {
        (true, true) => Ok(Pair::Directories),
        (false, false) => Ok(Pair::Files),
        (true, false) => Err(DirDiffError::Mixed { dir: left.into(), other: right.into() }),
        (false, true) => Err(DirDiffError::Mixed { dir: right.into(), other: left.into() }),
    }
}

/// How a file differs between the two directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Only in the right directory.
    Added,
    /// Only in the left directory.
    Deleted,
    /// In both, with other bytes, or another link target.
    Modified,
    /// Only in the right directory, renamed from `from`, a file only in the left directory
    /// whose bytes it keeps at least half of ([`rename::renames`]).
    Renamed { from: PathBuf },
    /// Only in the right directory, copied from `from`, a modified file whose right bytes it
    /// keeps at least half of ([`rename::copies`]). No rename took it.
    Copied { from: PathBuf },
}

/// What a listed file holds, which says which window opens it. Ordered by precedence: a
/// file whose sides differ takes what [`Content::both`] gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Content {
    /// Every side present decodes (spec §4.1): the diff window opens it.
    Text,
    /// Every side present is an image ([`crate::image::sniff`]): the image window opens it.
    Image,
    /// A side is neither binary nor UTF-8 or UTF-16.
    Undecodable,
    /// A side holds a NUL byte within git's sniff length.
    Binary,
    /// A side is no regular file: a symlink triad does not follow, a socket, a device, or a
    /// conflict in a jj revision.
    Special,
}

impl Content {
    /// What a file holds whose two sides hold `self` and `other`: an image when both are
    /// images, else the greater of the two, with an image counted as binary.
    #[must_use]
    pub fn both(self, other: Self) -> Self {
        match (self, other) {
            (Self::Image, Self::Image) => Self::Image,
            (one, other) => one.as_binary().max(other.as_binary()),
        }
    }

    const fn as_binary(self) -> Self {
        match self {
            Self::Image => Self::Binary,
            other => other,
        }
    }
}

/// One file that differs: its path below both directories, how it changed and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: PathBuf,
    pub change: Change,
    pub content: Content,
}

impl ChangedFile {
    /// The path with `/` between its components on every platform, as JSON output gives one.
    /// A component that is not UTF-8 shows with U+FFFD in place of its bad bytes.
    #[must_use]
    pub fn display_path(&self) -> String {
        display(&self.path)
    }

    /// A rename's old path or a copy's source, shown as [`ChangedFile::display_path`] shows a
    /// path.
    #[must_use]
    pub fn from(&self) -> Option<String> {
        match &self.change {
            Change::Renamed { from } | Change::Copied { from } => Some(display(from)),
            Change::Added | Change::Deleted | Change::Modified => None,
        }
    }

    /// Whether the diff window or the image window opens this file.
    #[must_use]
    pub fn opens(&self) -> bool {
        matches!(self.content, Content::Text | Content::Image)
    }
}

/// `path` with `/` between its components on every platform, as JSON output gives one;
/// U+FFFD in place of bytes that are not UTF-8.
#[must_use]
pub fn display(path: &Path) -> String {
    let components: Vec<_> = path.components().map(|c| c.as_os_str().to_string_lossy()).collect();
    components.join("/")
}

/// The files that differ between `left` and `right`, ordered by path, component by
/// component. Directories only hold files: an empty one lists nothing, and a file on one side
/// with a directory of the same name on the other is a delete and an add. A file with the
/// same bytes on both sides is left out. An entry named as a VCS's directory
/// ([`Backend::store_dir`]) is not walked. A symlink at `PATH` to the regular file at
/// `TREE/PATH`, where `TREE` is a git work tree, counts as that file, since git's dir diff
/// links each working-tree file so; any other symlink compares by its target and is
/// [`Content::Special`].
///
/// # Errors
///
/// [`DirDiffError`] when either is not a directory, or an entry cannot be read or passes
/// `limit`.
pub fn changed_files(
    left: &Path,
    right: &Path,
    limit: ByteLimit,
) -> Result<Vec<ChangedFile>, DirDiffError> {
    let (left_entries, right_entries) = (walk(left)?, walk(right)?);
    let paths: BTreeSet<&PathBuf> = left_entries.keys().chain(right_entries.keys()).collect();
    let listed = paths
        .into_iter()
        .filter_map(|path| {
            compare(left_entries.get(path), right_entries.get(path), limit)
                .map(|found| {
                    found.map(|(change, content, blob)| {
                        (ChangedFile { path: path.clone(), change, content }, blob)
                    })
                })
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()?;
    with_rewrites(listed, limit, |file| {
        let root = if file.change == Change::Deleted { left } else { right };
        let path = root.join(&file.path);
        limit.read_file(&path).map_err(read_error(&path))
    })
}

/// What the rename and copy search needs of a regular file: on one side only, or the right
/// side of a modified path. Its bytes are read again only for a similarity pass.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Blob {
    id: BlobId,
    len: usize,
    lines: usize,
    binary: bool,
}

impl Blob {
    /// The blob of a file holding `bytes`.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] when the blob ID cannot be computed.
    pub(crate) fn of(bytes: &[u8]) -> Result<Self, VcsError> {
        Ok(Self {
            id: vcs_git::blob_id(bytes)?,
            len: bytes.len(),
            lines: count_lines(bytes),
            binary: rename::is_binary(bytes),
        })
    }
}

/// A listed file, with the blob of its regular file on one side only, or on the right side
/// of a modified path.
pub(crate) type Listed = (ChangedFile, Option<Blob>);

/// How a path differs, what it holds, and the blob of its regular file on one side only, or
/// on the right side of a modified path.
pub(crate) type Difference = (Change, Content, Option<Blob>);

/// `listed` with each added file that renames a deleted one turned into a rename, and the
/// deleted file dropped; then each added file left that copies a modified one turned into a
/// copy. Only listed files with a blob take part. `load` reads a listed file's bytes on its
/// one side, or on the right side of a modified path, for a similarity pass. The order stays:
/// a rename is listed at its new path.
///
/// # Errors
///
/// The first error `load` returns.
pub(crate) fn with_rewrites<E>(
    listed: Vec<Listed>,
    limit: ByteLimit,
    mut load: impl FnMut(&ChangedFile) -> Result<Vec<u8>, E>,
) -> Result<Vec<ChangedFile>, E> {
    let cache = rename_cache(limit);
    let max_lines = limit.max_lines();
    let locations: Vec<String> = listed.iter().map(|(file, _)| file.display_path()).collect();
    // Each kind's candidates, and the index in `listed` of each.
    let (mut deleted, mut modified, mut added) =
        (Candidates::new(), Candidates::new(), Candidates::new());
    for (ix, (file, blob)) in listed.iter().enumerate() {
        let Some(Blob { id, len, lines, binary }) = *blob else {
            continue;
        };
        // The similarity pass is a line diff, whose cost follows the lines.
        let exact_only = binary || lines > max_lines;
        let candidate = Candidate { id, location: locations[ix].as_bytes(), len, exact_only };
        let group = match file.change {
            Change::Deleted => &mut deleted,
            Change::Modified => &mut modified,
            Change::Added => &mut added,
            Change::Renamed { .. } | Change::Copied { .. } => continue,
        };
        group.push(candidate, ix);
    }
    // A file on disk can grow after the listing, so the limit is on the bytes compared too. An
    // empty file pairs with nothing.
    let mut load_at = |ix: usize| {
        let bytes = load(&listed[ix].0)?;
        Ok(if count_lines(&bytes) > max_lines { Vec::new() } else { bytes })
    };
    let found_renames =
        rename::renames(&deleted.candidates, &added.candidates, cache, |group, ix| {
            load_at(match group {
                rename::Group::Deleted => deleted.at[ix],
                rename::Group::Modified => modified.at[ix],
                rename::Group::Added => added.at[ix],
            })
        })?;
    let mut source: Vec<Option<(usize, Rewrite)>> = vec![None; listed.len()];
    let mut gone = vec![false; listed.len()];
    let mut renamed = vec![false; added.at.len()];
    for found in found_renames {
        let (from, to) = (deleted.at[found.deleted], added.at[found.added]);
        source[to] = Some((from, Rewrite::Rename));
        gone[from] = true;
        renamed[found.added] = true;
    }
    let mut open = Candidates::new();
    for ((candidate, &at), renamed) in added.candidates.iter().zip(&added.at).zip(renamed) {
        if !renamed {
            open.push(*candidate, at);
        }
    }
    let found_copies =
        rename::copies(&modified.candidates, &open.candidates, cache, |group, ix| {
            load_at(match group {
                rename::Group::Deleted => deleted.at[ix],
                rename::Group::Modified => modified.at[ix],
                rename::Group::Added => open.at[ix],
            })
        })?;
    for found in found_copies {
        source[open.at[found.added]] = Some((modified.at[found.modified], Rewrite::Copy));
    }
    let from: Vec<Option<(PathBuf, Content, Rewrite)>> = source
        .iter()
        .map(|from| {
            from.map(|(from, kind)| (listed[from].0.path.clone(), listed[from].0.content, kind))
        })
        .collect();
    Ok(listed
        .into_iter()
        .zip(from)
        .zip(gone)
        .filter(|(_, gone)| !gone)
        .map(|(((file, _), from), _)| match from {
            Some((from, content, kind)) => ChangedFile {
                change: match kind {
                    Rewrite::Rename => Change::Renamed { from },
                    Rewrite::Copy => Change::Copied { from },
                },
                content: file.content.both(content),
                ..file
            },
            None => file,
        })
        .collect())
}

/// The source bytes a similarity pass keeps for later comparisons under the read limit
/// `limit`: one file at the limit. With the added file and the source it compares, a pass
/// holds at most three times the limit.
fn rename_cache(limit: ByteLimit) -> usize {
    usize::try_from(limit.bytes()).unwrap_or(usize::MAX)
}

/// How an added file came from another listed file.
#[derive(Debug, Clone, Copy)]
enum Rewrite {
    Rename,
    Copy,
}

/// The candidates of one kind of change, and the index in the listing of each.
struct Candidates<'a> {
    candidates: Vec<Candidate<'a, BlobId>>,
    at: Vec<usize>,
}

impl<'a> Candidates<'a> {
    fn new() -> Self {
        Self { candidates: Vec::new(), at: Vec::new() }
    }

    fn push(&mut self, candidate: Candidate<'a, BlobId>, at: usize) {
        self.candidates.push(candidate);
        self.at.push(at);
    }
}

/// Whether `name` is the directory a VCS keeps its data in ([`Backend::store_dir`]), left out
/// at any depth. A git submodule or linked work tree holds a `.git` file, which is left out
/// too.
fn is_store(name: &OsStr) -> bool {
    BACKENDS.iter().any(|backend| name == backend.store_dir())
}

/// A non-directory entry below a root.
enum Entry {
    /// A regular file, or a symlink git's dir diff makes to one: the path that reads it.
    File(PathBuf),
    /// Anything else: a symlink's target, or none for a socket, FIFO or device. The target is
    /// compared as text: `Path` takes `a` and `a/` as equal.
    Special(Option<OsString>),
}

fn read_error(path: &Path) -> impl FnOnce(std::io::Error) -> DirDiffError + '_ {
    move |source| DirDiffError::Read { path: path.to_path_buf(), source }
}

/// The path of every non-directory entry below `root`, as [`walk`] finds them.
pub(crate) fn paths_below(root: &Path) -> Result<impl Iterator<Item = PathBuf>, DirDiffError> {
    Ok(walk(root)?.into_keys())
}

/// Every non-directory entry below `root`, by its path relative to `root`.
fn walk(root: &Path) -> Result<BTreeMap<PathBuf, Entry>, DirDiffError> {
    if !fs::metadata(root).map_err(read_error(root))?.is_dir() {
        return Err(DirDiffError::NotADirectory(root.to_path_buf()));
    }
    let mut found = BTreeMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(dir) = pending.pop() {
        let at = root.join(&dir);
        for item in fs::read_dir(&at).map_err(read_error(&at))? {
            let item = item.map_err(read_error(&at))?;
            let name = item.file_name();
            if is_store(&name) {
                continue;
            }
            let relative = dir.join(name);
            let path = item.path();
            let kind = item.file_type().map_err(read_error(&path))?;
            if kind.is_dir() {
                pending.push(relative);
            } else if kind.is_file() {
                found.insert(relative, Entry::File(path));
            } else if kind.is_symlink() {
                let entry = link(path, &relative)?;
                found.insert(relative, entry);
            } else {
                found.insert(relative, Entry::Special(None));
            }
        }
    }
    Ok(found)
}

/// The entry of the symlink `path`, at `relative` below its root: the file it names when
/// git's dir diff made it, else its target.
fn link(path: PathBuf, relative: &Path) -> Result<Entry, DirDiffError> {
    let target = fs::read_link(&path).map_err(read_error(&path))?;
    let to_file =
        into_work_tree(&target, relative) && fs::metadata(&path).is_ok_and(|meta| meta.is_file());
    Ok(if to_file { Entry::File(path) } else { Entry::Special(Some(target.into())) })
}

/// Whether `target` is `TREE/relative` for an absolute `TREE` that holds `.git`: the link
/// `git difftool --dir-diff` makes from its right directory to the work tree.
fn into_work_tree(target: &Path, relative: &Path) -> bool {
    target.is_absolute()
        && target.ends_with(relative)
        && target
            .ancestors()
            .nth(relative.components().count())
            .is_some_and(|tree| Git.is_root(tree))
}

/// How a path differs between its two entries, and the blob of a regular file on one side
/// only; `None` when it does not differ.
fn compare(
    left: Option<&Entry>,
    right: Option<&Entry>,
    limit: ByteLimit,
) -> Result<Option<Difference>, DirDiffError> {
    Ok(match (left, right) {
        (Some(entry), None) => {
            let (content, blob) = content_of(entry, limit)?;
            Some((Change::Deleted, content, blob))
        }
        (None, Some(entry)) => {
            let (content, blob) = content_of(entry, limit)?;
            Some((Change::Added, content, blob))
        }
        (Some(Entry::File(left)), Some(Entry::File(right))) => {
            let left_bytes = limit.read_file(left).map_err(read_error(left))?;
            let right_bytes = limit.read_file(right).map_err(read_error(right))?;
            if left_bytes == right_bytes {
                None
            } else {
                let content = decoded(&left_bytes).both(decoded(&right_bytes));
                Some((Change::Modified, content, Some(Blob::of(&right_bytes)?)))
            }
        }
        (Some(Entry::Special(Some(left))), Some(Entry::Special(Some(right)))) if left == right => {
            None
        }
        (Some(Entry::Special(_)), Some(right @ Entry::File(_))) => {
            let (_, blob) = content_of(right, limit)?;
            Some((Change::Modified, Content::Special, blob))
        }
        (Some(_), Some(_)) => Some((Change::Modified, Content::Special, None)),
        (None, None) => None,
    })
}

/// What `entry` holds, and a regular file's blob, read within `limit`.
fn content_of(entry: &Entry, limit: ByteLimit) -> Result<(Content, Option<Blob>), DirDiffError> {
    match entry {
        Entry::Special(_) => Ok((Content::Special, None)),
        Entry::File(path) => {
            let bytes = limit.read_file(path).map_err(read_error(path))?;
            Ok((decoded(&bytes), Some(Blob::of(&bytes)?)))
        }
    }
}

/// What a regular file's bytes hold: an image by its signature, else by spec §4.1's
/// decoding.
pub(crate) fn decoded(bytes: &[u8]) -> Content {
    if crate::image::sniff(bytes).is_some() {
        return Content::Image;
    }
    match Text::check(bytes) {
        Ok(_) => Content::Text,
        Err(DecodeError::Binary) => Content::Binary,
        Err(_) => Content::Undecodable,
    }
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::*;

    struct Dirs {
        _root: tempfile::TempDir,
        left: PathBuf,
        right: PathBuf,
    }

    impl Dirs {
        fn new(left: &[(&str, &[u8])], right: &[(&str, &[u8])]) -> Self {
            let root = tempfile::tempdir().unwrap();
            let (l, r) = (root.path().join("left"), root.path().join("right"));
            for (dir, files) in [(&l, left), (&r, right)] {
                std::fs::create_dir(dir).unwrap();
                for (name, bytes) in files {
                    let path = dir.join(name);
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, bytes).unwrap();
                }
            }
            Self { _root: root, left: l, right: r }
        }

        fn changed(&self) -> Vec<(String, Change, Content)> {
            changed_files(&self.left, &self.right, ByteLimit::DEFAULT)
                .unwrap()
                .into_iter()
                .map(|file| (file.display_path(), file.change.clone(), file.content))
                .collect()
        }
    }

    fn entry(path: &str, change: Change, content: Content) -> (String, Change, Content) {
        (path.to_owned(), change, content)
    }

    #[test]
    fn a_file_past_the_line_limit_pairs_only_with_one_of_the_same_bytes() {
        let long = vec![b'\n'; ByteLimit::DEFAULT.max_lines() + 1];
        let edited = [&long[..], b"more\n"].concat();
        let same = Dirs::new(&[("old.txt", &long)], &[("new.txt", &long)]);
        let renamed = Change::Renamed { from: "old.txt".into() };
        assert_eq!(same.changed(), [entry("new.txt", renamed, Content::Text)]);
        let changed = Dirs::new(&[("old.txt", &long)], &[("new.txt", &edited)]);
        assert_eq!(
            changed.changed(),
            [
                entry("new.txt", Change::Added, Content::Text),
                entry("old.txt", Change::Deleted, Content::Text),
            ]
        );
    }

    /// The files on disk can grow between the listing and the read for the similarity pass.
    #[test]
    fn a_file_that_grows_past_the_line_limit_after_the_listing_does_not_pair() {
        let listed = |name: &str, change, bytes: &[u8]| {
            let file = ChangedFile { path: name.into(), change, content: Content::Text };
            (file, Some(Blob::of(bytes).unwrap()))
        };
        let changes = |grown: &[u8]| {
            let files = vec![
                listed("new.txt", Change::Added, b"1\n2\n3\n"),
                listed("old.txt", Change::Deleted, b"1\n2\n"),
            ];
            let found = with_rewrites(files, ByteLimit::DEFAULT, |_| Ok::<_, ()>(grown.to_vec()));
            found.unwrap().into_iter().map(|file| file.change).collect::<Vec<_>>()
        };
        assert_eq!(changes(b"1\n2\n"), [Change::Renamed { from: "old.txt".into() }]);
        let long = vec![b'\n'; ByteLimit::DEFAULT.max_lines() + 1];
        assert_eq!(changes(&long), [Change::Added, Change::Deleted]);
    }

    #[test]
    fn lists_added_deleted_and_modified_files_by_path_and_leaves_out_equal_ones() {
        let dirs = Dirs::new(
            &[("b.txt", b"same\n"), ("src/a.rs", b"one\n"), ("src/gone.rs", b"x\n")],
            &[("b.txt", b"same\n"), ("src/a.rs", b"two\n"), ("new.md", b"n\n")],
        );
        assert_eq!(
            dirs.changed(),
            [
                entry("new.md", Change::Added, Content::Text),
                entry("src/a.rs", Change::Modified, Content::Text),
                entry("src/gone.rs", Change::Deleted, Content::Text),
            ]
        );
    }

    #[test]
    fn paths_sort_by_component_so_a_directory_comes_before_a_longer_sibling_name() {
        // Byte order puts "a-b" (0x2D) before "a/c" (0x2F); component order compares "a"
        // with "a-b" first.
        let dirs = Dirs::new(&[], &[("a-b", b"1\n"), ("a/c", b"2\n")]);
        assert_eq!(
            dirs.changed(),
            [
                entry("a/c", Change::Added, Content::Text),
                entry("a-b", Change::Added, Content::Text)
            ]
        );
    }

    #[test]
    fn vcs_directories_are_not_walked() {
        let dirs = Dirs::new(
            &[(".git/HEAD", b"a\n"), ("sub/.git", b"gitdir: x\n"), ("f", b"1\n")],
            &[(".git/HEAD", b"b\n"), (".jj/repo/store", b"s\n"), ("f", b"2\n")],
        );
        assert_eq!(dirs.changed(), [entry("f", Change::Modified, Content::Text)]);
    }

    #[test]
    fn identical_directories_list_nothing() {
        let dirs = Dirs::new(&[("x/y.txt", b"1\n")], &[("x/y.txt", b"1\n")]);
        assert_eq!(dirs.changed(), []);
    }

    #[test]
    fn an_empty_directory_on_one_side_lists_nothing() {
        let dirs = Dirs::new(&[], &[]);
        std::fs::create_dir_all(dirs.right.join("empty/deeper")).unwrap();
        assert_eq!(dirs.changed(), []);
    }

    #[test]
    fn a_file_on_one_side_and_a_directory_on_the_other_is_a_delete_and_an_add() {
        let dirs = Dirs::new(&[("a", b"file\n")], &[("a/b", b"inside\n")]);
        assert_eq!(
            dirs.changed(),
            [
                entry("a", Change::Deleted, Content::Text),
                entry("a/b", Change::Added, Content::Text)
            ]
        );
    }

    fn renamed(from: &str) -> Change {
        Change::Renamed { from: from.into() }
    }

    #[test]
    fn a_rename_is_listed_at_its_new_path() {
        let dirs = Dirs::new(
            &[("old.rs", b"body\n"), ("z.txt", b"z\n")],
            &[("a/new.rs", b"body\n"), ("z.txt", b"z2\n")],
        );
        assert_eq!(
            dirs.changed(),
            [
                entry("a/new.rs", renamed("old.rs"), Content::Text),
                entry("z.txt", Change::Modified, Content::Text),
            ]
        );
    }

    #[test]
    fn a_file_moved_and_edited_is_a_rename_while_it_keeps_half_its_bytes() {
        // "4\n" goes: 6 of 8 bytes stay. Of `far`, 2 of 8 stay.
        let dirs = Dirs::new(
            &[("src/a.rs", b"1\n2\n3\n4\n"), ("far.rs", b"1\n2\n3\n4\n")],
            &[("lib/a.rs", b"1\n2\n3\n5\n"), ("near.rs", b"1\n6\n7\n8\n")],
        );
        assert_eq!(
            dirs.changed(),
            [
                entry("far.rs", Change::Deleted, Content::Text),
                entry("lib/a.rs", renamed("src/a.rs"), Content::Text),
                entry("near.rs", Change::Added, Content::Text),
            ]
        );
    }

    #[test]
    fn a_rename_takes_the_greater_content_of_its_sides() {
        let dirs = Dirs::new(&[("a.bin", b"\0x\n")], &[("b.bin", b"\0x\n")]);
        assert_eq!(dirs.changed(), [entry("b.bin", renamed("a.bin"), Content::Binary)]);
        // A UTF-8 mark over a Latin-1 byte: the old side is undecodable. The new side keeps
        // 10 of its 17 bytes.
        let dirs = Dirs::new(
            &[("a", b"\xEF\xBB\xBF1\n2\n3\n4\n5\n6\n\xe9\n")],
            &[("b", b"0\n2\n3\n4\n5\n6\n7\n")],
        );
        assert_eq!(dirs.changed(), [entry("b", renamed("a"), Content::Undecodable)]);
        // Latin-1 without a mark is text: Windows-1252 decodes it.
        let dirs = Dirs::new(&[("a", b"1\n2\n3\n\xe9\n")], &[("b", b"1\n2\n3\n4\n")]);
        assert_eq!(dirs.changed(), [entry("b", renamed("a"), Content::Text)]);
    }

    #[test]
    fn empty_files_are_never_renames() {
        let dirs = Dirs::new(&[("a", b"")], &[("b", b"")]);
        assert_eq!(
            dirs.changed(),
            [entry("a", Change::Deleted, Content::Text), entry("b", Change::Added, Content::Text)]
        );
    }

    fn copied(from: &str) -> Change {
        Change::Copied { from: from.into() }
    }

    #[test]
    fn a_new_file_like_a_modified_file_is_a_copy() {
        // `y` keeps 6 of the 8 bytes of `x`'s new side.
        let dirs = Dirs::new(
            &[("x", b"1\n2\n3\n4\n")],
            &[("x", b"1\n2\n3\n5\n"), ("sub/y", b"1\n2\n3\n6\n"), ("z", b"1\n2\n3\n5\n")],
        );
        assert_eq!(
            dirs.changed(),
            [
                entry("sub/y", copied("x"), Content::Text),
                entry("x", Change::Modified, Content::Text),
                entry("z", copied("x"), Content::Text),
            ]
        );
    }

    #[test]
    fn a_copy_compares_with_the_modified_files_new_bytes() {
        // `y` holds `x`'s old bytes; `x`'s new bytes share none of them.
        let dirs =
            Dirs::new(&[("x", b"1\n2\n3\n4\n")], &[("x", b"a\nb\nc\nd\n"), ("y", b"1\n2\n3\n4\n")]);
        assert_eq!(
            dirs.changed(),
            [entry("x", Change::Modified, Content::Text), entry("y", Change::Added, Content::Text)]
        );
    }

    #[test]
    fn an_unchanged_or_deleted_file_is_no_copy_source() {
        // `c` holds the bytes of the unchanged `u`.
        let dirs = Dirs::new(&[("u", b"1\n2\n")], &[("u", b"1\n2\n"), ("c", b"1\n2\n")]);
        assert_eq!(dirs.changed(), [entry("c", Change::Added, Content::Text)]);
        // Two new files hold the deleted `d`'s bytes: the first renames it, the second is new.
        let dirs = Dirs::new(&[("d", b"p\nq\n")], &[("r1", b"p\nq\n"), ("r2", b"p\nq\n")]);
        assert_eq!(
            dirs.changed(),
            [entry("r1", renamed("d"), Content::Text), entry("r2", Change::Added, Content::Text)]
        );
    }

    #[test]
    fn renames_come_before_copies() {
        // `n` holds the bytes of both the deleted `d` and the modified `m`'s new side.
        let dirs = Dirs::new(
            &[("d", b"1\n2\n3\n4\n"), ("m", b"1\n2\n3\n9\n")],
            &[("m", b"1\n2\n3\n4\n"), ("n", b"1\n2\n3\n4\n")],
        );
        assert_eq!(
            dirs.changed(),
            [entry("m", Change::Modified, Content::Text), entry("n", renamed("d"), Content::Text)]
        );
    }

    #[test]
    fn a_copy_takes_the_greater_content_of_its_source() {
        let dirs = Dirs::new(&[("m", b"\0x\n")], &[("m", b"\0y\n"), ("c", b"\0y\n")]);
        assert_eq!(
            dirs.changed(),
            [
                entry("c", copied("m"), Content::Binary),
                entry("m", Change::Modified, Content::Binary)
            ]
        );
    }

    #[test]
    fn an_empty_file_is_never_a_copy() {
        let dirs = Dirs::new(&[("m", b"x\n")], &[("m", b""), ("c", b"")]);
        assert_eq!(
            dirs.changed(),
            [entry("c", Change::Added, Content::Text), entry("m", Change::Modified, Content::Text)]
        );
    }

    #[test]
    fn content_names_binary_and_undecodable_sides() {
        let dirs = Dirs::new(
            &[("both.bin", b"\x00a"), ("m.txt", b"text\n"), ("u.txt", b"ok\n")],
            &[
                ("both.bin", b"\x00b"),
                ("m.txt", b"\x00bin"),
                ("u.txt", b"\xFF\xFE\xFF"),
                ("n", b"\xEF\xBB\xBF\xC3"),
                ("w.txt", b"caf\xE9\n"),
            ],
        );
        assert_eq!(
            dirs.changed(),
            [
                entry("both.bin", Change::Modified, Content::Binary),
                entry("m.txt", Change::Modified, Content::Binary),
                entry("n", Change::Added, Content::Undecodable),
                entry("u.txt", Change::Modified, Content::Undecodable),
                entry("w.txt", Change::Added, Content::Text),
            ]
        );
    }

    const PNG_A: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDRa";
    const PNG_B: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDRb";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF";

    #[test]
    fn a_file_whose_every_side_is_an_image_is_an_image() {
        let dirs = Dirs::new(
            &[("a.png", PNG_A), ("as.jpg", PNG_A), ("gone.png", PNG_A)],
            &[("a.png", PNG_B), ("as.jpg", JPEG), ("new.png", b"\x89PNG\r\n\x1a\n\0new")],
        );
        assert_eq!(
            dirs.changed(),
            [
                entry("a.png", Change::Modified, Content::Image),
                entry("as.jpg", Change::Modified, Content::Image),
                entry("gone.png", Change::Deleted, Content::Image),
                entry("new.png", Change::Added, Content::Image),
            ]
        );
    }

    #[test]
    fn an_image_against_another_kind_of_file_is_binary() {
        let dirs = Dirs::new(
            &[("t.png", b"text\n"), ("b.png", b"\0bin"), ("u.png", PNG_A)],
            &[("t.png", PNG_A), ("b.png", PNG_B), ("u.png", b"\xEF\xBB\xBF\xC3")],
        );
        assert_eq!(
            dirs.changed(),
            [
                entry("b.png", Change::Modified, Content::Binary),
                entry("t.png", Change::Modified, Content::Binary),
                entry("u.png", Change::Modified, Content::Binary),
            ]
        );
    }

    #[test]
    fn a_renamed_image_stays_an_image() {
        let dirs = Dirs::new(&[("a.png", PNG_A)], &[("b.png", PNG_A)]);
        assert_eq!(dirs.changed(), [entry("b.png", renamed("a.png"), Content::Image)]);
    }

    #[test]
    fn content_of_two_sides_keeps_an_image_only_when_both_are_images() {
        use Content::{Binary, Image, Special, Text, Undecodable};
        let cases = [
            (Image, Image, Image),
            (Image, Text, Binary),
            (Text, Image, Binary),
            (Image, Undecodable, Binary),
            (Image, Binary, Binary),
            (Image, Special, Special),
            (Text, Undecodable, Undecodable),
            (Text, Text, Text),
        ];
        for (one, other, both) in cases {
            assert_eq!(one.both(other), both, "{one:?} and {other:?}");
        }
    }

    #[test]
    fn only_a_text_file_or_an_image_opens() {
        let file = |content| ChangedFile { path: "a".into(), change: Change::Added, content };
        assert!(file(Content::Text).opens());
        assert!(file(Content::Image).opens());
        assert!(!file(Content::Binary).opens());
        assert!(!file(Content::Undecodable).opens());
        assert!(!file(Content::Special).opens());
    }

    #[test]
    fn the_display_path_joins_components_with_a_slash() {
        let file = ChangedFile {
            path: ["src", "deep", "a.rs"].iter().collect(),
            change: Change::Modified,
            content: Content::Text,
        };
        assert_eq!(file.display_path(), "src/deep/a.rs");
    }

    #[test]
    fn pair_tells_two_directories_from_two_files_and_refuses_a_mix() {
        let dirs = Dirs::new(&[("f", b"x")], &[("g", b"y")]);
        let (file, other) = (dirs.left.join("f"), dirs.right.join("g"));
        let missing = dirs.left.join("missing");
        assert_eq!(pair(&dirs.left, &dirs.right).unwrap(), Pair::Directories);
        assert_eq!(pair(&file, &other).unwrap(), Pair::Files);
        assert_eq!(pair(&missing, &other).unwrap(), Pair::Files);
        for (left, right) in [(&dirs.left, &file), (&file, &dirs.left)] {
            let error = pair(left, right).unwrap_err();
            assert!(
                matches!(&error, DirDiffError::Mixed { dir, other }
                    if *dir == dirs.left && *other == file),
                "{error:?}"
            );
        }
        let error = pair(&missing, &dirs.right).unwrap_err();
        assert!(
            matches!(&error, DirDiffError::Mixed { dir, other }
                if *dir == dirs.right && *other == missing),
            "{error:?}"
        );
    }

    #[test]
    fn a_side_that_is_a_file_is_refused() {
        let dirs = Dirs::new(&[("f", b"x")], &[]);
        let file = dirs.left.join("f");
        let error = changed_files(&file, &dirs.right, ByteLimit::DEFAULT).unwrap_err();
        assert!(matches!(&error, DirDiffError::NotADirectory(path) if *path == file), "{error:?}");
        let error = changed_files(&dirs.right, &file, ByteLimit::DEFAULT).unwrap_err();
        assert!(matches!(&error, DirDiffError::NotADirectory(path) if *path == file), "{error:?}");
    }

    #[test]
    fn a_missing_side_is_a_read_error_naming_it() {
        let dirs = Dirs::new(&[], &[]);
        let missing = dirs.left.join("missing");
        let error = changed_files(&missing, &dirs.right, ByteLimit::DEFAULT).unwrap_err();
        assert!(
            matches!(&error, DirDiffError::Read { path, source }
                if *path == missing && source.kind() == ErrorKind::NotFound),
            "{error:?}"
        );
    }

    #[cfg(unix)]
    mod links {
        use std::os::unix::fs::symlink;

        use super::*;

        #[test]
        fn a_symlink_is_never_a_rename() {
            let dirs = Dirs::new(&[], &[]);
            symlink("t", dirs.left.join("a")).unwrap();
            symlink("t", dirs.right.join("b")).unwrap();
            assert_eq!(
                dirs.changed(),
                [
                    entry("a", Change::Deleted, Content::Special),
                    entry("b", Change::Added, Content::Special)
                ]
            );
        }

        /// `t/` resolves only where `t` is a directory. `Path` takes the two as equal.
        #[test]
        fn a_slash_added_to_a_links_target_is_a_change() {
            let dirs = Dirs::new(&[], &[]);
            symlink("t", dirs.left.join("a")).unwrap();
            symlink("t/", dirs.right.join("a")).unwrap();
            assert_eq!(dirs.changed(), [entry("a", Change::Modified, Content::Special)]);
        }

        #[test]
        fn a_link_that_becomes_a_file_is_a_copy_source_and_a_file_that_becomes_a_link_is_not() {
            // jj counts a modified path by its new entry: a file is a source, a link not.
            let dirs = Dirs::new(&[("b", b"1\n2\n")], &[("a", b"1\n2\n"), ("c", b"1\n2\n")]);
            symlink("t", dirs.left.join("a")).unwrap();
            symlink("t", dirs.right.join("b")).unwrap();
            assert_eq!(
                dirs.changed(),
                [
                    entry("a", Change::Modified, Content::Special),
                    entry("b", Change::Modified, Content::Special),
                    entry("c", copied("a"), Content::Special),
                ]
            );
        }

        /// A git work tree holding `files`, as `git difftool --dir-diff` links into.
        fn work_tree(files: &[(&str, &[u8])]) -> tempfile::TempDir {
            let tree = tempfile::tempdir().unwrap();
            std::fs::create_dir(tree.path().join(".git")).unwrap();
            for (name, bytes) in files {
                let path = tree.path().join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, bytes).unwrap();
            }
            tree
        }

        #[test]
        fn a_link_to_the_same_path_in_a_work_tree_counts_as_that_file() {
            // git's dir diff links each working-tree file into the right directory.
            let dirs = Dirs::new(&[("same", b"1\n"), ("edit", b"1\n"), ("sub/f", b"1\n")], &[]);
            let tree_dir = work_tree(&[("same", b"1\n"), ("edit", b"2\n"), ("sub/f", b"3\n")]);
            let tree = tree_dir.path();
            std::fs::create_dir(dirs.right.join("sub")).unwrap();
            for name in ["same", "edit", "sub/f"] {
                symlink(tree.join(name), dirs.right.join(name)).unwrap();
            }
            assert_eq!(
                dirs.changed(),
                [
                    entry("edit", Change::Modified, Content::Text),
                    entry("sub/f", Change::Modified, Content::Text)
                ]
            );
        }

        #[test]
        fn a_link_to_an_absolute_file_outside_a_work_tree_is_special() {
            // A link committed to a repository, to a file outside it: never read or written.
            let dirs = Dirs::new(&[("cfg", b"secret\n")], &[]);
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join("cfg"), b"secret\n").unwrap();
            symlink(outside.path().join("cfg"), dirs.right.join("cfg")).unwrap();
            assert_eq!(dirs.changed(), [entry("cfg", Change::Modified, Content::Special)]);
        }

        #[test]
        fn a_link_to_another_path_in_a_work_tree_is_special() {
            let dirs = Dirs::new(&[], &[]);
            let tree_dir = work_tree(&[("b", b"1\n"), ("d/a", b"1\n")]);
            symlink(tree_dir.path().join("b"), dirs.right.join("a")).unwrap();
            symlink(tree_dir.path().join("d/a"), dirs.right.join("c")).unwrap();
            assert_eq!(
                dirs.changed(),
                [
                    entry("a", Change::Added, Content::Special),
                    entry("c", Change::Added, Content::Special)
                ]
            );
        }

        #[test]
        fn a_relative_link_compares_by_target() {
            let dirs =
                Dirs::new(&[("t1", b"x\n"), ("t2", b"x\n")], &[("t1", b"x\n"), ("t2", b"x\n")]);
            symlink("t1", dirs.left.join("kept")).unwrap();
            symlink("t1", dirs.right.join("kept")).unwrap();
            // Both targets hold the same bytes; the target differs.
            symlink("t1", dirs.left.join("moved")).unwrap();
            symlink("t2", dirs.right.join("moved")).unwrap();
            symlink("t1", dirs.right.join("added")).unwrap();
            assert_eq!(
                dirs.changed(),
                [
                    entry("added", Change::Added, Content::Special),
                    entry("moved", Change::Modified, Content::Special),
                ]
            );
        }

        #[test]
        fn a_link_on_one_side_and_a_file_on_the_other_is_special() {
            let dirs = Dirs::new(&[("a", b"t1")], &[("t1", b"t1")]);
            symlink("t1", dirs.right.join("a")).unwrap();
            assert_eq!(
                dirs.changed(),
                [
                    entry("a", Change::Modified, Content::Special),
                    entry("t1", Change::Added, Content::Text),
                ]
            );
        }

        #[test]
        fn a_link_to_a_directory_is_special_and_not_followed() {
            let dirs = Dirs::new(&[], &[("d/f", b"1\n")]);
            symlink(dirs.right.join("d"), dirs.right.join("loop")).unwrap();
            assert_eq!(
                dirs.changed(),
                [
                    entry("d/f", Change::Added, Content::Text),
                    entry("loop", Change::Added, Content::Special),
                ]
            );
        }

        #[test]
        fn a_dangling_absolute_link_is_special() {
            let dirs = Dirs::new(&[], &[]);
            symlink(dirs.left.join("nowhere"), dirs.right.join("dangling")).unwrap();
            assert_eq!(dirs.changed(), [entry("dangling", Change::Added, Content::Special)]);
        }
    }
}
