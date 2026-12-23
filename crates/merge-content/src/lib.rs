//! The byte limit on content triad reads: a file, a pipe or a repository blob. The engine,
//! the session and the repository backends share it. Also the digest of a listing token.

pub mod digest;

use std::io::{self, Read};
use std::path::Path;

/// The setting that sets [`ByteLimit`], in MiB.
pub const KEY: &str = "max-file-size-mib";

/// Bytes in one MiB.
const MIB: u64 = 1024 * 1024;

/// The bytes of a file at the limit for each line it can hold. A merge costs up to 700 bytes
/// for each line of its base, so a file of many short lines costs far more than its bytes.
const BYTES_PER_LINE: u64 = 32;

/// The most bytes triad reads from one file, pipe or blob. A read stops one byte past it,
/// so a file that grows or a stream that never ends cannot pass it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteLimit(u64);

/// A read passed the [`ByteLimit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the file holds {actual} bytes or more, past the {} MiB limit ({KEY})", .limit / MIB)]
pub struct LimitError {
    /// The bytes found: the file's length, or the limit plus one for a stream.
    pub actual: u64,
    pub limit: u64,
}

impl LimitError {
    /// The limit in whole MiB, as the setting gives it.
    #[must_use]
    pub const fn mib(&self) -> u64 {
        self.limit / MIB
    }
}

impl ByteLimit {
    /// The limit in MiB without the setting.
    pub const DEFAULT_MIB: u64 = 256;

    pub const DEFAULT: Self = Self(Self::DEFAULT_MIB * MIB);

    /// A limit of `mib` MiB; none for 0 or for a count whose bytes pass `u64`.
    #[must_use]
    pub const fn from_mib(mib: u64) -> Option<Self> {
        match mib.checked_mul(MIB) {
            Some(bytes) if bytes > 0 => Some(Self(bytes)),
            _ => None,
        }
    }

    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.0
    }

    /// The limit in whole MiB, as the setting gives it.
    #[must_use]
    pub const fn mib(self) -> u64 {
        self.0 / MIB
    }

    /// The most lines a text can hold: one for each 32 bytes of the limit. A limit below
    /// [`Self::DEFAULT`] gives the lines of the default.
    #[must_use]
    pub fn max_lines(self) -> usize {
        usize::try_from(self.for_own_files().0 / BYTES_PER_LINE).unwrap_or(usize::MAX)
    }

    /// The limit on a file in triad's own formats, the recovery journal or a commands file:
    /// this limit, never less than [`Self::DEFAULT`]. Such a file grows with the edits made
    /// to inputs under this limit, and can pass it.
    #[must_use]
    pub const fn for_own_files(self) -> Self {
        if self.0 < Self::DEFAULT.0 { Self::DEFAULT } else { self }
    }

    /// The bytes a bounded reader takes: one past the limit, so a longer source shows.
    #[must_use]
    pub const fn probe(self) -> u64 {
        self.0.saturating_add(1)
    }

    /// Check a length against the limit.
    ///
    /// # Errors
    ///
    /// [`LimitError`] when `len` is past the limit.
    pub fn check(self, len: u64) -> Result<(), LimitError> {
        if len > self.0 { Err(LimitError { actual: len, limit: self.0 }) } else { Ok(()) }
    }

    /// Read a stream, a pipe included, within the limit.
    ///
    /// # Errors
    ///
    /// The read's error, or an `InvalidData` error holding a [`LimitError`].
    pub fn read(self, reader: impl Read) -> io::Result<Vec<u8>> {
        self.read_into(reader, Vec::new())
    }

    /// Read the file or pipe at `path` within the limit. A regular file's length is checked
    /// before the read and sets the buffer's capacity; a pipe reports 0 and grows its buffer.
    ///
    /// # Errors
    ///
    /// Opening, metadata and read errors, or an `InvalidData` error holding a [`LimitError`].
    pub fn read_file(self, path: &Path) -> io::Result<Vec<u8>> {
        let file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        self.check(len).map_err(invalid_data)?;
        // `take` hides the file's length from `read_to_end`, which would grow the buffer by
        // doubling and keep up to twice the file's bytes.
        let capacity = usize::try_from(len).map_err(|_| invalid_data(self.overflow(len)))?;
        self.read_into(file, Vec::with_capacity(capacity))
    }

    fn read_into(self, reader: impl Read, mut bytes: Vec<u8>) -> io::Result<Vec<u8>> {
        reader.take(self.probe()).read_to_end(&mut bytes)?;
        self.check(bytes.len() as u64).map_err(invalid_data)?;
        Ok(bytes)
    }

    fn overflow(self, actual: u64) -> LimitError {
        LimitError { actual, limit: self.0 }
    }
}

impl Default for ByteLimit {
    fn default() -> Self {
        Self::DEFAULT
    }
}

fn invalid_data(error: LimitError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: ByteLimit = ByteLimit(4);

    fn limit_error(error: &io::Error) -> Option<&LimitError> {
        error.get_ref()?.downcast_ref()
    }

    #[test]
    fn a_text_can_hold_a_line_for_each_32_bytes_and_never_fewer_than_by_default() {
        let lines = |mib| ByteLimit::from_mib(mib).unwrap().max_lines();
        // 256 MiB / 32 bytes.
        assert_eq!(ByteLimit::DEFAULT.max_lines(), 8_388_608);
        assert_eq!(lines(512), 16_777_216);
        assert_eq!(lines(1), 8_388_608);
    }

    #[test]
    fn triads_own_files_read_under_the_limit_or_the_default_whichever_is_larger() {
        let mib = |n| ByteLimit::from_mib(n).unwrap();
        assert_eq!(mib(1).for_own_files(), ByteLimit::DEFAULT);
        assert_eq!(mib(256).for_own_files(), ByteLimit::DEFAULT);
        assert_eq!(mib(257).for_own_files(), mib(257));
    }

    #[test]
    fn a_stream_reads_at_the_limit_and_fails_one_byte_past_it() {
        assert_eq!(SMALL.read(&b"abcd"[..]).unwrap(), b"abcd");
        let error = SMALL.read(&b"abcde-more"[..]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(limit_error(&error), Some(&LimitError { actual: 5, limit: 4 }));
    }

    #[test]
    fn a_stream_that_never_ends_stops_one_byte_past_the_limit() {
        let error = SMALL.read(io::repeat(b'x')).unwrap_err();
        assert_eq!(limit_error(&error), Some(&LimitError { actual: 5, limit: 4 }));
    }

    #[test]
    fn a_read_failure_keeps_its_error() {
        struct Fails;
        impl Read for Fails {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        }
        assert_eq!(SMALL.read(Fails).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_file_past_the_limit_fails_on_its_length_and_stays_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input");
        std::fs::write(&path, b"abcd").unwrap();
        assert_eq!(SMALL.read_file(&path).unwrap(), b"abcd");
        std::fs::write(&path, b"abcdefgh").unwrap();
        let error = SMALL.read_file(&path).unwrap_err();
        assert_eq!(limit_error(&error), Some(&LimitError { actual: 8, limit: 4 }));
        assert_eq!(std::fs::read(path).unwrap(), b"abcdefgh");
    }

    #[test]
    fn a_file_reads_into_a_buffer_of_its_own_length() {
        // A buffer grown by doubling keeps up to twice the file's bytes, and a decoded text
        // keeps that buffer.
        const LEN: usize = 100_000;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input");
        std::fs::write(&path, vec![b'x'; LEN]).unwrap();
        let bytes = ByteLimit::DEFAULT.read_file(&path).unwrap();
        assert_eq!((bytes.len(), bytes.capacity()), (LEN, LEN));
    }

    #[cfg(unix)]
    #[test]
    fn a_named_pipe_with_a_writer_reads_within_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pipe");
        assert_eq!(
            std::process::Command::new("mkfifo").arg(&path).status().unwrap().code(),
            Some(0)
        );
        let mut writer = std::process::Command::new("sh")
            .args(["-c", "printf 'a\\nb\\n' > \"$1\"", "writer"])
            .arg(&path)
            .spawn()
            .unwrap();
        let bytes = SMALL.read_file(&path).unwrap();
        assert_eq!(writer.wait().unwrap().code(), Some(0));
        assert_eq!(bytes, b"a\nb\n");
    }

    #[test]
    fn a_limit_is_a_positive_whole_number_of_mib() {
        assert_eq!(ByteLimit::from_mib(1).map(ByteLimit::bytes), Some(1_048_576));
        assert_eq!(ByteLimit::DEFAULT.bytes(), 268_435_456);
        assert_eq!(ByteLimit::DEFAULT.mib(), 256);
        assert_eq!(ByteLimit::from_mib(0), None);
        assert_eq!(ByteLimit::from_mib(u64::MAX / 1_048_576 + 1), None);
    }

    #[test]
    fn the_error_names_the_limit_in_mib_and_the_setting_that_raises_it() {
        assert_eq!(
            LimitError { actual: 1_048_577, limit: 1_048_576 }.to_string(),
            "the file holds 1048577 bytes or more, past the 1 MiB limit (max-file-size-mib)"
        );
    }
}
