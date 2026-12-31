//! The panes of a diff, for a panel in a window of the host.

use std::path::PathBuf;

use gpui_kit::{AnyView, App, AppContext as _, Entity, Task, Window};
use merge_app::RevisionDiff;
pub use merge_app::diff_window::DiffStep;
use merge_app::diff_window::DiffWindow;
use merge_core::text::{DecodeError, Text};

use crate::{Host, read_settings};

/// One file at two revisions, for [`diff_view`] and [`open_diff`](crate::open_diff).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// The path of the file, which names its language.
    pub path: String,
    /// The headings of the two sides, left then right.
    pub titles: [String; 2],
    /// The bytes of each side; none where the revision does not have the file.
    pub bytes: [Option<Vec<u8>>; 2],
}

/// The repository and the commits of the two sides of a [`FileDiff`]. The path of the file is then
/// from the root of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revisions {
    /// A directory in the repository.
    pub root: PathBuf,
    /// The commit of each side in hex. None for a side that is no commit, such as the merge of
    /// several parents.
    pub commits: [Option<String>; 2],
}

/// Why there are no panes.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DiffError {
    #[error("triad_embed::init did not run")]
    NotInitialised,
    /// A side is not text.
    #[error(transparent)]
    Decode(#[from] DecodeError),
    #[error("the window of the host closed")]
    Closed,
}

/// The panes of one file, and their controls for the buttons and the keys of the host.
#[derive(Debug, Clone)]
pub struct DiffPanes(Entity<DiffWindow>);

impl DiffPanes {
    /// The view, for a panel of the host.
    #[must_use]
    pub fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    /// Go to a difference and bring it into view. False if there is none in that direction, and
    /// the panes then stay where they are. The focus stays where it is.
    pub fn go(&self, step: DiffStep, window: &mut Window, cx: &mut App) -> bool {
        self.0.update(cx, |panes, cx| panes.go(step, window, cx))
    }

    /// Whether the panes wrap long lines. None if the file is too long to wrap.
    #[must_use]
    pub fn wraps(&self, cx: &App) -> Option<bool> {
        self.0.read(cx).wraps()
    }

    /// Start or stop the wrap of long lines. A file that is too long to wrap stays as it is.
    pub fn set_wrap(&self, wrap: bool, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |panes, cx| panes.set_wrap(wrap, window, cx));
    }
}

/// The panes of `diff` side by side and read-only, without a toolbar or a status bar. The host
/// puts [`DiffPanes::view`] in a panel of `window`, and builds a new one for each file. The text decodes
/// and the differences are found off the UI thread. A drop of the task stops the work.
///
/// # Errors
///
/// The task fails with [`DiffError::Decode`] when a side is a binary file or has a damaged
/// encoding.
pub fn diff_view(
    diff: FileDiff,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<DiffPanes, DiffError>> {
    let Some(Host { settings_file, ignored_keys, diff_font_size, .. }) =
        cx.try_global::<Host>().cloned()
    else {
        return Task::ready(Err(DiffError::NotInitialised));
    };
    let loading = cx.background_spawn(async move {
        let (mut settings, _) = read_settings(settings_file.as_ref(), ignored_keys);
        settings.font_size = diff_font_size.unwrap_or(settings.font_size);
        let FileDiff { path, titles, bytes: [left, right] } = diff;
        let decode = |side: Option<Vec<u8>>| side.map(Text::decode).transpose();
        let texts = [decode(left)?, decode(right)?];
        let compared = RevisionDiff { path, titles, texts }.compare(&settings);
        Ok::<_, DecodeError>((compared, settings))
    });
    window.spawn(cx, async move |cx| {
        let (diff, settings) = loading.await?;
        cx.update(|window, cx| DiffPanes(merge_app::diff_view(diff, &settings, window, cx)))
            .map_err(|_| DiffError::Closed)
    })
}
