//! Content resource limits shared by the engine, session and repository backends.

use std::io::{self, Read};
use std::path::Path;

const MIB: usize = 1024 * 1024;
const OVERFLOW_PROBE: usize = 1;

/// A byte budget checked before retaining content.
#[derive(Debug, Clone, Copy)]
pub struct Limit {
    pub name: &'static str,
    pub bytes: usize,
}

pub const FILE: Limit = Limit { name: "encoded file", bytes: 256 * MIB };
pub const DECODED: Limit = Limit { name: "decoded file", bytes: 256 * MIB };
pub const INPUTS: Limit = Limit { name: "merge inputs", bytes: 512 * MIB };
pub const RENAMES: Limit = Limit { name: "rename buffers", bytes: 256 * MIB };

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{name} needs {actual} bytes; the limit is {limit} bytes")]
pub struct LimitError {
    pub name: &'static str,
    pub actual: usize,
    pub limit: usize,
}

impl Limit {
    /// Check a byte count against this budget.
    ///
    /// # Errors
    /// Returns the required and allowed sizes when the count exceeds the budget.
    pub fn check(self, actual: usize) -> Result<(), LimitError> {
        if actual > self.bytes {
            Err(LimitError { name: self.name, actual, limit: self.bytes })
        } else {
            Ok(())
        }
    }

    /// Check a sum without allowing overflow to bypass the budget.
    ///
    /// # Errors
    /// As [`Self::check`].
    pub fn check_sum(self, counts: impl IntoIterator<Item = usize>) -> Result<usize, LimitError> {
        let total = counts.into_iter().try_fold(0_usize, |total, count| {
            total.checked_add(count).ok_or(LimitError {
                name: self.name,
                actual: usize::MAX,
                limit: self.bytes,
            })
        })?;
        self.check(total)?;
        Ok(total)
    }
}

/// Read a stream, including a pipe, within `limit`.
///
/// # Errors
/// The read error, or an `InvalidData` error containing [`LimitError`].
pub fn read(reader: impl Read, limit: Limit) -> io::Result<Vec<u8>> {
    read_into(reader, limit, Vec::new())
}

/// [`read`] into `bytes`, whose capacity a caller that knows the length sets: `take` hides
/// a file's length from `read_to_end`, which then grows the buffer by doubling.
fn read_into(reader: impl Read, limit: Limit, mut bytes: Vec<u8>) -> io::Result<Vec<u8>> {
    reader.take((limit.bytes.saturating_add(OVERFLOW_PROBE)) as u64).read_to_end(&mut bytes)?;
    limit.check(bytes.len()).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(bytes)
}

/// Read a file or pipe without allocating from an unchecked metadata length.
///
/// # Errors
/// Opening, metadata and read errors, or an `InvalidData` size error.
pub fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    read_file_with_limit(path, FILE)
}

fn read_file_with_limit(path: &Path, limit: Limit) -> io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let size = usize::try_from(file.metadata()?.len()).unwrap_or(usize::MAX);
    limit.check(size).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    // A pipe reports 0 and grows its buffer as it reads.
    read_into(file, limit, Vec::with_capacity(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Limit = Limit { name: "test content", bytes: 4 };

    #[test]
    fn a_stream_is_accepted_at_the_limit_and_rejected_one_byte_past_it() {
        assert_eq!(read(&b"abc"[..], SMALL).unwrap(), b"abc");
        assert_eq!(read(&b"abcd"[..], SMALL).unwrap(), b"abcd");
        let error = read(&b"abcde-more"[..], SMALL).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            error.get_ref().unwrap().downcast_ref::<LimitError>(),
            Some(&LimitError { name: "test content", actual: 5, limit: 4 })
        );
    }

    #[test]
    fn a_nonterminating_reader_stops_at_the_overflow_probe() {
        let error = read(io::repeat(b'x'), SMALL).unwrap_err();
        assert_eq!(error.get_ref().unwrap().downcast_ref::<LimitError>().unwrap().actual, 5);
    }

    #[test]
    fn an_overflowing_aggregate_is_a_limit_error() {
        assert_eq!(SMALL.check_sum([2, 2]), Ok(4));
        assert_eq!(
            SMALL.check_sum([usize::MAX, 2]),
            Err(LimitError { name: "test content", actual: usize::MAX, limit: 4 })
        );
    }

    #[test]
    fn a_read_failure_keeps_its_error() {
        struct Fails;
        impl Read for Fails {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        }
        assert_eq!(read(Fails, SMALL).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_file_is_checked_at_the_metadata_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input");
        std::fs::write(&path, b"abcd").unwrap();
        assert_eq!(read_file_with_limit(&path, SMALL).unwrap(), b"abcd");
        std::fs::write(&path, b"abcde").unwrap();
        let error = read_file_with_limit(&path, SMALL).unwrap_err();
        assert_eq!(
            error.get_ref().unwrap().downcast_ref::<LimitError>(),
            Some(&LimitError { name: "test content", actual: 5, limit: 4 })
        );
        assert_eq!(std::fs::read(path).unwrap(), b"abcde");
    }

    #[test]
    fn a_file_reads_into_a_buffer_of_its_own_length() {
        // A read that grows its buffer by doubling keeps up to twice the file's bytes, and
        // a decoded text keeps that buffer.
        const LEN: usize = 100_000;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input");
        std::fs::write(&path, vec![b'x'; LEN]).unwrap();
        let bytes = read_file(&path).unwrap();
        assert_eq!((bytes.len(), bytes.capacity()), (LEN, LEN));
    }

    #[cfg(unix)]
    #[test]
    fn a_named_pipe_with_a_writer_is_supported() {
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
        let bytes = read_file_with_limit(&path, SMALL).unwrap();
        assert_eq!(writer.wait().unwrap().code(), Some(0));
        assert_eq!(bytes, b"a\nb\n");
    }
}
