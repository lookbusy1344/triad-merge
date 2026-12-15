//! The absorb window (spec §7.5.3): a column at the left with the files of `@` over `@` and
//! the commits a hunk may go into, and the diff panes of the current hunk's file.
//! Each hunk starts in the commit that wrote its lines, or in `@` when it stays. The files,
//! the panes and the keys that route a hunk are in [`crate::route_view`]. The commits are its
//! targets, children first, so the digit 1 sends a hunk into the child of `@`. A click on a
//! dot or a mark sends its hunk to the next commit, and from the last back to `@`. The commit
//! rows route nothing. Add commit adds a new commit after the commits, with a description
//! field. A new commit takes hunks that would stay, and whole paths, which no existing commit
//! takes. Done is off while a new commit has no change or no description.
//! Done writes the choices as `absorb --apply --listed-at` does, reports them and ends the
//! run. When it leaves a commit with a new conflict or the working copy stale, the window
//! stays, says so and lists the hunks again; Undo then puts the repository back as it was
//! before Done. Cancel or closing the window ends the run with 0.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, Styled as _, Subscription, Window, div, px,
};
use merge_session::jj_native::{
    AbsorbHunk, AbsorbRequest, Absorbed, Destination, HunkChoice, LineTo, Rewrite, Undone,
};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use vcs::ChangeInfo;

use crate::decorations::Fit;
use crate::diff_window::DiffWindow;
use crate::file_list::RouteMenu;
use crate::pick_list::{self, State};
use crate::route_view::{self, RouteView, Routed, RoutedChange, Source, Targets, WriteChoices};
use crate::strings::{AbsorbTo, SplitBlock};
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, strings, tooltip};

pub use crate::route_view::{
    COMMIT_COLOURS, COMMITS_COUNT_ID, COMMITS_ID, ChangeChoice, PANES_NOTE_ID,
};

/// The element ids tests look up.
pub const DONE_ID: &str = "absorb-done";
pub const UNDO_ID: &str = "absorb-undo";
pub const REFRESH_ID: &str = "absorb-refresh";
pub const KEEP_ID: &str = "absorb-keep";
pub const NOTE_ID: &str = "absorb-note";
pub const EMPTY_ID: &str = "absorb-empty";
pub const SUMMARY_ID: &str = "absorb-summary";
pub const CURRENT_ID: &str = "absorb-current";
pub const SKIPPED_ID: &str = "absorb-skipped";
pub const ADD_ID: &str = "absorb-add";
pub const REMOVE_ID: &str = "absorb-remove";

/// The id of the row of destination `destination`, counted from 0, children first.
#[must_use]
pub fn destination_id(destination: usize) -> ElementId {
    ElementId::Name(format!("absorb-destination-{destination}").into())
}

/// The id of the row of new commit `commit`, counted from 1 as the command line counts it.
#[must_use]
pub fn new_commit_id(commit: usize) -> ElementId {
    ElementId::Name(format!("absorb-new-{commit}").into())
}

/// The id of the description field of new commit `commit`, counted from 1.
#[must_use]
pub fn new_description_id(commit: usize) -> ElementId {
    ElementId::Name(format!("absorb-new-description-{commit}").into())
}

/// The most targets: one for each digit key. New commits past the commits a hunk may go into
/// stop there.
const MOST_TARGETS: usize = route_view::KEYED_TARGETS;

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
    /// Takes what Done and Undo did.
    report: Box<dyn Fn(&str)>,
    close: tool_window::Close,
    fit: Fit,
    /// The last listing; none before the first lands.
    listed: Option<Absorbed>,
    /// The files and panes of the listing, and where each hunk goes: destination `d` is
    /// target `d + 1`.
    routing: Option<(Entity<RouteView>, Subscription)>,
    /// The list is loading, or Done is writing.
    busy: bool,
    /// What happened last: an apply, an undo, or an error.
    note: Option<Note>,
    /// The operation Done last wrote on, for Undo; none once undone.
    applied_at: Option<String>,
    /// The number of new commits, after the commits a hunk may go into.
    new_commits: usize,
    /// The description field of each new commit, commit 1 first. A render adds the field of
    /// a new commit, because a field needs the window.
    descriptions: Vec<Entity<InputState>>,
    changes_focus: FocusHandle,
    commits_focus: FocusHandle,
    commits_scroll: ScrollHandle,
}

/// Open the absorb window on `start` and list the hunks. `report` takes what Done and Undo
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
            new_commits: 0,
            descriptions: Vec::new(),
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

/// Where target `target`, from 1, sends a hunk: destination `target - 1`, then the new
/// commits.
fn absorb_to(destinations: &[Destination], target: usize) -> Option<AbsorbTo<'_>> {
    let index = target.checked_sub(1)?;
    Some(match destinations.get(index) {
        Some(destination) => AbsorbTo::Commit(destination),
        None => AbsorbTo::New(index - destinations.len() + 1),
    })
}

/// The names of `destinations` and of `new_commits` new commits as targets. Only the new
/// commits take a whole path.
fn target_names(destinations: &[Destination], new_commits: usize) -> Targets {
    let named: Rc<[Destination]> = destinations.into();
    let send_to = destinations
        .iter()
        .map(strings::absorb_send_to)
        .chain((1..=new_commits).map(strings::absorb_send_to_new))
        .collect::<Rc<[_]>>();
    Targets {
        menu: RouteMenu {
            send_to,
            keep: strings::split_keep_in(route_view::STAYS_IN_WORKING_COPY),
        },
        stays_mark: route_view::STAYS_IN_WORKING_COPY.into(),
        dot: Box::new(move |number, to| {
            strings::absorb_dot(number, to.and_then(|target| absorb_to(&named, target)))
        }),
        new_from: destinations.len() + 1,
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

    /// Each hunk's chosen commit, by full ID; none where it stays in the working copy or goes
    /// into a new commit.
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
            self.run((Vec::new(), Vec::new()), Vec::new(), false, None, cx);
        }
    }

    /// Whether Done has a hunk to move, each new commit has a change and a description, and
    /// no listing or write runs.
    fn can_apply(&self, cx: &App) -> bool {
        let moves = self.routing().is_some_and(|view| {
            let (to, lines) = view.read(cx).choices();
            !(to.is_empty() && lines.is_empty())
        });
        !self.busy && moves && self.blocker(cx).is_none()
    }

    /// The descriptions typed, new commit 1 first, without the space at their ends.
    fn typed(&self, cx: &App) -> Vec<String> {
        self.descriptions
            .iter()
            .take(self.new_commits)
            .map(|field| field.read(cx).value().trim().to_owned())
            .collect()
    }

    /// The number of hunks with a part that goes into target `to`, or stays in `@` for none.
    fn count(&self, to: Option<usize>, cx: &App) -> usize {
        self.routing().map_or(0, |view| view.read(cx).count(to))
    }

    /// The target of new commit `commit`, from 1.
    fn new_target(&self, commit: usize) -> usize {
        self.destinations().len() + commit
    }

    /// The first new commit that has no change or no description, and what it lacks.
    fn blocker(&self, cx: &App) -> Option<(usize, SplitBlock)> {
        let typed = self.typed(cx);
        (1..=self.new_commits).find_map(|commit| {
            if self.count(Some(self.new_target(commit)), cx) == 0 {
                Some((commit, SplitBlock::NoChange))
            } else if typed.get(commit - 1).is_none_or(String::is_empty) {
                Some((commit, SplitBlock::NoDescription))
            } else {
                None
            }
        })
    }

    /// Why Done is off, as its tooltip tells, while a new commit holds it back.
    #[must_use]
    pub fn apply_blocked(&self, cx: &App) -> Option<SharedString> {
        self.blocker(cx).map(|(commit, reason)| strings::absorb_blocked(commit, reason))
    }

    /// Give the routing the names of the targets, after the number of new commits changed.
    fn name_targets(&self, cx: &mut Context<Self>) {
        if let Some(view) = self.routing() {
            let names = target_names(self.destinations(), self.new_commits);
            view.update(cx, |view, cx| view.set_names(names, cx));
        }
    }

    fn add_commit(&mut self, cx: &mut Context<Self>) {
        if self.new_target(self.new_commits + 1) <= MOST_TARGETS {
            self.new_commits += 1;
            self.name_targets(cx);
            cx.notify();
        }
    }

    /// Remove the last new commit while it takes no hunk.
    fn remove_commit(&mut self, cx: &mut Context<Self>) {
        if self.new_commits > 0 && self.count(Some(self.new_target(self.new_commits)), cx) == 0 {
            self.new_commits -= 1;
            self.descriptions.truncate(self.new_commits);
            self.name_targets(cx);
            cx.notify();
        }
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
        let Some((to, lines)) = self.routing().map(|view| view.read(cx).choices()) else {
            return;
        };
        // A hunk with no target of its own, a divided one included, stays in @.
        let mut choices: Vec<HunkChoice> = (1..=self.hunks().len()).map(HunkChoice::Keep).collect();
        for (hunk, target) in to {
            choices[hunk - 1] = match absorb_to(self.destinations(), target) {
                Some(AbsorbTo::Commit(destination)) => {
                    HunkChoice::Move { hunk, rev: destination.id.as_str().to_owned() }
                }
                Some(AbsorbTo::New(commit)) => HunkChoice::New { hunk, commit },
                None => HunkChoice::Keep(hunk),
            };
        }
        // Only a new commit takes lines: the view sends no lines to an existing commit.
        let new = self.destinations().len();
        let lines = lines.into_iter().map(|line| LineTo { commit: line.commit - new, ..line });
        let commits = self.typed(cx);
        self.run((choices, lines.collect()), commits, true, Some(operation), cx);
    }

    /// `absorb` with `choices` and the new commits `commits` describes, writing when `apply`
    /// holds, then [`Self::ran`].
    fn run(
        &mut self,
        (choices, lines): (Vec<HunkChoice>, Vec<LineTo>),
        commits: Vec<String>,
        apply: bool,
        listed_at: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        let AbsorbStart { cwd, paths, into, discovery, .. } = &self.start;
        let (cwd, paths, into, discovery) =
            (cwd.clone(), paths.clone(), into.clone(), discovery.clone());
        let ran = cx.background_spawn(async move {
            let request = AbsorbRequest {
                into: into.as_deref(),
                choices: &choices,
                commits: &commits,
                lines: &lines,
                apply,
                listed_at: listed_at.as_deref(),
                ..AbsorbRequest::default()
            };
            merge_session::jj_native::absorb(&cwd, &paths, &request, &discovery)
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
                // The new commits are written: the next listing starts without one.
                self.new_commits = 0;
                self.descriptions.clear();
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
                kind: hunk.kind,
                lines: hunk.left.clone().zip(hunk.right.clone()).map(<[_; 2]>::from),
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
        let names = target_names(&listed.destinations, self.new_commits);
        let view = cx.new(|cx| RouteView::new(source, changes, targets, names, cx));
        let subscription = cx.subscribe(&view, |_, _, _: &Routed, cx| cx.notify());
        self.routing = Some((view, subscription));
        self.listed = Some(listed);
    }

    /// Undo the last Done, off the UI thread; refused when anything followed it.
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
        let current = current.and_then(|hunk| self.chosen(cx).get(hunk)).copied();
        let counts: Vec<usize> = std::iter::once(None)
            .chain((1..=self.destinations().len() + self.new_commits).map(Some))
            .map(|to| self.count(to, cx))
            .collect();
        let count = |to: Option<usize>| counts[to.unwrap_or(0)];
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
            let row =
                pick_list::choice_in(row, current == Some(Some(target)), colour, None, None, cx);
            v_flex().bg(colour.opacity(band_opacity)).child(row).into_any_element()
        });
        let rows: Vec<AnyElement> = rows.collect();
        let new = self.descriptions.iter().take(self.new_commits).enumerate().map(|(ix, field)| {
            let commit = ix + 1;
            let target = self.new_target(commit);
            let colour = route_view::target_colour(target);
            let content = strings::absorb_new_commit(target, commit, count(Some(target)));
            let button = (commit == self.new_commits).then(|| self.remove_button(cx)).flatten();
            let row = pick_list::row_with(new_commit_id(commit), &content, state, button, cx);
            let chosen = current == Some(Some(target));
            let id = new_description_id(commit);
            let field = (field, id, strings::absorb_new_description(commit));
            route_view::commit_with_field(row, chosen, colour, field, band_opacity, cx)
        });
        let new: Vec<AnyElement> = new.collect();
        keep.into_iter().chain(rows).chain(new).collect()
    }

    /// The button on the last new commit that removes it, while it takes no hunk.
    fn remove_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let last = self.new_target(self.new_commits);
        (self.new_commits > 0 && self.count(Some(last), cx) == 0).then(|| {
            let button = Button::new(REMOVE_ID)
                .ghost()
                .small()
                .icon(IconName::Close)
                .accessibility_label(strings::split_remove())
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.remove_commit(cx);
                }));
            tooltip::wrap(REMOVE_ID, button, tooltip::build(strings::split_remove()))
                .into_any_element()
        })
    }

    /// The button over the commits that adds a new commit.
    fn add_button(&self, cx: &Context<Self>) -> AnyElement {
        let label = strings::split_add();
        let full = self.new_target(self.new_commits + 1) > MOST_TARGETS;
        let add = Button::new(ADD_ID)
            .ghost()
            .small()
            .icon(IconName::Plus)
            .accessibility_label(label.clone())
            .disabled(self.busy || self.listed.is_none() || full)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_commit(cx)));
        tooltip::wrap(ADD_ID, add, tooltip::build(label)).into_any_element()
    }

    /// Give each new commit its description field.
    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.descriptions.len() < self.new_commits {
            let number = self.descriptions.len() + 1;
            let field = cx.new(|cx| {
                InputState::new(window, cx).placeholder(strings::absorb_new_description(number))
            });
            cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            self.descriptions.push(field);
        }
        if let Some(view) = self.routing().cloned() {
            view.update(cx, |view, cx| view.prepare(window, cx));
        }
    }

    fn commits(&self, cx: &mut Context<Self>) -> route_view::Commits<'_> {
        route_view::Commits {
            targets: self.destinations().len() + self.new_commits,
            buttons: vec![self.add_button(cx)],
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
            let to = self.chosen(cx)[hunk].and_then(|to| absorb_to(self.destinations(), to));
            let row = strings::absorb_hunk(&self.hunks()[hunk], to);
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
        self.prepare(window, cx);
        let summary =
            self.listed.is_some().then(|| strings::absorb_summary(self.hunks().len()).into());
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.busy,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let apply =
            tool_window::write_button(DONE_ID, strings::absorb_done(), !self.can_apply(cx), cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply(cx)));
        let blocked = self.apply_blocked(cx);
        let note = tool_window::note_or_blocked(self.note.as_ref(), blocked.clone());
        let apply = match blocked {
            Some(reason) => {
                tooltip::wrap(DONE_ID, apply, tooltip::build(reason)).into_any_element()
            }
            None => apply.into_any_element(),
        };
        let undo = self.applied_at.is_some().then(|| {
            tool_window::button(UNDO_ID, strings::absorb_undo(), self.busy, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo(cx)))
        });
        let buttons = std::iter::once(refresh.into_any_element())
            .chain(undo.map(IntoElement::into_any_element))
            .chain([apply])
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
        .children(tool_window::status(NOTE_ID, note.as_ref(), cx))
        .child(tool_window::body().child(changes))
        .children(skipped)
    }
}
