//! Conflicts open as a merge (spec §6.1, §7.5.4): a file that triad's own diff windows would
//! show with conflict markers opens in the merge window in place of the diff window. The
//! merge window stands in for the diff: Show as diff and Show as merge swap the two views in
//! one window, and the merge window's end is the diff's end.

use camino::Utf8Path;
use gpui_kit::{AnyWindowHandle, App, Entity, Render, SharedString, Task, Window};
use merge_core::document::MergeDocument;
use merge_core::text::Text;
use merge_session::resolve::ConflictPair;
use vcs::{CommitId, RepoKind};

use crate::diff_window::{
    self, ConflictHelp, ConflictMerge, DiffFile, DiffSettings, DiffWindow, Origin, Pairing,
    Resolver,
};
use crate::load_error::LoadError;
use crate::window::{Editing, MergeWindow, OpenError, WindowSettings};
use crate::{Finish, strings};

/// The diff a merge window stands in for, which Show as diff opens: both sides read-only,
/// since the merge window owns the conflict, and no button over its markers.
#[derive(Debug, Clone)]
pub struct StandIn {
    left: DiffFile,
    right: DiffFile,
    settings: DiffSettings,
}

impl StandIn {
    /// The diff of `left` and `right` under `settings`, as Show as diff opens it.
    #[must_use]
    pub fn new(left: DiffFile, right: DiffFile, settings: DiffSettings) -> Self {
        let read_only = |side: DiffFile| DiffFile { read_only: true, ..side };
        let settings = DiffSettings {
            watch: false,
            conflict_help: ConflictHelp::None,
            merge: None,
            failed: None,
            ..settings
        };
        Self { left: read_only(left), right: read_only(right), settings }
    }

    /// Build the diff's view in `window`. Sides share their text, so the copies are O(1).
    pub(crate) fn build(
        &self,
        finish: Finish,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<DiffWindow> {
        let (left, right) = (self.left.clone(), self.right.clone());
        diff_window::build(left, right, &self.settings, finish, window, cx)
    }
}

/// Make `view` the root of `window`, in place of the merge or diff view it toggles with.
pub(crate) fn swap<V: Render>(view: &Entity<V>, window: &mut Window, cx: &mut App) {
    let view = view.clone();
    window.replace_root(cx, |window, cx| gpui_kit::base::Root::new(view, window, cx));
}

/// The window [`open`] opened.
pub enum Opened {
    Diff(Entity<DiffWindow>),
    Merge(Entity<MergeWindow>),
    /// A listed image, which the image window shows.
    Image(Entity<crate::image_window::ImageWindow>),
}

/// A window [`open`] is opening.
pub type Opening = Task<Result<(AnyWindowHandle, Opened), OpenError>>;

/// Open `left` and `right` in the merge window when a side's conflict opens there (spec
/// §7.5.4), else in the diff window. A conflict that fails to open falls back to the diff
/// window, its reason in a banner. The task fails when the platform refuses a window.
pub fn open(
    left: DiffFile,
    right: DiffFile,
    settings: DiffSettings,
    finish: Finish,
    cx: &mut App,
) -> Opening {
    let Some(plan) = Plan::of(&left, &right, &settings) else {
        return as_diff(diff_window::open(left, right, settings, finish, cx), cx);
    };
    let titles = [&left, &right].map(|side| SharedString::from(side.origin.name().into_owned()));
    // A clone of `Text` shares its bytes.
    let resolved = right.text.clone();
    let Some(loading) = finish.read_repository(cx, move || plan.load(titles, resolved)) else {
        return Task::ready(Err(OpenError::ParentClosed));
    };
    cx.spawn(async move |cx| match loading.await {
        Ok((doc, merge)) => {
            let stands_for = Some(Box::new(StandIn::new(left, right, settings)));
            let merge = WindowSettings { stands_for, ..merge };
            let (window, view) =
                cx.update(|cx| crate::window::open(doc, merge, finish, cx)).await?;
            Ok((window, Opened::Merge(view)))
        }
        Err(error) => {
            tracing::warn!(%error, "the conflict did not open; its markers show instead");
            let failed = Some(crate::error_text::describe(&error).into());
            let settings = DiffSettings { failed, ..settings };
            let (window, view) =
                cx.update(|cx| diff_window::open(left, right, settings, finish, cx)).await?;
            Ok((window, Opened::Diff(view)))
        }
    })
}

/// `opening`, as [`open`] gives it.
fn as_diff(opening: crate::window::Opening<DiffWindow>, cx: &mut App) -> Opening {
    cx.spawn(async move |_| opening.await.map(|(window, view)| (window, Opened::Diff(view))))
}

/// Which merge window a diff's conflicts open in.
enum Plan {
    /// The working-copy file's conflict, to resolve as `resolve PATH` does.
    Resolve(Box<Resolver>),
    /// The conflict the right side's version stores, every region unresolved.
    Later(Box<ConflictMerge>, CommitId),
    /// The left side's stored conflict, as the right side resolved it.
    Earlier(Box<ConflictMerge>, Pairing),
}

impl Plan {
    /// The first rule of spec §7.5.4 that applies to `left` and `right`; none for the diff
    /// window.
    fn of(left: &DiffFile, right: &DiffFile, settings: &DiffSettings) -> Option<Self> {
        let [left_marked, right_marked] = diff_window::held_markers([&left.text, &right.text]);
        let merge = settings.merge.as_ref();
        if right_marked {
            let current = !right.read_only && matches!(right.origin, Origin::File(_));
            return match &settings.conflict_help {
                ConflictHelp::Resolve(resolver) if current => Some(Self::Resolve(resolver.clone())),
                ConflictHelp::Resolve(_) | ConflictHelp::None => {
                    let merge = merge?;
                    let later = merge.source.right.clone()?;
                    Some(Self::Later(merge.clone(), later))
                }
            };
        }
        let merge = merge.filter(|_| left_marked)?;
        let pairing = merge.source.left.clone()?;
        Some(Self::Earlier(merge.clone(), pairing))
    }

    /// Read the conflict and give its merge window's settings, its banner naming the sides
    /// by `titles`, left then right; `resolved` is the right side's text. Blocks on the
    /// repository.
    fn load(
        self,
        titles: [SharedString; 2],
        resolved: Text,
    ) -> Result<(MergeDocument, WindowSettings), LoadError> {
        let [left, right] = titles;
        match self {
            Self::Resolve(working_copy) => {
                let (doc, settings) = working_copy.load()?;
                let notice = settings.title.as_deref().map(strings::resolve_here);
                Ok((doc, WindowSettings { notice, ..settings }))
            }
            Self::Later(merge, commit) => {
                let ConflictMerge { source, settings } = *merge;
                let options = options(&source, &settings)?;
                let merged = merge_session::resolve::load_stored(
                    &source.file,
                    &commit,
                    options,
                    &source.discovery,
                    |_| None,
                )?;
                let notice = strings::stored_merge(&right);
                Ok((merged.doc, read_only(&merged.path, notice, settings)))
            }
            Self::Earlier(merge, pairing) => {
                let ConflictMerge { source, settings } = *merge;
                let pair = match pairing {
                    Pairing::Versions(pair) => pair,
                    Pairing::RightPane(conflicted) => ConflictPair::Text { conflicted, resolved },
                };
                let options = options(&source, &settings)?;
                let merged = merge_session::resolve::load_resolved(
                    &source.file,
                    &pair,
                    options,
                    &source.discovery,
                )?;
                let unmatched = merged.doc.unresolved() > 0;
                let notice = strings::resolved_merge(&left, &right, unmatched);
                Ok((merged.doc, read_only(&merged.path, notice, settings)))
            }
        }
    }
}

/// The merge options the run's rules give the conflict at `source`.
fn options(
    source: &crate::diff_window::MergeSource,
    settings: &WindowSettings,
) -> Result<merge_core::document::MergeOptions, LoadError> {
    let file = &source.file;
    let dir = file.parent().unwrap_or(file);
    Ok(settings.rules.options(&mut source.discovery.of_file(file), dir, file)?)
}

/// A read-only merge window's settings, from `settings`, titled by `path`, with `notice` in its
/// banner.
fn read_only(path: &Utf8Path, notice: SharedString, settings: WindowSettings) -> WindowSettings {
    WindowSettings {
        editing: Editing::ReadOnly,
        title: Some(strings::shown_path(path.as_str()).into_owned()),
        notice: Some(notice),
        repo: Some(RepoKind::Jj),
        destination: None,
        journal_dir: None,
        journal_name: None,
        origins: None,
        parents: Vec::new(),
        ..settings
    }
}
