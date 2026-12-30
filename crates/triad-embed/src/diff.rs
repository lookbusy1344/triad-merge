//! The panes of a diff, for a panel in a window of the host.

use gpui_kit::{AnyView, App, AppContext as _, Task, Window};
use merge_app::RevisionDiff;
use merge_core::text::{DecodeError, Text};

use crate::{Host, read_settings};

/// One file at two revisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// The path of the file, which names its language.
    pub path: String,
    /// The headings of the two sides, left then right.
    pub titles: [String; 2],
    /// The bytes of each side; none where the revision does not have the file.
    pub bytes: [Option<Vec<u8>>; 2],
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

/// The panes of `diff` side by side and read-only, without a toolbar or a status bar. The host
/// puts the view in a panel of `window`, and builds a new one for each file. The text decodes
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
) -> Task<Result<AnyView, DiffError>> {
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
        cx.update(|window, cx| merge_app::diff_view(diff, &settings, window, cx))
            .map_err(|_| DiffError::Closed)
    })
}
