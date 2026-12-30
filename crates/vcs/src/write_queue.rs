//! The turn that a write waits for, when a host application orders the writes to a repository.

use std::fmt;
use std::path::Path;

/// The queue in which a host application orders the writes to its repositories. Each write of
/// triad waits for its turn. After the wait it reads the repository again and checks its
/// targets, so it sees each write that came before it.
pub trait WriteQueue: fmt::Debug + Send + Sync {
    /// Wait for a turn to write to the repository whose working copy is at `root`. The turn
    /// ends when the value drops. This blocks the thread, which is never the UI thread in the
    /// windows of triad. A thread takes one turn at a time.
    fn wait<'a>(&'a self, root: &Path) -> Box<dyn WriteTurn + 'a>;
}

/// A turn in a [`WriteQueue`], such as the guard of a lock. Each type is one.
pub trait WriteTurn {}

impl<T> WriteTurn for T {}
