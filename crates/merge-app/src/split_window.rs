//! The split window (spec §7.5.6): a column at the left with the files of the source over the
//! source and the new commits, and the diff panes of the current file. The source is `@`, or
//! the commit `-r` names, which the window then names by its change ID wherever `@` would
//! show. At the start every change stays in the source, and there is one new commit.
//! Each change of the file has a mark in the panes' gutter and a dot in the file list, in the
//! colour of its commit, and the outline of the commit column marks the commit of the current
//! change. A click on a commit puts the caret in its description. A click on a dot or a mark
//! sends its change to the next commit, and from the last commit back to `@`. The menu of a
//! change in the `@` pane sends it to a commit or keeps it. From the keys: Next and Previous
//! Difference go to the next and previous change, across files. 1 to 9 send the current change
//! to that commit and go to the next change. 0 keeps it in `@`. With Shift, the digits route
//! every change of the current file. The menu of a file row does the same for that file.
//! The placement button puts the new commits under the source, in a chain, or beside it on its
//! parents. The footer shows the result. Done writes the choices as `split --apply
//! --listed-at` does, reports them and ends the run. Save writes them the same way, then lists
//! the changes that stay in the source again, with one empty new commit. A source that `-r`
//! names lists again by its change ID, which a write keeps. The commits it wrote show
//! under the new commits, with their change IDs, and take no more changes. Done and Save are
//! off while a commit takes no change or has no description. After a Save, with no change sent
//! to a commit, Done ends the run and writes nothing. Cancel or closing the window ends the
//! run with 0. A close or Refresh with choices asks first ([`route_host::request_close`]).
//! The files, the panes and the keys that route a change are in [`crate::route_view`].
//! In jj, Absorb lists the hunks of the source with the choices, at the operation of this
//! view's listing. Each change that the choices keep in the source then goes into the commit
//! that wrote its lines (spec §7.5.6). The absorb window takes the place of this view in the
//! window, with the listing, the new commits, their descriptions and the writes. When the
//! repository moved, this view stays with its choices.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, IntoElement, ParentElement as _,
    Render, SharedString, Window,
};
use merge_session::jj_native::{
    AbsorbRequest, Absorbed, HunkChoice, LineTo, Placement, Split, SplitChange, SplitRequest,
    SplitState, Undoable,
};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use merge_session::route_json::ReviewEvent;
use vcs::{ChangeInfo, IdKind, RepoKind};

use crate::absorb_window::{self, AbsorbStart, AbsorbWindow, Handed};
use crate::closing::problem_of;
use crate::diff_window::DiffWindow;
use crate::file_list::RouteMenu;
use crate::new_commits::{self, NewCommits};
use crate::pick_list;
use crate::route_host::{self, Frame, Host, HostParts, LISTED, PARENTS_TITLE, Reporter, RouteHost};
use crate::route_view::{self, RoutedChange, Source, Targets};
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{Finish, strings};

pub use crate::new_commits::{ADD_ID, description_id, remove_id, row_id as commit_id};
pub use crate::pick_list::COUNT_ID as HUNKS_ID;
pub use crate::route_host::{PLACEMENT_ID, RESULT_ID, SAVE_ID, SKIPPED_ID, UNDO_ID, saved_id};
pub use crate::route_view::{
    COMMIT_COLOURS, COMMITS_COUNT_ID, COMMITS_ID, ChangeChoice, PANES_NOTE_ID,
};

/// The element ids tests look up.
pub const SPLIT_ID: &str = "split-write";
pub const REFRESH_ID: &str = "split-refresh";
pub const KEEP_ID: &str = "split-keep";
pub const NOTE_ID: &str = "split-note";
pub const SUMMARY_ID: &str = "split-summary";
pub const CURRENT_ID: &str = "split-current";
pub const REASON_ID: &str = "split-reason";
pub const ABSORB_ID: &str = "split-absorb";

/// A split has one new commit or more.
const FEWEST_COMMITS: usize = 1;

/// What the split window opens with: the paths it lists, the settings of its panes, and the
/// user's jj config.
pub struct SplitStart {
    pub cwd: PathBuf,
    /// The revset of the commit to split; none for `@`.
    pub rev: Option<String>,
    pub paths: Vec<PathBuf>,
    /// The changes listed before the window opened, shown first; none to list them.
    pub listed: Option<Split>,
    /// The new commits and the placement of `split --review`; none for one new commit with
    /// an empty description. The choices of the proposal are in `listed`.
    pub proposal: Option<Proposal>,
    /// Report each write and Undo as a JSON line, as `--review --json` asks.
    pub json: bool,
    pub settings: WindowSettings,
    pub discovery: Discovery,
}

/// What `split --review` opens the window with, in addition to the choices of its listing.
pub struct Proposal {
    /// The description of each new commit, commit 1 first.
    pub commits: Vec<String>,
    pub placement: Placement,
    /// The reason for the choice of each `(change, text)`, change from 1.
    pub notes: Vec<(usize, String)>,
}

pub struct SplitWindow {
    start: SplitStart,
    host: Host,
    /// The last listing; none before the first lands.
    listed: Option<Split>,
    /// The window closes when the write in progress lands, as Split asks; Save keeps it.
    close_after_write: bool,
    /// The revset of the source before the last write, which Undo brings back.
    rev_before_write: Option<String>,
    /// The absorb view that took the place of this view; none before Absorb.
    absorb: Option<Entity<AbsorbWindow>>,
}

/// Open the split window on `start` and list the changes. `report` takes what Split did, for
/// the terminal, and `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: SplitStart,
    report: impl Fn(&str) + 'static,
    finish: Finish,
    cx: &mut App,
) -> Opening<SplitWindow> {
    let labels = new_commits::Labels {
        row: |_, commit, changes| strings::split_commit(commit, changes),
        description: strings::split_description,
        blocked: strings::split_blocked,
        remove_title: strings::split_remove_title,
    };
    let shared = HostParts {
        commits: NewCommits::new(FEWEST_COMMITS, labels),
        report: Reporter::new(Box::new(report), start.json),
        exit: tool_window::Close::new(finish),
        write: Undoable::Split,
    };
    let settings = start.settings.clone();
    route_host::open(
        &settings,
        strings::split_title(start.listed.as_ref()),
        shared,
        route_host::request_close::<SplitWindow>,
        move |host| SplitWindow {
            start,
            host,
            listed: None,
            close_after_write: true,
            rev_before_write: None,
            absorb: None,
        },
        |this, cx| {
            if let Some(Proposal { commits, placement, notes }) = this.start.proposal.take() {
                this.host.commits.preset(commits);
                this.host.placement = placement;
                this.host.set_notes(notes);
            }
            match this.start.listed.take() {
                Some(listed) => this.ran(Ok(listed), LISTED, cx),
                None => this.refresh(cx),
            }
        },
        cx,
    )
}

/// The names of `commits` new commits, and of the source, as `source` names it. A change
/// that stays shows jj's `@` with `at_mark`.
fn commit_names(commits: usize, source: SharedString, at_mark: bool) -> Targets {
    let stays_mark =
        if at_mark { route_view::STAYS_IN_WORKING_COPY } else { route_view::UNCHOSEN_MARK };
    Targets {
        menu: RouteMenu {
            send_to: (1..=commits).map(strings::split_send_to).collect::<Rc<[_]>>(),
            keep: strings::split_keep_in(&source),
        },
        stays_mark: stays_mark.into(),
        dot: Box::new({
            let source = source.clone();
            move |number, to| strings::split_dot(number, to, &source)
        }),
        count: Box::new(move |count, to| strings::split_count(count, to, &source)),
        rest: Box::new(strings::split_count_rest),
        new_from: route_view::FIRST_TARGET,
    }
}

impl SplitWindow {
    /// The changes listed, in path order then line order.
    #[must_use]
    pub fn changes(&self) -> &[SplitChange] {
        self.listed.as_ref().map_or(&[], |listed| &listed.changes)
    }

    /// Each change's commit, from 1; none where it stays in `@`.
    #[must_use]
    pub fn targets<'a>(&self, cx: &'a App) -> &'a [Option<usize>] {
        self.host.routing.targets(cx)
    }

    /// The change the keys route, from 0.
    #[must_use]
    pub fn current(&self, cx: &App) -> Option<usize> {
        self.host.routing.current(cx)
    }

    /// The diff view of the file the panes show, once it has loaded.
    #[must_use]
    pub fn shown_diff<'a>(&self, cx: &'a App) -> Option<&'a gpui_kit::Entity<DiffWindow>> {
        self.host.routing.shown_diff(cx)
    }

    /// The items of the menu of the current change.
    #[must_use]
    pub fn change_choices(&self, cx: &App) -> Vec<ChangeChoice> {
        self.host.routing.change_choices(cx)
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.host.note()
    }

    /// Why Split is off, as its tooltip tells, while a commit holds it back.
    #[must_use]
    pub fn split_blocked(&self, cx: &App) -> Option<SharedString> {
        self.host.blocked(cx)
    }

    /// The focus of the files and the panes, where the keys route the current change.
    #[must_use]
    pub fn changes_focus_handle(&self) -> FocusHandle {
        self.host.changes_focus.clone()
    }

    /// The absorb view that took the place of this view after Absorb.
    #[must_use]
    pub fn absorb_view(&self) -> Option<Entity<AbsorbWindow>> {
        self.absorb.clone()
    }

    /// List the hunks of the source for absorb with the choices, off the UI thread, checked
    /// against the operation of this view's listing. Then [`Self::absorb_listed`]. In jj only,
    /// with a listing and no job.
    fn absorb(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(listed) = self.listed.as_ref().filter(|listed| listed.repo == RepoKind::Jj) else {
            return;
        };
        if self.host.busy || self.absorb.is_some() {
            return;
        }
        let listing = listed.listing.clone();
        let (to, lines) = self.host.routing.choices(cx);
        let choices = absorb_choices(&to, &lines);
        let commits = self.host.commits.typed(cx);
        self.host.start_read(cx);
        let SplitStart { cwd, rev, paths, discovery, .. } = &self.start;
        let (cwd, rev, paths, discovery) =
            (cwd.clone(), rev.clone(), paths.clone(), discovery.clone());
        let placement = self.host.placement;
        let Some(listing) = self.host.finish().read_repository(cx, move || {
            let request = AbsorbRequest {
                from: rev.as_deref(),
                choices: &choices,
                commits: &commits,
                lines: &lines,
                placement,
                listed_at: Some(&listing),
                ..AbsorbRequest::default()
            };
            merge_session::jj_native::absorb(&cwd, &paths, &request, &discovery)
        }) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let listing = listing.await;
            crate::ignore_closed_view(
                this.update_in(cx, |this, window, cx| this.absorb_listed(listing, window, cx)),
            );
        })
        .detach();
        cx.notify();
    }

    /// Hand the new commits, their descriptions, the writes and `listing` to the absorb
    /// window, which takes the place of this view in `window`. On an error this view stays,
    /// with its choices, and shows the error. While the close question waits, this view also
    /// stays: the answer is for it, and a second Absorb lists again.
    fn absorb_listed(
        &mut self,
        listing: Result<Absorbed, ResolveError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.host.end_read(cx);
        if self.host.end_if_closing(cx) {
            return;
        }
        let listed = match listing {
            Ok(_) if self.host.asking() => return cx.notify(),
            Ok(listed) => listed,
            Err(error) => {
                self.host.set_note(Note::failed(&error));
                return cx.notify();
            }
        };
        let handed = Handed {
            commits: self.host.commits.typed(cx),
            placement: self.host.placement,
            from_before_write: self.rev_before_write.take(),
        };
        let start = AbsorbStart {
            json: self.start.json,
            notes: Vec::new(),
            cwd: self.start.cwd.clone(),
            paths: self.start.paths.clone(),
            into: None,
            from: self.start.rev.clone(),
            listed: Some(listed),
            handed: Some(handed),
            settings: self.start.settings.clone(),
            discovery: self.start.discovery.clone(),
        };
        let ending = self.host.hand_over();
        self.absorb = Some(absorb_window::take_window(start, ending, window, cx));
    }

    /// Whether Split has what it writes: each commit takes a change and has a description,
    /// and no listing or write runs.
    fn can_split(&self, cx: &App) -> bool {
        !self.host.busy && self.listed.is_some() && self.host.blocked(cx).is_none()
    }

    /// Whether Done closes without a write: Save wrote commits, no change or line of a change
    /// goes to a commit now, and no new commit is added or described.
    fn finishes_unwritten(&self, cx: &App) -> bool {
        self.host.has_saved()
            && !self.host.commits.changed(cx)
            && (1..=self.host.commits.count()).all(|commit| self.host.count(Some(commit), cx) == 0)
    }

    /// Write the choices, checked against the listing's operation, off the UI thread. The
    /// window closes once they are written when `close` holds, and lists `@` again otherwise.
    fn split(&mut self, close: bool, cx: &mut Context<Self>) {
        if close && !self.host.busy && self.finishes_unwritten(cx) {
            self.host.close_requested(cx);
            return;
        }
        let Some(listed) = &self.listed else {
            return;
        };
        if !self.can_split(cx) {
            return;
        }
        let listing = listed.listing.clone();
        let choices = self.host.routing.choices(cx);
        let commits = self.host.commits.typed(cx);
        self.close_after_write = close;
        self.run(commits, choices, true, Some(listing), cx);
    }

    /// `split` with `commits` and the choices of changes and of lines, writing when `apply`
    /// holds, then [`Self::ran`].
    fn run(
        &mut self,
        commits: Vec<String>,
        (to, lines): (Vec<(usize, usize)>, Vec<LineTo>),
        apply: bool,
        listed_at: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.host.busy = true;
        self.host.clear_notes();
        let SplitStart { cwd, rev, paths, discovery, .. } = &self.start;
        let (cwd, rev, paths, discovery) =
            (cwd.clone(), rev.clone(), paths.clone(), discovery.clone());
        let placement = self.host.placement;
        let run = move || {
            let request = SplitRequest {
                rev: rev.as_deref(),
                paths: &[],
                commits: &commits,
                to: &to,
                lines: &lines,
                placement,
                apply,
                listed_at: listed_at.as_deref(),
            };
            merge_session::jj_native::split(&cwd, &paths, &request, &discovery)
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

    fn ran(&mut self, ran: Result<Split, ResolveError>, written: bool, cx: &mut Context<Self>) {
        self.host.busy = false;
        if written && ran.is_err() {
            self.host.stay_after_failure();
        }
        let written = written.then(|| ran.as_ref().ok()).flatten().map(|split| {
            let moved = split
                .changes
                .iter()
                .filter(|change| change.to.is_some() || !change.lines.is_empty())
                .count();
            strings::split_note(moved, split.commits.len(), split.state == SplitState::Stale)
        });
        if let (Some(note), Ok(split)) = (&written, &ran) {
            self.host
                .report
                .tell(note, &ReviewEvent::SplitWrite { split, placement: self.host.placement });
        }
        if self.host.end_if_closing(cx) {
            if let Err(error) = &ran {
                tracing::warn!(%error, "the listing failed as the window closed");
            }
            return;
        }
        match (ran, written) {
            (Ok(_), Some(_)) if self.close_after_write => {
                self.host.close_requested(cx);
                return;
            }
            (Ok(split), Some(note)) => {
                // git keeps no operation log to undo from (spec §1.2).
                self.host
                    .set_applied((split.repo == RepoKind::Jj).then(|| split.operation.clone()));
                self.keep_saved(&split, cx);
                self.host.set_note(Note::Outcome(note.into()));
                self.rev_before_write = match split.relist {
                    Some(relist) if self.start.rev.is_some() => self.start.rev.replace(relist),
                    _ => None,
                };
                self.refresh(cx);
            }
            (Ok(listed), None) => self.listed(listed, cx),
            (Err(error), _) => self.host.set_note(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Keep the commits `split` wrote, for their rows, and start again from one empty commit.
    fn keep_saved(&mut self, split: &Split, cx: &mut Context<Self>) {
        let changes = |commit| {
            let takes = |change: &&SplitChange| {
                change.to == Some(commit) || change.lines.iter().any(|line| line.commit == commit)
            };
            split.changes.iter().filter(takes).count()
        };
        let written = split.commits.iter().enumerate();
        self.host.keep_saved(written.map(|(ix, commit)| (commit.clone(), changes(ix + 1))));
        self.host.commits.reset();
        self.name_commits(cx);
    }

    /// Show `listed`: each change in the commit that the listing gives, on the first change.
    /// Only a listing with choices, such as that of `--review`, sends a change to a commit.
    /// A source that `-r`
    /// names lists again by its change ID, or by its commit ID while the change is divergent.
    /// A move of `@` thus keeps the window on it.
    fn listed(&mut self, listed: Split, cx: &mut Context<Self>) {
        self.host.set_children(listed.has_children, strings::split_source(&listed));
        if self.start.rev.is_some()
            && let Some(relist) = &listed.relist
        {
            self.start.rev = Some(relist.clone());
        }
        let changes = listed
            .changes
            .iter()
            .map(|change| {
                let (left, right) = (change.left.as_ref(), change.right.as_ref());
                RoutedChange::new(&change.path, change.kind, left, right)
            })
            .collect();
        let source = Source {
            cwd: self.start.cwd.clone(),
            discovery: self.start.discovery.clone(),
            at: listed.source_id.clone(),
            titles: pane_titles(&listed),
            settings: self.start.settings.clone(),
            finish: self.host.finish().clone(),
        };
        let commits = &self.host.commits;
        let targets =
            listed.changes.iter().map(|change| change.to.map(|k| commits.target(k))).collect();
        let names = self.names(&listed);
        let band_opacity = self.host.band_opacity;
        self.host.routing.show(source, changes, targets, names, band_opacity, cx);
        let lines: Vec<LineTo> =
            listed.changes.iter().flat_map(|change| change.lines.iter().cloned()).collect();
        self.host.routing.divide(&lines, self.host.commits.target(1), cx);
        self.listed = Some(listed);
    }

    /// The names of the new commits and of the source of `listed`.
    fn names(&self, listed: &Split) -> Targets {
        let stays_mark = listed.working_copy && listed.repo == RepoKind::Jj;
        commit_names(self.host.commits.count(), strings::split_source(listed), stays_mark)
    }

    /// Give the routing the names of the new commits, after their number changed.
    fn name_commits(&self, cx: &mut App) {
        if let Some(listed) = &self.listed {
            self.host.routing.set_names(self.names(listed), cx);
        }
    }

    fn add_commit(&mut self, cx: &mut Context<Self>) {
        if self.host.commits.add() {
            // The marks change from the commit mark to numbers.
            self.name_commits(cx);
            cx.notify();
        }
    }

    /// The source, then the new commits, then the commits Save wrote.
    fn render_commits(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.host.row_state(cx);
        let keep = self.listed.as_ref().map(|listed| {
            let changes = self.host.count(None, cx);
            let content = strings::split_keep(listed, changes).counting(changes);
            let row = pick_list::row(KEEP_ID, &content, shown.state, cx);
            pick_list::choice(row, shown.chosen.is(None), cx).into_any_element()
        });
        let commits = self.host.commit_rows(&shown, route_host::request_remove::<Self>, cx);
        let saved = self.host.saved_rows(|_| false, cx);
        keep.into_iter().chain(commits).chain(saved).collect()
    }

    /// The files and the panes, with the current change over the panes.
    fn render_changes(&self, buttons: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let current = self.current(cx).map(|change| {
            let to = self.targets(cx)[change];
            let row = strings::split_change(&self.changes()[change], to, &self.source_name());
            let reason = self.host.reason(change).map(|text| (REASON_ID, text));
            route_view::current_row(CURRENT_ID, &row, reason, cx).into_any_element()
        });
        let rows = self.render_commits(cx);
        let commits = self.host.commit_list(self.host.commits.count(), buttons, rows);
        self.host.changes_area(current, commits, Self::finish, cx).map_or_else(
            || self.host.changes_placeholder().into_any_element(),
            IntoElement::into_any_element,
        )
    }
}

impl RouteHost for SplitWindow {
    fn host(&self) -> &Host {
        &self.host
    }

    fn host_mut(&mut self) -> &mut Host {
        &mut self.host
    }

    /// List the changes again, off the UI thread; every change starts in `@` again.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.host.busy {
            self.run(Vec::new(), (Vec::new(), Vec::new()), false, None, cx);
        }
    }

    fn commits_changed(&mut self, cx: &mut Context<Self>) {
        self.name_commits(cx);
    }

    fn source_name(&self) -> SharedString {
        self.listed
            .as_ref()
            .map_or_else(|| route_view::STAYS_IN_WORKING_COPY.into(), strings::split_source)
    }

    fn undone(&mut self, cx: &mut Context<Self>) {
        if let Some(rev) = self.rev_before_write.take() {
            self.start.rev = Some(rev);
        }
        self.refresh(cx);
    }

    /// Whether Done can end the work: with nothing left to write after a Save, or as Split.
    fn can_finish(&self, cx: &App) -> bool {
        !self.host.busy
            && self.listed.is_some()
            && (self.finishes_unwritten(cx) || self.can_split(cx))
    }

    /// Done: write the choices and close.
    fn finish(&mut self, cx: &mut Context<Self>) {
        self.split(true, cx);
    }

    fn done_label() -> SharedString {
        strings::split_write()
    }
}

/// The panes' titles: the change IDs of the parents, and the source's change ID, after `@`
/// when the source is the working-copy commit. In git, the commit ID of `HEAD` and the
/// working copy.
fn pane_titles(listed: &Split) -> [String; 2] {
    let id = |change: &ChangeInfo| change.id(IdKind::Change).to_owned();
    let parents = listed.parents.iter().map(id).collect::<Vec<_>>().join(", ");
    let parents = if parents.is_empty() { PARENTS_TITLE.to_owned() } else { parents };
    if listed.repo == RepoKind::Git {
        return [parents, strings::split_source(listed).to_string()];
    }
    let source = id(&listed.source);
    let source = if listed.working_copy {
        format!("{} {source}", route_view::STAYS_IN_WORKING_COPY)
    } else {
        source
    };
    [parents, source]
}

/// The absorb choices of the split choices `to` and `lines`: each change sent whole goes into
/// its new commit, and each divided hunk stays, so that its lines that go to no new commit
/// stay. A split and an absorb of one source at one operation number the changes the same.
fn absorb_choices(to: &[(usize, usize)], lines: &[LineTo]) -> Vec<HunkChoice> {
    let mut kept: Vec<usize> = lines
        .iter()
        .map(|line| line.change)
        .filter(|change| !to.iter().any(|(sent, _)| sent == change))
        .collect();
    kept.sort_unstable();
    kept.dedup();
    let new = to.iter().map(|&(hunk, commit)| HunkChoice::New { hunk, commit });
    new.chain(kept.into_iter().map(HunkChoice::Keep)).collect()
}

impl Render for SplitWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.host.prepare(window, cx);
        let busy = self.host.busy;
        let summary =
            self.listed.is_some().then(|| strings::split_summary(self.changes().len()).into());
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            busy,
            cx.listener(|this, _: &ClickEvent, window, cx| {
                route_host::request_refresh(this, window, cx);
            }),
        );
        // git has no data to put the new commits beside one another (spec §1.2).
        let in_git = self.listed.as_ref().is_some_and(|listed| listed.repo == RepoKind::Git);
        let placement = self.host.placement_button(false, cx);
        let add = self.host.commits.add_button(busy, Self::add_commit, cx);
        let blocked = self.host.blocked(cx);
        let save = Host::save_button(
            (!self.can_split(cx), blocked.clone().unwrap_or_else(strings::split_save)),
            |this, cx| this.split(false, cx),
            cx,
        );
        // git keeps no operation log to undo from (spec §1.2).
        let undo =
            (!in_git).then(|| self.host.undo_button((&self.start.cwd, &self.start.discovery), cx));
        let blocked = blocked.filter(|_| !self.finishes_unwritten(cx));
        let split = route_host::write_button(
            SPLIT_ID,
            strings::split_write(),
            (!self.can_finish(cx), blocked.clone()),
            |this, _, cx| this.finish(cx),
            cx,
        );
        // git rewrites no earlier commit, so absorb is for jj (spec §1.2).
        let absorb = (!in_git).then(|| {
            tool_window::button(
                ABSORB_ID,
                strings::absorb_title(),
                busy || self.listed.is_none(),
                cx,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.absorb(window, cx)))
            .into_any_element()
        });
        let buttons = std::iter::once(refresh.into_any_element())
            .chain(absorb)
            .chain(undo)
            .chain([save, split])
            .collect();
        // The buttons that add or place the new commits stand over them.
        let commit_buttons = (!in_git).then_some(placement).into_iter().chain([add]).collect();
        let skipped = self.listed.as_ref().and_then(|l| route_host::skipped_footer(&l.skipped, cx));
        let result = self.listed.as_ref().map(|listed| {
            let source = strings::split_source(listed);
            let numbers = (route_view::FIRST_TARGET, self.host.commits.count());
            route_host::result_footer(self.host.placement, numbers, (&listed.parents, &source), cx)
        });
        let frame = Frame {
            title: strings::split_title(self.listed.as_ref()),
            summary_id: SUMMARY_ID,
            summary,
            buttons,
            note_id: NOTE_ID,
            blocked,
            changes: self.render_changes(commit_buttons, cx),
        };
        self.host
            .frame(frame, route_host::request_close::<Self>, window, cx)
            .children(skipped)
            .children(result)
    }
}
