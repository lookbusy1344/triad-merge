//! The absorb window (spec §7.5.3): a column at the left with the files of `@` over `@` and
//! the commits a hunk may go into, and the diff panes of the current hunk's file.
//! Each hunk starts in the commit that wrote its lines, or in `@` when it stays. The files,
//! the panes and the keys that route a hunk are in [`crate::route_view`]. The commits are its
//! targets, children first, so the digit 1 sends a hunk into the child of `@`. A click on a
//! dot or a mark sends its hunk to the next commit, and from the last back to `@`. The commit
//! rows route nothing. Add commit adds a new commit after the commits, with a description
//! field. A new commit takes hunks that would stay, and whole paths. An existing commit takes
//! a whole path when no later commit changes the path. The placement button puts the new commits under `@` or on its parents.
//! Save and Done are off while a new commit has no change or no description.
//! Save writes the choices as `absorb --apply --listed-at` does, reports them and lists the
//! hunks again. Done writes them in the same way and ends the run. After a Save with nothing
//! more to move, Done ends the run without a write. When Done leaves a commit with a new
//! conflict or the working copy stale, the window stays, says so and lists the hunks again.
//! After a write that keeps the window, Undo puts the repository back as it was before the
//! write. Cancel or closing the window ends the run with 0. A close or Refresh with choices
//! asks first ([`route_host::request_close`]).

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div,
};
use merge_session::jj_native::{
    AbsorbHunk, AbsorbRequest, Absorbed, Destination, Goes, HunkChoice, LineTo, Placement, Rewrite,
    Undoable,
};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use merge_session::route_json::ReviewEvent;
use vcs::{ChangeInfo, IdKind};

use crate::closing::problem_of;
use crate::diff_window::DiffWindow;
use crate::file_list::RouteMenu;
use crate::new_commits::{self, NewCommits};
use crate::pick_list::{self, Row};
use crate::route_host::{self, Frame, Host, HostParts, LISTED, PARENTS_TITLE, Reporter, RouteHost};
use crate::route_view::{self, RoutedChange, Source, Targets};
use crate::strings::AbsorbTo;
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{Finish, strings};

pub use crate::new_commits::{
    ADD_ID, description_id as new_description_id, remove_id, row_id as new_commit_id,
};
pub use crate::pick_list::COUNT_ID as HUNKS_ID;
pub use crate::route_host::{PLACEMENT_ID, RESULT_ID, SAVE_ID, SKIPPED_ID, UNDO_ID, saved_id};
pub use crate::route_view::{
    COMMIT_COLOURS, COMMITS_COUNT_ID, COMMITS_ID, ChangeChoice, PANES_NOTE_ID,
};

/// The element ids tests look up.
pub const DONE_ID: &str = "absorb-done";
pub const REFRESH_ID: &str = "absorb-refresh";
pub const KEEP_ID: &str = "absorb-keep";
pub const NOTE_ID: &str = "absorb-note";
pub const EMPTY_ID: &str = "absorb-empty";
pub const SUMMARY_ID: &str = "absorb-summary";
pub const CURRENT_ID: &str = "absorb-current";
pub const REASON_ID: &str = "absorb-reason";

/// The id of the row of destination `destination`, counted from 0, children first.
#[must_use]
pub fn destination_id(destination: usize) -> ElementId {
    ElementId::Name(format!("absorb-destination-{destination}").into())
}

/// An absorb needs no new commit.
const FEWEST_NEW_COMMITS: usize = 0;

/// The title of the right pane: `@`.
const AT_TITLE: &str = "@";

/// Whether an apply left something to see to: a commit with a conflict it did not have, or
/// a stale working copy.
fn needs_attention(rewrite: &Rewrite) -> bool {
    rewrite.stale || rewrite.rewritten.iter().any(|effect| !effect.gained().is_empty())
}

/// What the absorb window opens with: the paths and `--into` it lists with, the settings of
/// its panes, and the user's jj config.
pub struct AbsorbStart {
    pub cwd: PathBuf,
    pub paths: Vec<PathBuf>,
    pub into: Option<String>,
    /// The revset of the commit to absorb from; none for `@`.
    pub from: Option<String>,
    /// The hunks listed before the window opened, shown first; none to list them.
    pub listed: Option<Absorbed>,
    /// The new commits and choices of the split window that this window takes over; none for
    /// a window that `absorb` opens.
    pub handed: Option<Handed>,
    /// Report each write and Undo as a JSON line, as `--review --json` asks.
    pub json: bool,
    /// The reason for the choice of each `(hunk, text)` of `listed`, hunk from 1.
    pub notes: Vec<(usize, String)>,
    pub settings: WindowSettings,
    pub discovery: Discovery,
}

/// What the split window hands to the absorb window that takes its place, with the listing
/// of its choices: its new commits and the revset that Undo brings back.
pub struct Handed {
    /// The description of each new commit, commit 1 first.
    pub commits: Vec<String>,
    pub placement: Placement,
    /// The revset of the source before the last write of the split window; none without a
    /// write, or on `@`.
    pub from_before_write: Option<String>,
}

pub struct AbsorbWindow {
    start: AbsorbStart,
    /// The routing sends destination `d` as target `d + 1`, then the new commits.
    host: Host,
    /// The last listing; none before the first lands.
    listed: Option<Absorbed>,
    /// Save wrote hunks in this run.
    saved: bool,
    /// The window closes when the write in progress lands, as Done asks; Save keeps it.
    close_after_write: bool,
    /// The operation of the Save that left the source `--from` names empty without a
    /// description, so that jj abandoned it. Nothing lists while that write stands.
    abandoned_at: Option<String>,
    /// The revset of the source before the last write, which Undo brings back.
    from_before_write: Option<String>,
}

/// Open the absorb window on `start` and list the hunks. `report` takes what Done and Undo
/// did, for the terminal, and `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: AbsorbStart,
    report: impl Fn(&str) + 'static,
    finish: Finish,
    cx: &mut App,
) -> Opening<AbsorbWindow> {
    let (settings, json) = (start.settings.clone(), start.json);
    route_host::open(
        &settings,
        strings::absorb_title(),
        parts(Reporter::new(Box::new(report), json), tool_window::Close::new(finish)),
        route_host::request_close::<AbsorbWindow>,
        move |host| AbsorbWindow::new(start, host),
        AbsorbWindow::opened,
        cx,
    )
}

/// Make the absorb window on `start` the view of `window`, in place of the split window that
/// hands it the end of its run and its writes, and show the listing of `start`.
pub(crate) fn take_window(
    start: AbsorbStart,
    route_host::Ending { report, exit, written }: route_host::Ending,
    window: &mut Window,
    cx: &mut App,
) -> Entity<AbsorbWindow> {
    let band_opacity = start.settings.colours.band_opacity;
    route_host::take_window(
        (strings::absorb_title(), band_opacity),
        (parts(report, exit), written),
        route_host::request_close::<AbsorbWindow>,
        move |host| AbsorbWindow::new(start, host),
        AbsorbWindow::opened,
        window,
        cx,
    )
}

/// The parts of an absorb window's host, with its new commits.
fn parts(report: Reporter, exit: tool_window::Close) -> HostParts {
    let labels = new_commits::Labels {
        row: strings::absorb_new_commit,
        description: strings::absorb_new_description,
        blocked: strings::absorb_blocked,
        remove_title: strings::absorb_remove_title,
    };
    HostParts {
        commits: NewCommits::new(FEWEST_NEW_COMMITS, labels),
        report,
        exit,
        write: Undoable::Absorb,
    }
}

/// The target of each listed hunk, from 1: the destination it goes into, then the new
/// commit; none when it stays.
fn listed_targets(listed: &Absorbed) -> Vec<Option<usize>> {
    let new = listed.destinations.len();
    listed
        .hunks
        .iter()
        .map(|hunk| {
            if let Goes::New(commit) = hunk.goes {
                return Some(new + commit);
            }
            let target = hunk.target()?;
            listed.destinations.iter().position(|d| &d.change == target).map(|d| d + 1)
        })
        .collect()
}

/// The destinations that take `hunk` as targets, from 1; none for a hunk, which each takes.
fn fitting_targets(destinations: &[Destination], hunk: &AbsorbHunk) -> Option<Vec<usize>> {
    let fits = hunk.fits.as_ref()?;
    Some(
        destinations
            .iter()
            .enumerate()
            .filter(|(_, d)| fits.contains(&d.change))
            .map(|(index, _)| index + 1)
            .collect(),
    )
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

/// The names of `destinations` and of `new_commits` new commits as targets, with `source`,
/// where a hunk stays. A hunk that stays shows jj's `@` with `at_mark`. A whole path goes to
/// the new commits and to the destinations its listing names.
fn target_names(
    destinations: &[Destination],
    new_commits: usize,
    (source, at_mark): (SharedString, bool),
) -> Targets {
    let named: Rc<[Destination]> = destinations.into();
    let send_to = destinations
        .iter()
        .map(strings::absorb_send_to)
        .chain((1..=new_commits).map(strings::absorb_send_to_new))
        .collect::<Rc<[_]>>();
    Targets {
        menu: RouteMenu { send_to, keep: strings::split_keep_in(&source) },
        stays_mark: if at_mark {
            route_view::STAYS_IN_WORKING_COPY.into()
        } else {
            route_view::UNCHOSEN_MARK.into()
        },
        dot: Box::new({
            let (named, source) = (Rc::clone(&named), source.clone());
            move |number, to| {
                let to = to.and_then(|target| absorb_to(&named, target));
                strings::absorb_dot(number, to, &source)
            }
        }),
        count: Box::new(move |count, to| {
            strings::absorb_count(count, to.and_then(|target| absorb_to(&named, target)), &source)
        }),
        rest: Box::new(strings::absorb_count_rest),
        new_from: destinations.len() + 1,
    }
}

impl AbsorbWindow {
    fn new(start: AbsorbStart, host: Host) -> Self {
        Self {
            start,
            host,
            listed: None,
            saved: false,
            close_after_write: true,
            abandoned_at: None,
            from_before_write: None,
        }
    }

    /// Take the new commits and the writes that the split window handed over, then show the
    /// listing made before the window opened, or list.
    fn opened(&mut self, cx: &mut Context<Self>) {
        self.host.set_notes(std::mem::take(&mut self.start.notes));
        if let Some(handed) = self.start.handed.take() {
            self.host.commits.preset(handed.commits);
            self.host.placement = handed.placement;
            self.saved = self.host.has_saved();
            self.from_before_write = handed.from_before_write;
        }
        match self.start.listed.take() {
            Some(listed) => self.ran(Ok(listed), LISTED, cx),
            None => self.refresh(cx),
        }
    }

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

    /// The name of the source, and whether it is jj's `@`; `@` before the first listing.
    fn named(&self) -> (SharedString, bool) {
        self.listed.as_ref().map_or_else(
            || (route_view::STAYS_IN_WORKING_COPY.into(), true),
            |listed| (strings::absorb_source(listed), listed.working_copy),
        )
    }

    /// The destination of target `target`, from 1.
    fn destination(&self, target: usize) -> Option<&Destination> {
        self.destinations().get(target.checked_sub(1)?)
    }

    /// Each hunk's chosen commit, by full ID; none where it stays in the working copy or goes
    /// into a new commit.
    #[must_use]
    pub fn targets(&self, cx: &App) -> Vec<Option<&str>> {
        self.host
            .routing
            .targets(cx)
            .iter()
            .map(|to| to.and_then(|to| self.destination(to)).map(|d| d.id.as_str()))
            .collect()
    }

    /// The hunk the keys route, from 0.
    #[must_use]
    pub fn current(&self, cx: &App) -> Option<usize> {
        self.host.routing.current(cx)
    }

    /// The diff view of the file the panes show, once it has loaded.
    #[must_use]
    pub fn shown_diff<'a>(&self, cx: &'a App) -> Option<&'a Entity<DiffWindow>> {
        self.host.routing.shown_diff(cx)
    }

    /// The items of the menu of the current hunk.
    #[must_use]
    pub fn change_choices(&self, cx: &App) -> Vec<ChangeChoice> {
        self.host.routing.change_choices(cx)
    }

    /// The focus of the files and the panes, where the keys route the current hunk.
    #[must_use]
    pub fn changes_focus_handle(&self) -> FocusHandle {
        self.host.changes_focus.clone()
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.host.note()
    }

    /// Why Done is off, as its tooltip tells, while a new commit holds it back.
    #[must_use]
    pub fn apply_blocked(&self, cx: &App) -> Option<SharedString> {
        self.host.blocked(cx)
    }

    /// Whether a hunk or a line of a hunk leaves `@` now.
    fn moves(&self, cx: &App) -> bool {
        let (to, lines) = self.host.routing.choices(cx);
        !(to.is_empty() && lines.is_empty())
    }

    /// Whether Save has a hunk to move, each new commit has a change and a description, and
    /// no listing or write runs.
    fn can_apply(&self, cx: &App) -> bool {
        !self.host.busy && self.moves(cx) && self.host.blocked(cx).is_none()
    }

    /// Whether the source is gone: the last write abandoned it, and no Undo brought it back.
    fn source_gone(&self) -> bool {
        self.abandoned_at.is_some() && self.abandoned_at.as_deref() == self.host.applied_at()
    }

    /// Whether Done closes without a write: Save wrote hunks, nothing leaves `@` now, and no
    /// new commit is added or described.
    fn finishes_unwritten(&self, cx: &App) -> bool {
        self.saved && !self.moves(cx) && !self.host.commits.changed(cx)
    }

    /// Give the routing the names of the targets, after the number of new commits changed.
    fn name_targets(&self, cx: &mut App) {
        let names = target_names(self.destinations(), self.host.commits.count(), self.named());
        self.host.routing.set_names(names, cx);
    }

    fn add_commit(&mut self, cx: &mut Context<Self>) {
        if self.host.commits.add() {
            self.name_targets(cx);
            cx.notify();
        }
    }

    /// Write each hunk's choice, checked against the listing's operation, off the UI thread.
    /// The window closes once they are written when `close` holds, and lists again otherwise.
    fn apply(&mut self, close: bool, cx: &mut Context<Self>) {
        let Some(listed) = &self.listed else {
            return;
        };
        if !self.can_apply(cx) {
            return;
        }
        let listing = listed.listing.clone();
        let (to, lines) = self.host.routing.choices(cx);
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
        let commits = self.host.commits.typed(cx);
        self.close_after_write = close;
        self.run((choices, lines.collect()), commits, true, Some(listing), cx);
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
        self.host.busy = true;
        self.host.clear_notes();
        let AbsorbStart { cwd, paths, into, from, discovery, .. } = &self.start;
        let (cwd, paths, into, from, discovery) =
            (cwd.clone(), paths.clone(), into.clone(), from.clone(), discovery.clone());
        let placement = self.host.placement;
        let run = move || {
            let request = AbsorbRequest {
                into: into.as_deref(),
                from: from.as_deref(),
                choices: &choices,
                commits: &commits,
                lines: &lines,
                placement,
                apply,
                listed_at: listed_at.as_deref(),
                ..AbsorbRequest::default()
            };
            merge_session::jj_native::absorb(&cwd, &paths, &request, &discovery)
        };
        let problems = move |ran: &_| if apply { problem_of(ran) } else { Vec::new() };
        let Some(ran) = self.host.finish().write_repository(cx, run, problems) else {
            return;
        };
        tool_window::receive_written(
            ran,
            self.host.finish(),
            move |this, ran, cx| this.ran(ran, apply, cx),
            cx,
        );
        cx.notify();
    }

    fn ran(&mut self, ran: Result<Absorbed, ResolveError>, applied: bool, cx: &mut Context<Self>) {
        self.host.busy = false;
        if applied && ran.is_err() {
            self.host.stay_after_failure();
        }
        let applied = applied.then(|| ran.as_ref().ok().map(strings::absorb_note)).flatten();
        if let (Some(note), Ok(absorbed)) = (&applied, &ran) {
            self.host
                .report
                .tell(note, &ReviewEvent::AbsorbWrite { absorbed, placement: self.host.placement });
        }
        if self.host.end_if_closing(cx) {
            if let Err(error) = &ran {
                tracing::warn!(%error, "the listing failed as the window closed");
            }
            return;
        }
        match (ran, applied) {
            (Ok(absorbed), Some(_))
                if self.close_after_write && !needs_attention(&absorbed.rewrite) =>
            {
                self.host.close_requested(cx);
                return;
            }
            (Ok(mut absorbed), Some(note)) => {
                let note = if needs_attention(&absorbed.rewrite) {
                    match strings::new_conflict_note(
                        &absorbed.rewrite.rewritten,
                        absorbed.rewrite.stale,
                    ) {
                        Some(line) => Note::Warning { line: line.into(), full: Some(note.into()) },
                        None => Note::warning(note),
                    }
                } else {
                    Note::Outcome(note.into())
                };
                self.host.set_applied(Some(absorbed.rewrite.operation.clone()));
                self.saved = true;
                // The routing still holds the choices that the write took.
                let first = self.destinations().len() + 1;
                let written = std::mem::take(&mut absorbed.commits).into_iter().enumerate();
                let counts = written
                    .map(|(ix, commit)| (commit, self.host.count(Some(first + ix), cx)))
                    .collect::<Vec<_>>();
                self.host.keep_saved(counts.into_iter());
                // The new commits are written: the next listing starts without one.
                self.host.commits.reset();
                self.host.set_note(note);
                if self.start.from.is_some() && absorbed.relist.is_none() {
                    // No commit has the source's change ID to list: show it empty.
                    self.abandoned_at = self.host.applied_at().map(str::to_owned);
                    self.from_before_write = None;
                    self.listed(
                        Absorbed { hunks: Vec::new(), skipped: Vec::new(), ..absorbed },
                        cx,
                    );
                } else {
                    self.from_before_write = match absorbed.relist {
                        Some(relist) if self.start.from.is_some() => {
                            self.start.from.replace(relist)
                        }
                        _ => None,
                    };
                    // The source lost the moved hunks: list what is left.
                    self.refresh(cx);
                }
            }
            (Ok(listed), None) => self.listed(listed, cx),
            (Err(error), _) => self.host.set_note(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Show `listed`: each hunk going where the listing sends it, on the first hunk. A source
    /// that `--from` names lists again by its change ID, or by its commit ID while the change
    /// is divergent. A move of `@` thus keeps the window on it.
    fn listed(&mut self, listed: Absorbed, cx: &mut Context<Self>) {
        self.host.set_children(listed.has_children, strings::absorb_source(&listed));
        if self.start.from.is_some()
            && let Some(relist) = &listed.relist
        {
            self.start.from = Some(relist.clone());
        }
        let changes = listed
            .hunks
            .iter()
            .map(|hunk| {
                let (left, right) = (hunk.left.as_ref(), hunk.right.as_ref());
                RoutedChange::new(&hunk.path, hunk.kind, left, right)
                    .fitting(fitting_targets(&listed.destinations, hunk))
            })
            .collect();
        let source = Source {
            cwd: self.start.cwd.clone(),
            discovery: self.start.discovery.clone(),
            at: listed.at.clone(),
            titles: pane_titles(&listed),
            settings: self.start.settings.clone(),
            finish: self.host.finish().clone(),
        };
        let targets = listed_targets(&listed);
        self.host.commits.set_first(listed.destinations.len() + 1);
        let source_name = (strings::absorb_source(&listed), listed.working_copy);
        let names = target_names(&listed.destinations, self.host.commits.count(), source_name);
        let band_opacity = self.host.band_opacity;
        self.host.routing.show(source, changes, targets, names, band_opacity, cx);
        let lines: Vec<LineTo> = listed.hunks.iter().flat_map(|hunk| hunk.lines.clone()).collect();
        self.host.routing.divide(&lines, listed.destinations.len() + 1, cx);
        self.listed = Some(listed);
    }

    /// `@`, then each destination on a card with a stripe of its colour, then the new commits. The rows of
    /// `@` and the destinations show where hunks go and route nothing: the keys and the menus
    /// of a hunk route it.
    fn render_commits(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.host.row_state(cx);
        // A listing rewrites nothing, so its target is the working-copy commit as it stands.
        let keep = self.listed.as_ref().map(|listed| {
            let hunks = self.host.count(None, cx);
            let content = strings::absorb_keep(
                &listed.rewrite.target,
                listed.divergence,
                hunks,
                listed.working_copy,
            )
            .counting(hunks);
            let row = pick_list::row(KEEP_ID, &content, shown.state, cx);
            pick_list::choice(row, shown.chosen.is(None), cx).into_any_element()
        });
        let rows = self.destinations().iter().enumerate().map(|(d, destination)| {
            let target = d + 1;
            let colour = route_view::target_colour(target);
            let changes = self.host.count(Some(target), cx);
            let content = Row {
                chip: Some(route_view::chip_colour(target, shown.band_opacity)),
                ..strings::absorb_destination(destination, target, changes).counting(changes)
            };
            let row = pick_list::row(destination_id(d), &content, shown.state, cx);
            let chosen = shown.chosen.is(Some(target));
            pick_list::choice_in(row, chosen, colour, None, cx).into_any_element()
        });
        let rows: Vec<AnyElement> = rows.collect();
        let new = self.host.commit_rows(&shown, route_host::request_remove::<Self>, cx);
        // A commit that Save wrote under the source lists as a destination: one row for it.
        let listed = |commit: &ChangeInfo| {
            self.destinations().iter().any(|d| d.change.change_id == commit.change_id)
        };
        let saved = self.host.saved_rows(listed, cx);
        keep.into_iter().chain(rows).chain(new).chain(saved).collect()
    }

    /// The files and the panes, with the current hunk over the panes; or that there is no
    /// hunk.
    fn render_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy_or_unlisted = self.host.busy || self.listed.is_none();
        let add = self.host.commits.add_button(busy_or_unlisted, Self::add_commit, cx);
        let placement = self.host.placement_button(busy_or_unlisted, cx);
        let targets = self.destinations().len() + self.host.commits.count();
        let rows = self.render_commits(cx);
        let commits = self.host.commit_list(targets, vec![placement, add], rows);
        if self.hunks().is_empty() {
            let muted = cx.theme().muted_foreground;
            let empty = self
                .listed
                .is_some()
                .then(|| pick_list::note(EMPTY_ID, strings::absorb_empty(), muted));
            let files = div().p(pick_list::LIST_INSET).children(empty);
            return div()
                .flex()
                .flex_1()
                .h_full()
                .child(route_view::column(files, commits, cx))
                .child(self.host.changes_placeholder())
                .into_any_element();
        }
        let current = self.current(cx).map(|hunk| {
            let to = self.host.routing.targets(cx)[hunk]
                .and_then(|to| absorb_to(self.destinations(), to));
            let row = strings::absorb_hunk(&self.hunks()[hunk], to, &self.source_name());
            let reason = self.host.reason(hunk).map(|text| (REASON_ID, text));
            route_view::current_row(CURRENT_ID, &row, reason, cx).into_any_element()
        });
        self.host.changes_area(current, commits, Self::finish, cx).map_or_else(
            || self.host.changes_placeholder().into_any_element(),
            IntoElement::into_any_element,
        )
    }
}

impl RouteHost for AbsorbWindow {
    fn host(&self) -> &Host {
        &self.host
    }

    fn host_mut(&mut self) -> &mut Host {
        &mut self.host
    }

    /// List the hunks again, off the UI thread; the choices start over from the listing.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.host.busy {
            self.run((Vec::new(), Vec::new()), Vec::new(), false, None, cx);
        }
    }

    fn commits_changed(&mut self, cx: &mut Context<Self>) {
        self.name_targets(cx);
    }

    fn source_name(&self) -> SharedString {
        self.named().0
    }

    fn undone(&mut self, cx: &mut Context<Self>) {
        if let Some(from) = self.from_before_write.take() {
            self.start.from = Some(from);
        }
        self.refresh(cx);
    }

    /// Whether Done can end the work: with nothing left to write after a Save, or as a write.
    fn can_finish(&self, cx: &App) -> bool {
        !self.host.busy
            && self.listed.is_some()
            && (self.finishes_unwritten(cx) || self.can_apply(cx))
    }

    /// Done: write the choices and close, or close when a Save left nothing to write.
    fn finish(&mut self, cx: &mut Context<Self>) {
        if !self.host.busy && self.finishes_unwritten(cx) {
            self.host.close_requested(cx);
        } else {
            self.apply(true, cx);
        }
    }

    fn done_label() -> SharedString {
        strings::absorb_done()
    }
}

/// The panes' titles: `@-` and `@` with its change ID, or for a source that `--from` names,
/// its parents and itself by change ID.
fn pane_titles(listed: &Absorbed) -> [String; 2] {
    let id = |change: &ChangeInfo| change.id(IdKind::Change).to_owned();
    let parents = listed.parents.iter().map(id).collect::<Vec<_>>().join(", ");
    let parents =
        if listed.working_copy || parents.is_empty() { PARENTS_TITLE.to_owned() } else { parents };
    let source = id(&listed.rewrite.target);
    let source = if listed.working_copy { format!("{AT_TITLE} {source}") } else { source };
    [parents, source]
}

impl Render for AbsorbWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.host.prepare(window, cx);
        let summary =
            self.listed.is_some().then(|| strings::absorb_summary(self.hunks().len()).into());
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.host.busy || self.source_gone(),
            cx.listener(|this, _: &ClickEvent, window, cx| {
                route_host::request_refresh(this, window, cx);
            }),
        );
        let blocked = self.host.blocked(cx);
        let save = Host::save_button(
            (!self.can_apply(cx), blocked.clone().unwrap_or_else(strings::split_save)),
            |this, cx| this.apply(false, cx),
            cx,
        );
        let blocked = blocked.filter(|_| !self.finishes_unwritten(cx));
        let done = route_host::write_button(
            DONE_ID,
            strings::absorb_done(),
            (!self.can_finish(cx), blocked.clone()),
            |this, _, cx| this.finish(cx),
            cx,
        );
        let undo = self.host.undo_button((&self.start.cwd, &self.start.discovery), cx);
        let buttons = std::iter::once(refresh.into_any_element())
            .chain([undo, save, done])
            .collect::<Vec<_>>();
        let skipped = self.listed.as_ref().and_then(|l| route_host::skipped_footer(&l.skipped, cx));
        let result = self.listed.as_ref().map(|listed| {
            let numbers = (self.destinations().len() + 1, self.host.commits.count());
            let source = strings::absorb_source(listed);
            route_host::result_footer(self.host.placement, numbers, (&listed.parents, &source), cx)
        });
        let frame = Frame {
            title: strings::absorb_title(),
            summary_id: SUMMARY_ID,
            summary,
            buttons,
            note_id: NOTE_ID,
            blocked,
            changes: self.render_changes(cx),
        };
        self.host
            .frame(frame, route_host::request_close::<Self>, window, cx)
            .children(skipped)
            .children(result)
    }
}
