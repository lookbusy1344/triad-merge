//! The absorb window (spec §7.5.3): a column at the left with the files of `@` over `@` and
//! the commits a hunk may go into, and the diff panes of the current hunk's file.
//! Each hunk starts in the commit that wrote its lines, or in `@` when it stays. The files,
//! the panes and the keys that route a hunk are in [`crate::route_view`]. The commits are its
//! targets, children first, so the digit 1 sends a hunk into the child of `@`. A click on a
//! dot or a mark sends its hunk to the next commit, and from the last back to `@`. The commit
//! rows route nothing.
//! Apply writes the choices as `absorb --apply --listed-at` does, reports them and ends the
//! run. When it leaves a commit with a new conflict or the working copy stale, the window
//! stays, says so and lists the hunks again; Undo then puts the repository back as it was
//! before Apply. Cancel or closing the window ends the run with 0.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, Styled as _, Subscription, Window, div, px,
};
use merge_session::jj_native::{
    AbsorbHunk, Absorbed, ChangeKind, Destination, HunkChoice, Rewrite, Undone,
};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use vcs::ChangeInfo;

use crate::decorations::Fit;
use crate::diff_window::DiffWindow;
use crate::file_list::RouteMenu;
use crate::pick_list::{self, State};
use crate::route_view::{self, RouteView, Routed, RoutedChange, Source, Targets, WriteChoices};
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, strings};

pub use crate::route_view::{
    COMMIT_COLOURS, COMMITS_COUNT_ID, COMMITS_ID, ChangeChoice, PANES_NOTE_ID,
};

/// The element ids tests look up.
pub const APPLY_ID: &str = "absorb-apply";
pub const UNDO_ID: &str = "absorb-undo";
pub const REFRESH_ID: &str = "absorb-refresh";
pub const KEEP_ID: &str = "absorb-keep";
pub const NOTE_ID: &str = "absorb-note";
pub const EMPTY_ID: &str = "absorb-empty";
pub const SUMMARY_ID: &str = "absorb-summary";
pub const CURRENT_ID: &str = "absorb-current";
pub const SKIPPED_ID: &str = "absorb-skipped";

/// The id of the row of destination `destination`, counted from 0, children first.
#[must_use]
pub fn destination_id(destination: usize) -> ElementId {
    ElementId::Name(format!("absorb-destination-{destination}").into())
}

/// The window's size: the file list, two panes of the diff window and the commits, as the
/// split window has them.
const WINDOW_WIDTH: Pixels = px(1280.);
const WINDOW_HEIGHT: Pixels = px(800.);
/// The titles of the panes: the parents of `@`, and `@`.
const PARENTS_TITLE: &str = "@-";
const AT_TITLE: &str = "@";

/// Whether an apply left something to see to: a commit with a conflict it did not have, or
/// a stale working copy.
fn needs_attention(rewrite: &Rewrite) -> bool {
    rewrite.stale || rewrite.rewritten.iter().any(|effect| !effect.gained().is_empty())
}

/// A listing handed to the window is a listing, not an apply.
const LISTED: bool = false;

/// What the absorb window opens with: the paths and `--into` it lists with, the settings of
/// its panes, and the user's jj config.
pub struct AbsorbStart {
    pub cwd: PathBuf,
    pub paths: Vec<PathBuf>,
    pub into: Option<String>,
    /// The hunks listed before the window opened, shown first; none to list them.
    pub listed: Option<Absorbed>,
    pub settings: WindowSettings,
    pub discovery: Discovery,
}

pub struct AbsorbWindow {
    start: AbsorbStart,
    /// Takes what Apply and Undo did.
    report: Box<dyn Fn(&str)>,
    close: tool_window::Close,
    fit: Fit,
    /// The last listing; none before the first lands.
    listed: Option<Absorbed>,
    /// The files and panes of the listing, and where each hunk goes: destination `d` is
    /// target `d + 1`.
    routing: Option<(Entity<RouteView>, Subscription)>,
    /// The list is loading, or Apply is writing.
    busy: bool,
    /// What happened last: an apply, an undo, or an error.
    note: Option<Note>,
    /// The operation Apply last wrote on, for Undo; none once undone.
    applied_at: Option<String>,
    changes_focus: FocusHandle,
    commits_focus: FocusHandle,
    commits_scroll: ScrollHandle,
}

/// Open the absorb window on `start` and list the hunks. `report` takes what Apply and Undo
/// did, for the terminal, and `exit` ends the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: AbsorbStart,
    report: impl Fn(&str) + 'static,
    exit: impl Fn(ExitCode, &mut App) + 'static,
    cx: &mut App,
) -> Opening<AbsorbWindow> {
    let title = strings::absorb_title();
    let opening = tool_window::open(
        start.settings.theme,
        start.settings.colours,
        gpui_kit::size(WINDOW_WIDTH, WINDOW_HEIGHT),
        Some(title),
        AbsorbWindow::close_requested,
        cx,
        move |changes_focus, cx| AbsorbWindow {
            start,
            report: Box::new(report),
            close: tool_window::Close::new(exit),
            fit: Fit::default(),
            listed: None,
            routing: None,
            busy: false,
            note: None,
            applied_at: None,
            changes_focus,
            commits_focus: cx.focus_handle(),
            commits_scroll: ScrollHandle::new(),
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
        view.update(cx, |this, cx| match this.start.listed.take() {
            Some(listed) => this.ran(Ok(listed), LISTED, cx),
            None => this.refresh(cx),
        });
    })
}

/// The target of each listed hunk: the destination it goes into, from 1, or none when it
/// stays.
fn listed_targets(listed: &Absorbed) -> Vec<Option<usize>> {
    listed
        .hunks
        .iter()
        .map(|hunk| {
            let target = hunk.target()?;
            listed.destinations.iter().position(|d| &d.change == target).map(|d| d + 1)
        })
        .collect()
}

/// The names of `destinations` as targets.
fn destination_names(destinations: &[Destination]) -> Targets {
    let named: Rc<[Destination]> = destinations.into();
    Targets {
        menu: RouteMenu {
            send_to: destinations.iter().map(strings::absorb_send_to).collect::<Rc<[_]>>(),
            keep: strings::split_keep_in(route_view::STAYS_IN_WORKING_COPY),
        },
        stays_mark: route_view::STAYS_IN_WORKING_COPY.into(),
        dot: Box::new(move |number, to| {
            strings::absorb_dot(number, to.and_then(|target| named.get(target - 1)))
        }),
    }
}

impl AbsorbWindow {
    /// The hunks listed, in path order then line order.
    #[must_use]
    pub fn hunks(&self) -> &[AbsorbHunk] {
        self.listed.as_ref().map_or(&[], |listed| &listed.hunks)
    }

    /// The commits a hunk may go into, children first.
    #[must_use]
    pub fn destinations(&self) -> &[Destination] {
        self.listed.as_ref().map_or(&[], |listed| &listed.destinations)
    }

    fn routing(&self) -> Option<&Entity<RouteView>> {
        self.routing.as_ref().map(|(view, _)| view)
    }

    /// Each hunk's target, from 1; none where it stays in `@`.
    fn chosen<'a>(&self, cx: &'a App) -> &'a [Option<usize>] {
        self.routing().map_or(&[], |view| view.read(cx).targets())
    }

    /// The destination of target `target`, from 1.
    fn destination(&self, target: usize) -> Option<&Destination> {
        self.destinations().get(target.checked_sub(1)?)
    }

    /// Each hunk's chosen commit, by full ID; none where it stays in the working copy.
    #[must_use]
    pub fn targets(&self, cx: &App) -> Vec<Option<&str>> {
        self.chosen(cx)
            .iter()
            .map(|to| to.and_then(|to| self.destination(to)).map(|d| d.id.as_str()))
            .collect()
    }

    /// The hunk the keys route, from 0.
    #[must_use]
    pub fn current(&self, cx: &App) -> Option<usize> {
        self.routing().and_then(|view| view.read(cx).current())
    }

    /// The diff view of the file the panes show, once it has loaded.
    #[must_use]
    pub fn shown_diff<'a>(&self, cx: &'a App) -> Option<&'a Entity<DiffWindow>> {
        self.routing().and_then(|view| view.read(cx).shown_diff())
    }

    /// The items of the menu of the current hunk.
    #[must_use]
    pub fn change_choices(&self, cx: &App) -> Vec<ChangeChoice> {
        self.routing().map_or_default(|view| view.read(cx).change_choices())
    }

    /// The focus of the files and the panes, where the keys route the current hunk.
    #[must_use]
    pub fn changes_focus_handle(&self) -> FocusHandle {
        self.changes_focus.clone()
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// List the hunks again, off the UI thread; the choices start over from the listing.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.busy {
            self.run(Vec::new(), false, None, cx);
        }
    }

    /// Whether Apply has a hunk to move, and no listing or write runs.
    fn can_apply(&self, cx: &App) -> bool {
        !self.busy && self.chosen(cx).iter().any(Option::is_some)
    }

    /// Write each hunk's choice, checked against the listing's operation, off the UI thread.
    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(listed) = &self.listed else {
            return;
        };
        if !self.can_apply(cx) {
            return;
        }
        let operation = listed.operation.clone();
        let choices = self
            .chosen(cx)
            .iter()
            .enumerate()
            .map(|(index, to)| {
                let hunk = index + 1;
                match to.and_then(|to| self.destination(to)) {
                    Some(destination) => {
                        HunkChoice::Move { hunk, rev: destination.id.as_str().to_owned() }
                    }
                    None => HunkChoice::Keep(hunk),
                }
            })
            .collect();
        self.run(choices, true, Some(operation), cx);
    }

    /// `absorb` with `choices`, writing when `apply` holds, then [`Self::ran`].
    fn run(
        &mut self,
        choices: Vec<HunkChoice>,
        apply: bool,
        listed_at: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        let AbsorbStart { cwd, paths, into, discovery, .. } = &self.start;
        let (cwd, paths, into, discovery) =
            (cwd.clone(), paths.clone(), into.clone(), discovery.clone());
        let ran = cx.background_spawn(async move {
            merge_session::jj_native::absorb(
                &cwd,
                &paths,
                into.as_deref(),
                &choices,
                apply,
                listed_at.as_deref(),
                &discovery,
            )
        });
        tool_window::receive(ran, move |this, ran, cx| this.ran(ran, apply, cx), cx);
        cx.notify();
    }

    fn ran(&mut self, ran: Result<Absorbed, ResolveError>, applied: bool, cx: &mut Context<Self>) {
        self.busy = false;
        let applied = applied.then(|| ran.as_ref().ok().map(strings::absorb_note)).flatten();
        if let Some(note) = &applied {
            (self.report)(note);
        }
        if self.end_if_closing(cx) {
            if let Err(error) = &ran {
                tracing::warn!(%error, "absorb failed as the window closed; the run ends anyway");
            }
            return;
        }
        match (ran, applied) {
            (Ok(absorbed), Some(_)) if !needs_attention(&absorbed.rewrite) => {
                self.close_requested(cx);
                return;
            }
            (Ok(absorbed), Some(note)) => {
                self.applied_at = Some(absorbed.rewrite.operation);
                self.note = Some(Note::Warning(note.into()));
                // The working copy lost the moved hunks: list what is left.
                self.refresh(cx);
            }
            (Ok(listed), None) => self.listed(listed, cx),
            (Err(error), _) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Show `listed`: each hunk going where the listing sends it, on the first hunk.
    fn listed(&mut self, listed: Absorbed, cx: &mut Context<Self>) {
        let changes = listed
            .hunks
            .iter()
            .map(|hunk| RoutedChange {
                path: hunk.path.clone(),
                kind: ChangeKind::Hunk,
                lines: Some([hunk.left.clone(), hunk.right.clone()]),
            })
            .collect();
        let source = Source {
            cwd: self.start.cwd.clone(),
            discovery: self.start.discovery.clone(),
            at: listed.at.clone(),
            titles: pane_titles(&listed.rewrite.target),
            settings: self.start.settings.clone(),
        };
        let targets = listed_targets(&listed);
        let names = destination_names(&listed.destinations);
        let view = cx.new(|cx| RouteView::new(source, changes, targets, names, cx));
        let subscription = cx.subscribe(&view, |_, _, _: &Routed, cx| cx.notify());
        self.routing = Some((view, subscription));
        self.listed = Some(listed);
    }

    /// Undo the last Apply, off the UI thread; refused when anything followed it.
    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(applied_at) = self.applied_at.clone().filter(|_| !self.busy) else {
            return;
        };
        self.busy = true;
        let (cwd, discovery) = (self.start.cwd.clone(), self.start.discovery.clone());
        let undone = cx.background_spawn(async move {
            merge_session::jj_native::undo_absorb(&cwd, &applied_at, &discovery)
        });
        tool_window::receive(undone, Self::undone, cx);
        cx.notify();
    }

    fn undone(&mut self, undone: Result<Undone, ResolveError>, cx: &mut Context<Self>) {
        self.busy = false;
        if let Ok(Undone { stale }) = undone {
            let note = strings::absorb_undone(stale);
            (self.report)(&note);
            self.applied_at = None;
            self.note =
                Some(if stale { Note::Warning(note.into()) } else { Note::Outcome(note.into()) });
        }
        if self.end_if_closing(cx) {
            if let Err(error) = &undone {
                tracing::warn!(%error, "the undo failed as the window closed; the absorb stays");
            }
            return;
        }
        match undone {
            Ok(_) => self.refresh(cx),
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Whether the window may close. Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(None, self.busy, ExitCode::Resolved, cx)
    }

    /// End the run when a close waits and no job runs.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy, ExitCode::Resolved, cx)
    }

    /// `@`, then each destination on a band of its colour. The rows show where hunks go and
    /// route nothing: the keys and the menus of a hunk route it.
    fn render_commits(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let current = self.current(cx);
        let state = State { disabled: current.is_none(), ..State::default() };
        // A copy, so the rows can take listeners: one small entry for each hunk.
        let chosen = self.chosen(cx).to_vec();
        let current = current.and_then(|hunk| chosen.get(hunk)).copied();
        let count = |to: Option<usize>| chosen.iter().filter(|c| **c == to).count();
        // A listing rewrites nothing, so its target is the working-copy commit as it stands.
        let keep = self.listed.as_ref().map(|listed| {
            let content = strings::absorb_keep(&listed.rewrite.target, count(None));
            let row = pick_list::row(KEEP_ID, &content, state, cx);
            pick_list::choice(row, current == Some(None), cx).into_any_element()
        });
        let band_opacity = self.start.settings.colours.band_opacity.get(cx.theme().is_dark());
        let rows = self.destinations().iter().enumerate().map(|(d, destination)| {
            let target = d + 1;
            let colour = route_view::target_colour(target);
            let content = strings::absorb_destination(destination, target, count(Some(target)));
            let row = pick_list::row(destination_id(d), &content, state, cx);
            let row = pick_list::choice_in(row, current == Some(Some(target)), colour);
            v_flex().bg(colour.opacity(band_opacity)).child(row).into_any_element()
        });
        keep.into_iter().chain(rows).collect()
    }

    fn commits(&self, cx: &mut Context<Self>) -> route_view::Commits<'_> {
        route_view::Commits {
            targets: self.destinations().len(),
            buttons: Vec::new(),
            focus: &self.commits_focus,
            scroll: &self.commits_scroll,
            rows: self.render_commits(cx),
        }
    }

    /// The files and the panes, with the current hunk over the panes; or that there is no
    /// hunk.
    fn render_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let focused = div().track_focus(&self.changes_focus).flex_1().min_w_0();
        let Some(view) = self.routing().filter(|_| !self.hunks().is_empty()) else {
            let muted = cx.theme().muted_foreground;
            let empty = self
                .listed
                .is_some()
                .then(|| pick_list::note(EMPTY_ID, strings::absorb_empty(), muted));
            let files = div().p(pick_list::LIST_INSET).children(empty);
            let commits = self.commits(cx);
            return div()
                .flex()
                .flex_1()
                .h_full()
                .child(route_view::column(files, commits, cx))
                .child(focused)
                .into_any_element();
        };
        let current = self.current(cx).map(|hunk| {
            let target = self.chosen(cx)[hunk].and_then(|to| self.destination(to));
            let row = strings::absorb_hunk(&self.hunks()[hunk], target);
            route_view::current_row(CURRENT_ID, &row, cx).into_any_element()
        });
        route_view::changes_area(view, &self.changes_focus, current, self.commits(cx), cx)
            .on_action(cx.listener(|this, _: &WriteChoices, _, cx| this.apply(cx)))
            .into_any_element()
    }
}

/// The panes' titles: `@-`, and `@` with the change ID of the listed `at`.
fn pane_titles(at: &ChangeInfo) -> [String; 2] {
    let id = at.change_id.as_deref().unwrap_or(&at.commit);
    [PARENTS_TITLE.to_owned(), format!("{AT_TITLE} {id}")]
}

impl Render for AbsorbWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(view) = self.routing().cloned() {
            view.update(cx, |view, cx| view.prepare(window, cx));
        }
        let summary =
            self.listed.is_some().then(|| strings::absorb_summary(self.hunks().len()).into());
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.busy,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let apply =
            tool_window::write_button(APPLY_ID, strings::absorb_apply(), !self.can_apply(cx), cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply(cx)));
        let undo = self.applied_at.is_some().then(|| {
            tool_window::button(UNDO_ID, strings::absorb_undo(), self.busy, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo(cx)))
        });
        let buttons = std::iter::once(refresh.into_any_element())
            .chain(undo.map(IntoElement::into_any_element))
            .chain([apply.into_any_element()])
            .collect::<Vec<_>>();
        let skipped = self.listed.as_ref().map(|listed| &listed.skipped).filter(|s| !s.is_empty());
        let skipped = skipped.map(|skipped| {
            let lines = skipped
                .iter()
                .map(|(path, reason)| strings::absorb_skipped(path.as_str(), reason))
                .collect::<Vec<_>>();
            tool_window::footer(SKIPPED_ID, SharedString::from(lines.join("\n")), cx)
        });
        let changes = self.render_changes(cx);
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, strings::absorb_title(), window, cx, move |_, cx| {
            this.update(cx, AbsorbWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(SUMMARY_ID, summary, buttons, cx))
        .children(tool_window::status(NOTE_ID, self.note.as_ref(), cx))
        .child(tool_window::body().child(changes))
        .children(skipped)
    }
}
