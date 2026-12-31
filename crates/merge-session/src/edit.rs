//! `edit LEFT RIGHT OUTPUT`: the changes between two versions of a file, each kept or dropped
//! in OUTPUT, as jj runs a diff editor (spec §6.1, §7.1).
//!
//! A selection is a merge whose base and left are the same text: every change is right's, so
//! the automatic result is right and dropping a change picks left.

use std::ffi::{OsStr, OsString};
use std::io::{BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use merge_content::{ByteLimit, LimitError};
use merge_core::document::{FileChange, Labels, MergeDocument, MergeOptions, Purpose};
use merge_core::journal::{InputHasher, InputHashes};
use merge_core::markers::has_conflict_start;
use merge_core::merge3::{Inputs, Semantics};
use merge_core::text::{DecodeError, Encoding, Text};
use merge_syntax::language::Language;
use vcs_git::select::Pick;

use crate::invocation::Edit;
use crate::io::{self, ModeReader, WriteError};
use crate::origin::jj_diff_copy;
use crate::{EncodedOutput, SessionError, align, check_output_dir, decode_text, read_text};

/// What is at a path in one of the trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Version {
    /// Nothing, or a directory: the path is no file.
    Absent,
    File {
        content: Content,
        bytes: u64,
        executable: bool,
    },
    /// A symbolic link and the path it holds, compared as the text it is: `Path` takes `a` and
    /// `a/` as equal, and a link to a file resolves only without the slash.
    Link(OsString),
}

/// What a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Text(Encoding),
    /// Bytes that are no text triad decodes.
    Binary,
    /// Past the size limit, so not read.
    TooLarge,
}

/// A path's version as [`Version::read`] finds it.
struct Found {
    version: Version,
    /// Its text, when it has one within the limit.
    text: Option<Text>,
    /// The bytes of a pipe or an open file, which give them once, and of OUTPUT itself, which
    /// a save replaces: a save that takes the version whole needs them.
    kept: Option<Arc<[u8]>>,
}

impl Found {
    /// `version`, which is at `path`, as read before, with the bytes kept of it: its text
    /// when they are within `limit`. A version without bytes has no text: no file, or a link.
    fn stored(
        version: Version,
        kept: Option<&Arc<[u8]>>,
        path: &Path,
        limit: ByteLimit,
    ) -> Result<Self, SessionError> {
        let Some(bytes) = kept else {
            return Ok(version.into());
        };
        limit.check(bytes.len() as u64).map_err(|error| SessionError::Read {
            path: path.to_owned(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
        })?;
        Ok(Self {
            version,
            text: decode_text(bytes.to_vec(), limit).ok(),
            kept: Some(Arc::clone(bytes)),
        })
    }
}

impl From<Version> for Found {
    /// A version without content.
    fn from(version: Version) -> Self {
        Self { version, text: None, kept: None }
    }
}

impl Version {
    /// What is at `path`, `depth` directories below its tree's root, and its text when it has
    /// one within `limit`, executable or not to `reader`. Behind a link in the tree there is
    /// nothing: the link is the tree's entry. A pipe or an open file ([`is_open_file`]), or
    /// OUTPUT itself (`is_output`), past `limit` is an error, since its bytes cannot be kept.
    fn read(
        path: &Path,
        depth: usize,
        reader: ModeReader,
        limit: ByteLimit,
        is_output: bool,
    ) -> Result<Found, SessionError> {
        let fail = |source| SessionError::Read { path: path.to_owned(), source };
        let open_file = is_open_file(path);
        let found = if open_file {
            Some(std::fs::metadata(path).map_err(fail)?).filter(|found| !found.is_dir())
        } else {
            entry_at(path, depth)?
        };
        let Some(metadata) = found else {
            return Ok(Self::Absent.into());
        };
        if metadata.is_symlink() {
            return Ok(Self::Link(std::fs::read_link(path).map_err(fail)?.into()).into());
        }
        let read_once = open_file || !metadata.is_file() || is_output;
        let file = |content, bytes| Self::File {
            content,
            bytes,
            executable: io::is_executable(&metadata, reader),
        };
        let bytes = match limit.read_file(path) {
            Ok(bytes) => bytes,
            Err(error) if is_limit(&error) && !read_once => {
                return Ok(file(Content::TooLarge, metadata.len()).into());
            }
            Err(error) => return Err(fail(error)),
        };
        let length = bytes.len() as u64;
        // The decoding takes the bytes, and a file is read again when they are needed.
        let kept = read_once.then(|| Arc::from(bytes.as_slice()));
        Ok(match decode_text(bytes, limit) {
            Ok(text) => Found {
                version: file(Content::Text(text.encoding()), length),
                text: Some(text),
                kept,
            },
            Err(DecodeError::TooManyLines { .. }) => {
                Found { version: file(Content::TooLarge, length), text: None, kept }
            }
            Err(_) => Found { version: file(Content::Binary, length), text: None, kept },
        })
    }

    /// Add the version, which is at `path`, to `hasher`.
    fn hash(&self, path: &Path, hasher: &mut InputHasher) -> Result<(), SessionError> {
        const ABSENT: &[u8] = b"absent";
        const FILE: &[u8] = b"file";
        const EXECUTABLE: &[u8] = b"executable";
        const LINK: &[u8] = b"link";
        match self {
            Self::Absent => hasher.part(ABSENT),
            Self::Link(target) => {
                hasher.part(LINK);
                hasher.part(target.as_encoded_bytes());
            }
            Self::File { bytes, executable, .. } => {
                hasher.part(if *executable { EXECUTABLE } else { FILE });
                std::fs::File::open(path)
                    .and_then(|file| hasher.stream(*bytes, BufReader::new(file)))
                    .map_err(|source| SessionError::Read { path: path.to_owned(), source })?;
            }
        }
        Ok(())
    }

    pub(crate) fn executable(&self) -> Option<bool> {
        match self {
            Self::File { executable, .. } => Some(*executable),
            Self::Absent | Self::Link(_) => None,
        }
    }
}

/// Whether `path` names a file the process holds open, as shell process substitution passes
/// one. On Linux it is a symbolic link, and what it leads to is the input. On macOS a second
/// read goes on where the first ended.
fn is_open_file(path: &Path) -> bool {
    const STDIN: &str = "/dev/stdin";
    const DIRS: [&str; 2] = ["/dev/fd", "/proc/self/fd"];
    path == Path::new(STDIN)
        || path.parent().is_some_and(|dir| DIRS.iter().any(|known| dir == Path::new(known)))
}

/// The metadata of the file or link at `path`, `depth` directories below its tree's root; none
/// for a directory. Behind a link in the tree there is nothing: the link is the tree's entry.
fn entry_at(path: &Path, depth: usize) -> Result<Option<std::fs::Metadata>, SessionError> {
    let fail = |source| SessionError::Read { path: path.to_owned(), source };
    if io::link_above(path, depth).map_err(fail)?.is_some() {
        return Ok(None);
    }
    Ok(io::metadata_of(path).map_err(fail)?.filter(|found| !found.is_dir()))
}

/// Refuse what is at `path` in a tree, `depth` directories below its root, when it is neither a
/// file nor a link. A read of a named pipe would wait for a writer.
pub(crate) fn check_kind(path: &Path, depth: usize) -> Result<(), SessionError> {
    match entry_at(path, depth)? {
        Some(found) if !found.is_file() && !found.is_symlink() => Err(SessionError::Read {
            path: path.to_owned(),
            source: std::io::Error::other("it is no regular file"),
        }),
        _ => Ok(()),
    }
}

/// What a path of git's working tree holds, to tell whether another program changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OnDisk {
    /// Nothing, or a directory.
    Absent,
    File {
        length: u64,
        executable: bool,
        hash: InputHashes,
    },
    Link(OsString),
}

impl OnDisk {
    /// What is at `path`, `depth` directories below its tree's root. None for a file of more
    /// than `most` bytes and for a named pipe, socket or device, none of which is opened.
    pub(crate) fn read(path: &Path, depth: usize, most: u64) -> Result<Option<Self>, SessionError> {
        let fail = |source| SessionError::Read { path: path.to_owned(), source };
        let Some(metadata) = entry_at(path, depth)? else {
            return Ok(Some(Self::Absent));
        };
        if metadata.is_symlink() {
            return Ok(Some(Self::Link(std::fs::read_link(path).map_err(fail)?.into())));
        }
        let length = metadata.len();
        if !metadata.is_file() || length > most {
            return Ok(None);
        }
        let mut hasher = InputHasher::default();
        std::fs::File::open(path)
            .and_then(|file| hasher.stream(length, BufReader::new(file.take(length))))
            .map_err(fail)?;
        let executable = io::is_executable(&metadata, ModeReader::Git);
        Ok(Some(Self::File { length, executable, hash: hasher.finish() }))
    }

    fn length(&self) -> u64 {
        match self {
            Self::File { length, .. } => *length,
            Self::Absent | Self::Link(_) => 0,
        }
    }
}

/// The text of an absent file.
fn empty() -> Text {
    Text::from_utf8(String::new())
}

/// Whether `side` is `output` by another name.
fn same_path(side: &Path, output: &Path) -> bool {
    side == output || resolved(side).is_some_and(|side| resolved(output).as_ref() == Some(&side))
}

/// `path` with its links resolved through the nearest ancestor that exists.
fn resolved(path: &Path) -> Option<PathBuf> {
    dunce::canonicalize(path).ok().or_else(|| {
        path.ancestors().skip(1).find_map(|ancestor| {
            // A bare name's directory is the empty path, which names the working directory.
            let dir = if ancestor.as_os_str().is_empty() { Path::new(".") } else { ancestor };
            let resolved = dunce::canonicalize(dir).ok()?;
            let suffix = path.strip_prefix(ancestor).ok()?;
            Some(resolved.join(suffix))
        })
    })
}

/// Whether a read failed because the file passes the [`ByteLimit`].
fn is_limit(error: &std::io::Error) -> bool {
    error.get_ref().is_some_and(<dyn std::error::Error + Send + Sync>::is::<LimitError>)
}

/// Where the executable bits of a path's two versions are.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Bits {
    /// On the files themselves, as this reader takes them.
    Files(ModeReader),
    /// Beside them, for copies of what git records: a file on Windows holds no bit.
    Recorded([bool; 2]),
}

impl Bits {
    /// Whose rule a file's bit goes by.
    fn reader(self) -> ModeReader {
        match self {
            Self::Files(reader) => reader,
            // Only git's versions are recorded.
            Self::Recorded(_) => ModeReader::Git,
        }
    }
}

/// Where a selection goes: OUTPUT, and the two versions it chooses between.
#[derive(Debug, Clone)]
pub struct Target {
    paths: [PathBuf; 2],
    versions: [Version; 2],
    /// The bytes of each version that can be read only once.
    kept: [Option<Arc<[u8]>>; 2],
    /// Whether each version is OUTPUT itself, which a save replaces.
    outputs: [bool; 2],
    bits: Bits,
    output: PathBuf,
    /// How many directories OUTPUT is below its tree's root, as far as that is known.
    depth: usize,
    change: FileChange,
}

/// What a save makes of one path of a tree.
#[derive(Debug)]
pub enum Chosen {
    /// The path's version on a side, 0 before the change and 1 after it.
    Side(usize),
    /// The selection a document's output holds.
    Edited(EncodedOutput),
}

/// The texts before and after a change that has lines to choose from.
pub(crate) type Lines = Option<(Text, Text)>;

impl Target {
    /// Read `edit`'s two versions, whose paths are `depth` directories below their trees'
    /// roots, the text of each within `limit` and its executable bit from `bits`.
    pub(crate) fn read(
        edit: &Edit,
        depth: usize,
        bits: Bits,
        limit: ByteLimit,
    ) -> Result<(Self, Lines), SessionError> {
        let outputs = [&edit.left, &edit.right].map(|side| same_path(side, &edit.output));
        let read =
            |side: &Path, is_output| Version::read(side, depth, bits.reader(), limit, is_output);
        let found = [read(&edit.left, outputs[0])?, read(&edit.right, outputs[1])?];
        Ok(Self::of(edit, depth, bits, found, outputs))
    }

    /// Read the texts of `edit`, the versions this target was read from, again within `limit`.
    /// A side that is OUTPUT, or whose bytes are kept, is as read before: a save may have
    /// replaced it since. Another side that is no longer a file or link is an error, unread.
    pub(crate) fn reread(
        &self,
        edit: &Edit,
        limit: ByteLimit,
    ) -> Result<(Self, Lines), SessionError> {
        let read = |side: usize, path: &Path| {
            let kept = self.kept[side].as_ref();
            if self.outputs[side] || kept.is_some() {
                return Found::stored(self.versions[side].clone(), kept, path, limit);
            }
            check_kind(path, self.depth)?;
            Version::read(path, self.depth, self.bits.reader(), limit, false)
        };
        let found = [read(0, &edit.left)?, read(1, &edit.right)?];
        Ok(Self::of(edit, self.depth, self.bits, found, self.outputs))
    }

    /// The target of `edit`'s two versions as `found`, and their lines to choose from.
    fn of(
        edit: &Edit,
        depth: usize,
        bits: Bits,
        found: [Found; 2],
        outputs: [bool; 2],
    ) -> (Self, Lines) {
        let [
            Found { version: mut left, text: before, kept: kept_left },
            Found { version: mut right, text: after, kept: kept_right },
        ] = found;
        if let Bits::Recorded(recorded) = bits {
            for (version, bit) in [&mut left, &mut right].into_iter().zip(recorded) {
                if let Version::File { executable, .. } = version {
                    *executable = bit;
                }
            }
        }
        let lines = match (before, after) {
            (Some(l), Some(r)) if l.content() != r.content() || left == right => Some((l, r)),
            (None, Some(r)) if left == Version::Absent && !r.content().is_empty() => {
                Some((empty(), r))
            }
            (Some(l), None) if right == Version::Absent && !l.content().is_empty() => {
                Some((l, empty()))
            }
            _ => None,
        };
        let change = match (&lines, left.executable(), right.executable()) {
            (None, ..) => FileChange::Whole,
            (_, Some(false), Some(true)) => FileChange::Executable,
            (_, Some(true), Some(false)) => FileChange::Plain,
            _ => FileChange::None,
        };
        let target = Self {
            paths: [edit.left.clone(), edit.right.clone()],
            versions: [left, right],
            kept: [kept_left, kept_right],
            outputs,
            bits,
            output: edit.output.clone(),
            depth,
            change,
        };
        (target, lines)
    }

    /// Whether the two versions differ.
    pub(crate) fn changes(&self) -> Result<bool, SessionError> {
        let [left, right] = &self.versions;
        if left != right {
            return Ok(true);
        }
        if !matches!(right, Version::File { .. }) {
            return Ok(false);
        }
        let [before, after] = &self.paths;
        let same = std::fs::File::open(before)
            .and_then(|mut before| io::same_bytes(after, &mut before))
            .map_err(|source| SessionError::Read { path: after.clone(), source })?;
        Ok(!same)
    }

    /// Add both versions to `hasher`: what each is, its bytes, its executable bit.
    pub(crate) fn hash(&self, hasher: &mut InputHasher) -> Result<(), SessionError> {
        self.versions
            .iter()
            .zip(&self.paths)
            .try_for_each(|(version, path)| version.hash(path, hasher))
    }

    /// The version after the change, as [`OnDisk::read`] finds it.
    pub(crate) fn after(&self, limit: ByteLimit) -> Result<Option<OnDisk>, SessionError> {
        let [_, path] = &self.paths;
        OnDisk::read(path, self.depth, limit.bytes())
    }

    /// Whether OUTPUT is still as `known`. A longer file is not, and is not opened.
    pub(crate) fn output_is(&self, known: &OnDisk) -> Result<bool, SessionError> {
        let now = OnDisk::read(&self.output, self.depth, known.length())?;
        Ok(now.as_ref() == Some(known))
    }

    /// What OUTPUT holds after a save of `chosen`, which can be longer than `limit`: a
    /// selection can keep the lines of both versions.
    pub(crate) fn saved(
        &self,
        chosen: &Chosen,
        limit: ByteLimit,
    ) -> Result<Option<OnDisk>, SessionError> {
        let written = match chosen {
            Chosen::Side(_) => 0,
            Chosen::Edited(encoded) => encoded.bytes.len() as u64,
        };
        OnDisk::read(&self.output, self.depth, limit.bytes().max(written))
    }

    /// What `chosen` puts at the path of an index.
    pub(crate) fn pick(&self, chosen: &Chosen) -> Result<Pick, SessionError> {
        let side = match chosen {
            Chosen::Side(side) => *side,
            Chosen::Edited(encoded) if self.whole() => encoded.file,
            Chosen::Edited(encoded) if self.emptied(encoded) => return Ok(Pick::Absent),
            Chosen::Edited(encoded) => {
                return Ok(Pick::File { bytes: encoded.bytes.clone(), side: encoded.file });
            }
        };
        let path = &self.paths[side];
        Ok(match &self.versions[side] {
            Version::Absent => Pick::Absent,
            Version::Link(target) => Pick::Link(target.into()),
            Version::File { .. } => Pick::File {
                bytes: std::fs::read(path)
                    .map_err(|source| SessionError::Read { path: path.clone(), source })?,
                side,
            },
        })
    }

    /// Whether a save of `chosen` leaves a file or link at OUTPUT.
    pub(crate) fn leaves_file(&self, chosen: &Chosen) -> bool {
        match chosen {
            Chosen::Side(side) => self.versions[*side] != Version::Absent,
            Chosen::Edited(encoded) if self.whole() => {
                self.versions[encoded.file] != Version::Absent
            }
            Chosen::Edited(encoded) => !self.emptied(encoded),
        }
    }

    /// Whether `encoded` leaves no text of an added or deleted file, which is then absent.
    fn emptied(&self, encoded: &EncodedOutput) -> bool {
        encoded.empty && self.versions.contains(&Version::Absent)
    }

    /// Remove the empty directories at OUTPUT, for a file or link to take their place. Behind a
    /// link they are none of the tree's.
    pub(crate) fn make_room(&self) -> Result<(), WriteError> {
        self.check_links()?;
        io::remove_empty_dir(&self.output)
    }

    /// Make OUTPUT what `chosen` holds.
    pub(crate) fn write_chosen(
        &self,
        chosen: &Chosen,
        before_replace: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        match chosen {
            Chosen::Side(side) => self.write_whole_checked(*side, before_replace),
            Chosen::Edited(encoded) => self.write_checked(encoded, before_replace),
        }
    }

    #[must_use]
    pub fn output(&self) -> &Path {
        &self.output
    }

    /// The path before the change and after it.
    #[must_use]
    pub fn versions(&self) -> &[Version; 2] {
        &self.versions
    }

    /// Whether the path is kept or dropped whole.
    #[must_use]
    pub fn whole(&self) -> bool {
        self.change == FileChange::Whole
    }

    /// Whether OUTPUT is already a file, executable or not, with the bytes `open` gives.
    fn holds<R: std::io::Read>(
        &self,
        executable: bool,
        open: impl FnOnce() -> std::io::Result<R>,
    ) -> Result<bool, WriteError> {
        open()
            .and_then(|mut bytes| {
                io::file_holds(&self.output, &mut bytes, executable, self.bits.reader())
            })
            .map_err(|source| WriteError { path: self.output.clone(), source })
    }

    /// Whether OUTPUT is already a link to `target`.
    fn links_to(&self, target: &OsStr) -> Result<bool, WriteError> {
        let fail = |source| WriteError { path: self.output.clone(), source };
        let is_link =
            io::metadata_of(&self.output).map_err(fail)?.is_some_and(|found| found.is_symlink());
        Ok(is_link && std::fs::read_link(&self.output).map_err(fail)?.as_os_str() == target)
    }

    /// Make OUTPUT the path's version on `side`, 0 before the change and 1 after it.
    ///
    /// # Errors
    ///
    /// [`WriteError`] when OUTPUT cannot be written.
    pub fn write_whole(&self, side: usize) -> Result<(), WriteError> {
        self.write_whole_checked(side, &|| Ok(()))
    }

    fn write_whole_checked(
        &self,
        side: usize,
        before_replace: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        if self.versions[side] == Version::Absent {
            before_replace()?;
            return self.remove();
        }
        self.check_links()?;
        match (&self.versions[side], &self.kept[side]) {
            (Version::File { executable, .. }, Some(bytes)) => {
                self.write_bytes(bytes, *executable, before_replace)
            }
            (Version::File { executable, .. }, None)
                if self.holds(*executable, || std::fs::File::open(&self.paths[side]))? =>
            {
                Ok(())
            }
            (Version::Absent, _) => Ok(()),
            (Version::File { executable, .. }, None) => {
                io::copy_file(&self.paths[side], &self.output, *executable, before_replace)
            }
            (Version::Link(target), _) if self.links_to(target)? => Ok(()),
            (Version::Link(target), _) => {
                io::write_link(Path::new(target), &self.output, before_replace)
            }
        }
    }

    /// Make OUTPUT the selection `encoded` holds. An added or deleted file with no text left
    /// is absent.
    ///
    /// # Errors
    ///
    /// [`WriteError`] when OUTPUT cannot be written.
    pub(crate) fn write(&self, encoded: &EncodedOutput) -> Result<(), WriteError> {
        self.write_checked(encoded, &|| Ok(()))
    }

    fn write_checked(
        &self,
        encoded: &EncodedOutput,
        before_replace: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        if self.whole() {
            return self.write_whole_checked(encoded.file, before_replace);
        }
        if self.emptied(encoded) {
            before_replace()?;
            return self.remove();
        }
        self.check_links()?;
        // The side that has no file gives no mode.
        let executable = self.versions[encoded.file]
            .executable()
            .or_else(|| self.versions.iter().find_map(Version::executable));
        self.write_bytes(&encoded.bytes, executable.unwrap_or_default(), before_replace)
    }

    /// Make OUTPUT a file of `bytes`, unless it is one already.
    fn write_bytes(
        &self,
        bytes: &[u8],
        executable: bool,
        before_replace: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        if self.holds(executable, || Ok(bytes))? {
            return Ok(());
        }
        io::write_file(&self.output, bytes, executable, before_replace)
    }

    /// The link in OUTPUT's tree that OUTPUT is behind.
    fn link_above(&self) -> Result<Option<&Path>, WriteError> {
        io::link_above(&self.output, self.depth)
            .map_err(|source| WriteError { path: self.output.clone(), source })
    }

    /// Remove OUTPUT. Behind a link there is no file of the tree to remove.
    pub(crate) fn remove(&self) -> Result<(), WriteError> {
        match self.link_above()? {
            Some(_) => Ok(()),
            None => io::remove_file(&self.output),
        }
    }

    /// Refuse to write OUTPUT through a link of its tree, to a file that is none of the tree's.
    fn check_links(&self) -> Result<(), WriteError> {
        self.link_above()?.map_or(Ok(()), |link| {
            let source = std::io::Error::other(format!("{} is a link", link.display()));
            Err(WriteError { path: self.output.clone(), source })
        })
    }
}

/// The options a selection aligns with, whatever the settings file says: jj's hunks, by line,
/// comparing every byte. An ignored difference would be kept without being shown. `file` is
/// the change to the file itself.
#[must_use]
pub fn options(file: FileChange) -> MergeOptions {
    MergeOptions {
        semantics: Semantics::Jj,
        purpose: Purpose::Selection { file },
        ..MergeOptions::default()
    }
}

/// Read `edit`'s two versions, the text of each within `limit`, with every change kept, and
/// where the selection goes. A path with no lines to choose from, such as a binary file, a
/// link or a change of mode or encoding alone, gives a document of empty texts. None when jj
/// passes a path neither tree holds, such as a submodule: there is nothing to choose.
///
/// # Errors
///
/// [`SessionError`] when a version cannot be read, neither is there, or OUTPUT's directory is
/// missing.
pub fn load(
    edit: &Edit,
    cwd: &Path,
    limit: ByteLimit,
) -> Result<Option<(MergeDocument, Target)>, SessionError> {
    let depth = jj_diff_copy(&edit.output, cwd)
        .and_then(|path| path.parent().map(|dir| dir.components().count()))
        .unwrap_or_default();
    let (target, lines) = Target::read(edit, depth, Bits::Files(ModeReader::Jj), limit)?;
    match &target.versions {
        [Version::Absent, Version::Absent] => {
            if jj_diff_copy(&edit.output, cwd).is_some() {
                return Ok(None);
            }
            read_text(&edit.right, limit)?;
        }
        // The tree may lack the directory too: the file that comes back makes it.
        [_, Version::Absent] => {}
        _ => check_output_dir(&edit.output)?,
    }
    let document = document(edit, &target, lines, Labels::none(), limit)?;
    Ok(Some((document, target)))
}

/// The document that chooses among `lines`, its sides named by `labels`, with every change kept.
pub(crate) fn document(
    edit: &Edit,
    target: &Target,
    lines: Lines,
    labels: Labels,
    limit: ByteLimit,
) -> Result<MergeDocument, SessionError> {
    let (before, after) = lines.unwrap_or_else(|| (empty(), empty()));
    let language =
        Language::of_run([&*edit.left, &*edit.right], Some(&edit.output), edit.title.as_deref());
    // A text's clone shares its content.
    let inputs = Inputs::three_way(before.clone(), before, after);
    Ok(align(inputs, options(target.change), labels, language, limit)?)
}

/// Whether either version of a selection's text holds a conflict's first marker. jj reads the
/// markers back, so a change to one changes the conflict.
#[must_use]
pub fn holds_markers(document: &MergeDocument) -> bool {
    document.inputs().sides().iter().any(|side| has_conflict_start(side.content()))
}

/// The window's title: `--title`, else the file's path in the repository when jj's temporary
/// directory holds OUTPUT.
#[must_use]
pub fn title(edit: &Edit, cwd: &Path) -> Option<String> {
    edit.title
        .clone()
        .or_else(|| Some(jj_diff_copy(&edit.output, cwd)?.to_string_lossy().into_owned()))
}

/// The path that names the recovery journal from one run to the next: OUTPUT, or the file it
/// copies below the repository's root `root`, since jj makes a new directory each run.
#[must_use]
pub fn journal_name(edit: &Edit, cwd: &Path, root: Option<&Path>) -> PathBuf {
    match (jj_diff_copy(&edit.output, cwd), root) {
        (Some(path), Some(root)) => root.join(path),
        (Some(path), None) => path,
        (None, _) => cwd.join(&edit.output),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(output: &str, title: Option<&str>) -> Edit {
        Edit {
            left: PathBuf::from("l"),
            right: PathBuf::from("r"),
            output: PathBuf::from(output),
            title: title.map(str::to_owned),
        }
    }

    fn cwd() -> PathBuf {
        PathBuf::from(if cfg!(windows) { r"C:\w" } else { "/w" })
    }

    #[test]
    fn a_file_past_the_line_limit_is_too_large_and_not_binary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "\n".repeat(ByteLimit::DEFAULT.max_lines() + 1)).unwrap();
        let found = Version::read(&path, 0, ModeReader::Jj, ByteLimit::DEFAULT, false).unwrap();
        let Version::File { content, .. } = found.version else { panic!("a file") };
        assert_eq!(content, Content::TooLarge);
        assert!(found.text.is_none());
    }

    /// `edit old ./new new`, where RIGHT is a deletion: `new` is absent, and its directory is
    /// the working directory, which a bare name gives as an empty path.
    #[test]
    fn an_absent_bare_name_is_the_same_path_as_its_dotted_form() {
        let name = "no-such-file-in-the-crate";
        assert!(same_path(Path::new(name), &Path::new(".").join(name)));
        assert!(same_path(&Path::new(".").join(name), Path::new(name)));
        assert!(!same_path(Path::new(name), &Path::new(".").join("another-missing-file")));
    }

    #[test]
    fn jjs_output_is_titled_by_its_path_in_the_repository() {
        let path = Path::new("src").join("a.rs");
        let output = edit("jj-diff-x1/output/src/a.rs", None);
        assert_eq!(title(&output, &cwd()), Some(path.display().to_string()));
        let given = edit("jj-diff-x1/output/src/a.rs", Some("mine"));
        assert_eq!(title(&given, &cwd()), Some("mine".to_owned()));
        assert_eq!(title(&edit("out", None), &cwd()), None);
    }

    #[test]
    fn two_jj_runs_on_one_file_share_a_journal_name() {
        let root = cwd().join("repo");
        let name = |dir: &str| {
            journal_name(&edit(&format!("{dir}/output/src/a.rs"), None), &cwd(), Some(&root))
        };
        assert_eq!(name("jj-diff-x1"), root.join("src").join("a.rs"));
        assert_eq!(name("jj-diff-y2"), name("jj-diff-x1"));
    }

    #[test]
    fn a_plain_output_names_its_own_journal() {
        let root = cwd().join("repo");
        assert_eq!(journal_name(&edit("out", None), &cwd(), Some(&root)), cwd().join("out"));
    }
}
