//! Fixture inputs shared by the backends' `testing` modules.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::{WriteQueue, WriteTurn};

/// The commit, in hex, that a fixture submodule points at. Nothing reads it: a tree holds a
/// submodule's commit ID without the commit.
pub const SUBMODULE_COMMIT: &str = "5ab1e5ab1e5ab1e5ab1e5ab1e5ab1e5ab1e5ab1e";

/// A second submodule commit, in hex, for a submodule that moves.
pub const SUBMODULE_COMMIT_MOVED: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";

/// What a fixture writes at a path in a tree or a conflict stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry<'a> {
    File(&'a [u8]),
    Executable(&'a [u8]),
    /// A symlink to the target.
    Symlink(&'a str),
    /// A submodule at [`SUBMODULE_COMMIT`].
    Submodule,
    /// A submodule at [`SUBMODULE_COMMIT_MOVED`].
    SubmoduleMoved,
}

impl Entry<'_> {
    /// A submodule's commit in hex; `None` for any other entry.
    #[must_use]
    pub fn submodule_commit(self) -> Option<&'static str> {
        match self {
            Self::Submodule => Some(SUBMODULE_COMMIT),
            Self::SubmoduleMoved => Some(SUBMODULE_COMMIT_MOVED),
            Self::File(_) | Self::Executable(_) | Self::Symlink(_) => None,
        }
    }
}

impl<'a> Entry<'a> {
    /// A plain file for each `(path, bytes)`.
    #[must_use]
    pub fn files(files: &[(&'a str, &'a [u8])]) -> Vec<(&'a str, Self)> {
        files.iter().map(|&(path, bytes)| (path, Self::File(bytes))).collect()
    }
}

/// A turn that a write took in [`Turns`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub root: PathBuf,
    /// The state of the repository when the turn began and when it ended.
    pub states: [String; 2],
}

/// A write of the host, which [`Turns`] does before the first turn.
type HostWrite = Box<dyn FnOnce() + Send>;

/// A queue that gives each turn immediately and notes it when it ends.
pub struct Turns {
    state: Box<dyn Fn() -> String + Send + Sync>,
    first: Mutex<Option<HostWrite>>,
    taken: Mutex<Vec<Taken>>,
}

impl Turns {
    /// `state` reads what the writes change.
    #[must_use]
    pub fn new(state: impl Fn() -> String + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { state: Box::new(state), first: Mutex::default(), taken: Mutex::default() })
    }

    /// Do `write` when the next write starts to wait, before its turn.
    pub fn write_first(&self, write: impl FnOnce() + Send + 'static) {
        *lock(&self.first) = Some(Box::new(write));
    }

    /// The turns that ended, in order.
    #[must_use]
    pub fn taken(&self) -> Vec<Taken> {
        lock(&self.taken).clone()
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl fmt::Debug for Turns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Turns").field("taken", &self.taken()).finish_non_exhaustive()
    }
}

impl WriteQueue for Turns {
    fn wait<'a>(&'a self, root: &Path) -> Box<dyn WriteTurn + 'a> {
        let first = lock(&self.first).take();
        if let Some(write) = first {
            write();
        }
        Box::new(Turn { queue: self, root: root.to_owned(), before: (self.state)() })
    }
}

struct Turn<'a> {
    queue: &'a Turns,
    root: PathBuf,
    before: String,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let states = [std::mem::take(&mut self.before), (self.queue.state)()];
        lock(&self.queue.taken).push(Taken { root: std::mem::take(&mut self.root), states });
    }
}
