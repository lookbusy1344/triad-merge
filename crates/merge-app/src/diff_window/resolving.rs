//! Conflict markers in the diff window (spec §6.1): a banner names each side that holds
//! them, and Resolve opens the working-copy file's conflict in the merge window.
//!
//! The diff window stays open under the merge window. While that one is open, it takes over
//! the app's [`Finish`], so its end comes back here; the diff window then reads the file
//! again. Until then a request to close the diff window brings the merge window forward.

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, ClickEvent, Context, Entity,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use merge_core::diff2::Side;
use merge_core::document::MergeDocument;
use merge_core::markers::has_conflict_start;
use merge_core::text::Text;
use merge_session::repository::Discovery;
use merge_session::resolve::Snapshot;

use super::{DiffLookup, DiffWindow, Origin, SIDES, index};
use crate::load_error::LoadError;
use crate::window::{MergeWindow, WindowSettings};
use crate::{ExitCode, Finish, alert, button, finish, ignore_closed_view, strings, tool_window};

/// The element id of the button that opens the merge window.
pub const RESOLVE_ID: &str = "diff-resolve";
/// The element id of the banner that says why Resolve opened nothing.
pub const RESOLVE_FAILED_ID: &str = "diff-resolve-failed";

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
    fn load(self) -> Result<(MergeDocument, WindowSettings), LoadError> {
        let Self { file, discovery, settings } = self;
        let cwd = crate::run::working_dir(settings.cwd.as_deref());
        let mut repo = discovery.of_file(&file);
        let options = settings.rules.options(&mut repo, &cwd, &file)?;
        let opened =
            merge_session::resolve::load(&mut repo, &cwd, &file, Snapshot::Take)?.open(options)?;
        Ok(crate::resolve_queue::window_settings(opened, &cwd, repo, settings))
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
    /// The `resolve` command for this path, where the diff is about another version of the
    /// file and not its conflict.
    Command(String),
}

/// The merge window Resolve opened.
enum Merging {
    Idle,
    /// The conflict is loading, or its window is opening.
    Opening,
    Open {
        window: AnyWindowHandle,
        /// What finishes the diff window, put back once the merge window ends.
        outer: Option<Finish>,
    },
}

/// The diff window's conflict markers and the merge window that resolves them.
pub(super) struct Resolving {
    help: ConflictHelp,
    /// Whether each side holds conflict markers, left then right.
    markers: [bool; 2],
    merging: Merging,
    /// Why the last Resolve opened nothing.
    failed: Option<SharedString>,
}

impl Resolving {
    pub(super) fn new(help: ConflictHelp, texts: [&Text; 2]) -> Self {
        Self { help, markers: held_markers(texts), merging: Merging::Idle, failed: None }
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
pub(super) fn held_markers(texts: [&Text; 2]) -> [bool; 2] {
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

    /// Bring the merge window Resolve opened forward; true while there is one, or one is on
    /// its way.
    pub(super) fn raise_merge(&self, cx: &mut App) -> bool {
        match &self.resolving.merging {
            Merging::Idle => false,
            Merging::Opening => true,
            Merging::Open { window, .. } => tool_window::raise(Some(*window), cx),
        }
    }

    /// End the diff window with 0, unless a merge window is open, which comes forward.
    pub(super) fn finish_run(&self, cx: &mut App) {
        if !self.raise_merge(cx) {
            finish(ExitCode::Resolved, cx);
        }
    }

    /// Open the conflict in the merge window, loaded off the UI thread.
    fn resolve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.raise_merge(cx) {
            return;
        }
        let ConflictHelp::Resolve(resolver) = self.resolving.help.clone() else {
            return;
        };
        self.resolving.merging = Merging::Opening;
        self.resolving.failed = None;
        cx.notify();
        let loaded = cx.background_spawn(async move { (*resolver).load() });
        cx.spawn_in(window, async move |this, cx| {
            let opened = match loaded.await {
                Ok((doc, settings)) => {
                    let Ok(opening) = cx.update(|_, cx| crate::window::open(doc, settings, cx))
                    else {
                        return;
                    };
                    opening.await.map_err(LoadError::from)
                }
                Err(error) => Err(error),
            };
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.merge_opened(opened, window, cx);
            }));
        })
        .detach();
    }

    /// Take over the app's [`Finish`] for the merge window that opened, or say why none did.
    fn merge_opened(
        &mut self,
        opened: Result<(AnyWindowHandle, Entity<MergeWindow>), LoadError>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        match opened {
            Ok((merge, _)) => {
                let outer = cx.try_global::<Finish>().cloned();
                self.resolving.merging = Merging::Open { window: merge, outer };
                let (this, here) = (cx.weak_entity(), window.window_handle());
                cx.set_global(Finish::new(move |_, cx| {
                    let this = this.clone();
                    // The finishing window is still borrowed; close it once that ends.
                    cx.defer(move |cx| {
                        ignore_closed_view(here.update(cx, |_, window, cx| {
                            ignore_closed_view(this.update(cx, |this, cx| this.merged(window, cx)));
                        }));
                    });
                }));
            }
            Err(error) => {
                tracing::warn!(%error, "the conflict did not open");
                self.resolving.merging = Merging::Idle;
                self.resolving.failed = Some(crate::error_text::describe(&error).into());
            }
        }
        cx.notify();
    }

    /// The merge window finished, whether or not it saved: close it, and read the file again.
    fn merged(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let merging = std::mem::replace(&mut self.resolving.merging, Merging::Idle);
        let Merging::Open { window: merge, outer } = merging else {
            return;
        };
        if let Some(outer) = outer {
            cx.set_global(outer);
        }
        tool_window::remove(merge, cx);
        window.activate_window();
        self.disk_changed(Side::Right, window, cx);
        cx.notify();
    }

    /// The banners over the sides that hold conflict markers, and why Resolve failed.
    pub(super) fn render_markers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sides = SIDES.into_iter().filter(|side| self.resolving.markers[index(*side)]);
        let mut banners: Vec<_> = sides
            .map(|side| {
                let id = markers_banner_id(side);
                let text = match self.conflict_help(side) {
                    ConflictHelp::Resolve(_) => return Self::render_resolve(id, cx),
                    ConflictHelp::Command(path) => strings::conflict_markers_now(path),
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

    /// The banner over a conflicted working-copy file, with the button that resolves it.
    fn render_resolve(id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let text = strings::conflict_markers_file();
        let banner = alert::banner_style(h_flex(), theme.warning, theme);
        let fill = theme.background;
        let label = theme.foreground;
        banner
            .id(id)
            .test_support()
            .role(Role::Alert)
            .aria_label(text.clone())
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .child(div().min_w_0().child(text))
            .child(
                button::outlined(RESOLVE_ID, strings::resolve_conflict(), cx)
                    .bg(fill)
                    .text_color(label)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.resolve(window, cx)),
                    ),
            )
            .into_any_element()
    }
}
