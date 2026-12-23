//! Why a window's background load failed: the error of the step that failed, kept typed
//! until the window shows it in the run's language (`error_text`).

use merge_core::document::LabelCountError;
use merge_session::SessionError;
use merge_session::dir_diff::DirDiffError;
use merge_session::native::NativeError;
use merge_session::resolve::ResolveError;

use crate::window::OpenError;

/// The error of a load a window runs off the UI thread, or of opening the window it loaded.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LoadError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Native(#[from] NativeError),
    #[error(transparent)]
    DirDiff(#[from] DirDiffError),
    #[error(transparent)]
    Resolve(#[from] ResolveError),
    /// A conflict whose labels do not fit its terms: a bug in triad.
    #[error(transparent)]
    Labels(#[from] LabelCountError),
    #[error(transparent)]
    Open(#[from] OpenError),
    /// The file that holds the result of a merge until its host takes it.
    #[error(transparent)]
    TemporaryFile(std::io::Error),
}

impl LoadError {
    /// The error of the step that failed.
    #[must_use]
    pub(crate) fn cause(&self) -> &(dyn std::error::Error + 'static) {
        match self {
            Self::Session(error) => error,
            Self::Native(error) => error,
            Self::DirDiff(error) => error,
            Self::Resolve(error) => error,
            Self::Labels(error) => error,
            Self::Open(error) => error,
            Self::TemporaryFile(error) => error,
        }
    }
}
