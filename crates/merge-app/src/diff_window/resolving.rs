//! Conflict markers in the diff window (spec §6.1): a banner names each side that holds
//! them, and Resolve opens the working-copy file's conflict in the merge window. Where a
//! conflict opens in the merge window in place of the diff window, its sources live here
//! (spec §7.5.4; `crate::conflict_view`).
//!
//! The diff window stays open under the merge window Resolve opens, a [`Child`]; its end
//! comes back here, and the diff window then reads the file again. Until then a request to
//! close the diff window brings the merge window forward.

use std::path::PathBuf;

use gpui_kit::{
    AnyElement, AnyWindowHandle, App, ClickEvent, Context, Entity, IntoElement as _, SharedString,
    Window,
};
use merge_core::diff2::Side;
use merge_core::document::MergeDocument;
use merge_core::markers::has_conflict_start;
use merge_core::text::Text;
use merge_session::repository::Discovery;
use merge_session::resolve::{ConflictPair, Snapshot};
use vcs::{CommitId, RevSpec};

use super::{DiffLookup, DiffSettings, DiffWindow, Origin, SIDES, index};
use crate::child_window::{self, Child};
use crate::load_error::LoadError;
use crate::window::{MergeWindow, WindowSettings};
use crate::{ExitCode, alert, ignore_closed_view, strings};

/// The element id of the button that opens the merge window.
pub const RESOLVE_ID: &str = "diff-resolve";
/// The element id of the banner that says why Resolve opened nothing.
pub const RESOLVE_FAILED_ID: &str = "diff-resolve-failed";
/// The element id of the button that brings back the merge window a diff stands in for.
pub const SHOW_MERGE_ID: &str = "diff-show-merge";

/// The element id of the banner over `side`'s conflict markers.
#[must_use]
pub const fn markers_banner_id(side: Side) -> &'static str {
    match side {
        Side::Left => "markers-banner-left",
        Side::Right => "markers-banner-right",
    }
}

/// What Resolve opens: the working-copy file of triad's own `diff PATH`, in the merge window
/// `resolve PATH` gives it.
#[derive(Debug, Clone)]
pub struct Resolver {
    file: PathBuf,
    discovery: Discovery,
    settings: WindowSettings,
}

impl Resolver {
    /// The resolver of a diff window whose line origins come from `lookup`. A tool diff has
    /// none: the run belongs to the jj or git command that started it.
    pub(crate) fn of(lookup: &DiffLookup, settings: &WindowSettings) -> Option<Self> {
        match lookup {
            DiffLookup::Native { path, repo, .. } => Some(Self {
                file: path.clone(),
                discovery: repo.discovery().clone(),
                settings: settings.clone(),
            }),
            DiffLookup::Tool { .. } => None,
        }
    }

    /// Read the conflict and align it under the rules `resolve` takes. Blocks on the
    /// repository.
    pub(crate) fn load(self) -> Result<(MergeDocument, WindowSettings), LoadError> {
        let Self { file, discovery, settings } = self;
        let cwd = crate::form::working_dir(settings.cwd.as_deref());
        let mut repo = discovery.of_file(&file);
        let options = settings.rules.options(&mut repo, &cwd, &file)?;
        let opened =
            merge_session::resolve::load(&mut repo, &cwd, &file, Snapshot::Take)?.open(options)?;
        Ok(crate::resolve_queue::window_settings(opened, &cwd, repo, settings))
    }
}

/// Where the conflicts a diff's sides hold are stored, so that they open in the merge window
/// (spec §6.1, §7.5.4).
#[derive(Debug, Clone)]
pub struct MergeSource {
    /// The file in the working copy, though the sides may be other versions of it.
    pub file: PathBuf,
    pub discovery: Discovery,
    /// Where the left side's stored conflict, and the right side's resolution of it, come
    /// from; none when the left side is no stored conflict.
    pub left: Option<Pairing>,
    /// The commit the right side is a version in, whose stored conflict opens; none for the
    /// working-copy file.
    pub right: Option<CommitId>,
}

impl MergeSource {
    /// The source of a `diff PATH` window on `file`, whose left side is the conflict jj
    /// stores at the revision `conflict`; none when it holds none.
    pub(crate) fn beside_right(
        file: PathBuf,
        conflict: Option<RevSpec>,
        discovery: &Discovery,
    ) -> Option<Self> {
        conflict.map(|rev| Self {
            file,
            discovery: discovery.clone(),
            left: Some(Pairing::RightPane(rev)),
            right: None,
        })
    }

    /// The source of a diff of two versions of a jj change: `pair` on the left, the later
    /// version `later` on the right.
    pub(crate) fn versions(
        file: PathBuf,
        pair: Option<ConflictPair>,
        later: CommitId,
        discovery: &Discovery,
    ) -> Self {
        Self {
            file,
            discovery: discovery.clone(),
            left: pair.map(Pairing::Versions),
            right: Some(later),
        }
    }
}

/// Where a stored conflict on the left side, and its resolution, come from.
#[derive(Debug, Clone)]
pub enum Pairing {
    /// Both from the repository: two versions of a jj change.
    Versions(ConflictPair),
    /// The conflict at a revision; the resolution, the right side's text (`diff PATH`,
    /// `--rev`, `--op` and the `diff` listing).
    RightPane(RevSpec),
}

/// A diff's stored conflicts, and the settings of the merge window they open in (spec
/// §7.5.4).
#[derive(Debug, Clone)]
pub struct ConflictMerge {
    pub(crate) source: MergeSource,
    pub(crate) settings: WindowSettings,
}

impl ConflictMerge {
    /// The conflicts at `source`, opening in a merge window built from `settings`.
    #[must_use]
    pub fn new(source: MergeSource, settings: WindowSettings) -> Self {
        Self { source, settings }
    }
}

/// What the banner over a conflicted working-copy file offers.
#[derive(Debug, Clone, Default)]
pub enum ConflictHelp {
    /// Nothing: the banner only says that the side holds a conflict.
    #[default]
    None,
    /// A button that opens the conflict in the merge window.
    Resolve(Box<Resolver>),
}

/// The diff window's conflict markers and the merge window that resolves them.
pub(super) struct Resolving {
    help: ConflictHelp,
    /// Whether each side holds conflict markers, left then right.
    markers: [bool; 2],
    /// The merge window Resolve opened.
    merging: Child,
    /// Why the last Resolve, or the merge window this diff window stands in for, opened
    /// nothing.
    failed: Option<SharedString>,
    /// The merge window this diff stands in for, which Show as merge brings back; its end
    /// is this window's end (spec §7.5.4).
    merge_view: Option<Entity<MergeWindow>>,
}

impl Resolving {
    pub(super) fn new(settings: &DiffSettings, texts: [&Text; 2]) -> Self {
        Self {
            help: settings.conflict_help.clone(),
            markers: held_markers(texts),
            merging: Child::Idle,
            failed: settings.failed.clone(),
            merge_view: None,
        }
    }

    /// Take the markers of the text a recompute installed.
    pub(super) fn install(&mut self, markers: [bool; 2]) {
        self.markers = markers;
        if !markers[index(Side::Right)] {
            self.failed = None;
        }
    }
}

/// Whether each of `texts` holds a conflict's first marker.
pub(crate) fn held_markers(texts: [&Text; 2]) -> [bool; 2] {
    texts.map(|text| has_conflict_start(text.content()))
}

impl DiffWindow {
    /// What the banner over `side` offers: nothing unless it is an editable working-copy
    /// file.
    fn conflict_help(&self, side: Side) -> &ConflictHelp {
        let pane = self.pane(side);
        let current =
            side == Side::Right && !pane.read_only && matches!(pane.origin, Origin::File(_));
        if current { &self.resolving.help } else { &ConflictHelp::None }
    }

    /// Bring the merge window Resolve opened forward before this window ends; true while there
    /// is one, or one is on its way. The end of the run waits for a write of a removed one.
    pub(super) fn raise_merge(&self, cx: &mut App) -> bool {
        !self.resolving.merging.removed(cx) && self.resolving.merging.raise(cx)
    }

    /// Stand in for `merge`, which Show as merge brings back in this window.
    pub(crate) fn stand_for(&mut self, merge: Entity<MergeWindow>) {
        self.resolving.merge_view = Some(merge);
    }

    /// Show the merge window this diff stands in for, in its place in this window.
    fn show_merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(merge) = self.resolving.merge_view.clone() else {
            return;
        };
        crate::conflict_view::swap(&merge, window, cx);
        crate::window::show(&merge, window, cx);
    }

    /// Give a request to end this diff to the merge window it stands in for, which decides:
    /// its end is this window's end. False when it stands in for none.
    pub(super) fn hand_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(merge) = self.resolving.merge_view.clone() else {
            return false;
        };
        self.show_merge(window, cx);
        merge.update(cx, |merge, cx| merge.cancel(window, cx));
        true
    }

    /// End the diff window with 0, unless a merge window is open, which comes forward.
    pub(super) fn finish_run(&self, cx: &mut App) {
        if !self.raise_merge(cx) {
            self.finish.call(ExitCode::Resolved, cx);
        }
    }

    /// Open the conflict in the merge window, loaded off the UI thread, unless one is open,
    /// which comes forward.
    fn resolve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ConflictHelp::Resolve(resolver) = self.resolving.help.clone() else {
            return;
        };
        if self.resolving.merging.raise(cx) {
            return;
        }
        self.resolving.merging = Child::Opening;
        self.resolving.failed = None;
        cx.notify();
        let Some(loaded) = self.finish.read_repository(cx, move || (*resolver).load()) else {
            return;
        };
        let finish = child_window::finish_back(&self.finish, window, cx, Self::merged);
        cx.spawn_in(window, async move |this, cx| {
            let opened = match loaded.await {
                Ok((doc, settings)) => {
                    let end = finish.clone();
                    let Ok(opening) =
                        cx.update(|_, cx| crate::window::open(doc, settings, end, cx))
                    else {
                        return;
                    };
                    opening.await.map_err(LoadError::from)
                }
                Err(error) => Err(error),
            };
            let child = opened.as_ref().ok().map(|(merge, _)| *merge);
            let received = this.update(cx, |this, cx| this.merge_opened(opened, cx));
            if let (Err(_), Some(child)) = (received, child) {
                // The diff window closed first.
                ignore_closed_view(child.update(cx, |_, window, _| window.remove_window()));
            }
            // An end that came during the open now finds the window.
            ignore_closed_view(cx.update(|_, cx| finish.received(cx)));
        })
        .detach();
    }

    /// Take the merge window that opened as a [`Child`], or say why none did.
    fn merge_opened(
        &mut self,
        opened: Result<(AnyWindowHandle, Entity<MergeWindow>), LoadError>,
        cx: &mut Context<Self>,
    ) {
        match opened {
            Ok((merge, _)) => {
                crate::tool_window::close_with_view(merge, cx);
                self.resolving.merging = Child::Open(merge);
            }
            Err(error) => {
                tracing::warn!(%error, "the conflict did not open");
                self.resolving.merging = Child::Idle;
                self.resolving.failed = Some(crate::error_text::describe(&error).into());
            }
        }
        cx.notify();
    }

    /// The merge window finished, whether or not it saved: close it, and read the file again.
    fn merged(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.resolving.merging.ended(cx) {
            return;
        }
        window.activate_window();
        self.disk_changed(Side::Right, window, cx);
        cx.notify();
    }

    /// The banners over the sides that hold conflict markers, and why Resolve failed.
    pub(super) fn render_markers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sides = SIDES.into_iter().filter(|side| self.resolving.markers[index(*side)]);
        // The first banner holds Show as merge, where this diff stands in for a merge window.
        let toggle = self.resolving.merge_view.as_ref().and(sides.clone().next());
        let mut banners: Vec<_> = sides
            .map(|side| {
                let id = markers_banner_id(side);
                if toggle == Some(side) {
                    let show = cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.show_merge(window, cx);
                    });
                    let text = strings::conflict_markers_side(&self.pane(side).origin.name());
                    let button = (SHOW_MERGE_ID, strings::show_merge());
                    return alert::warning_banner_with_button(id, text, button, show, cx);
                }
                let text = match self.conflict_help(side) {
                    ConflictHelp::Resolve(_) => {
                        let resolve = cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.resolve(window, cx);
                        });
                        return alert::warning_banner_with_button(
                            id,
                            strings::conflict_markers_file(),
                            (RESOLVE_ID, strings::resolve_conflict()),
                            resolve,
                            cx,
                        );
                    }
                    ConflictHelp::None => {
                        strings::conflict_markers_side(&self.pane(side).origin.name())
                    }
                };
                alert::warning_banner(id, text, cx).into_any_element()
            })
            .collect();
        banners.extend(
            self.resolving
                .failed
                .clone()
                .map(|text| alert::warning_banner(RESOLVE_FAILED_ID, text, cx).into_any_element()),
        );
        banners
    }
}
