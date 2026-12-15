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
//! run with 0.
//! The files, the panes and the keys that route a change are in [`crate::route_view`].

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, Styled as _, Subscription, Window, div, px,
};
use merge_session::jj_native::{LineTo, Placement, Split, SplitChange, SplitRequest, SplitState};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use vcs::{ChangeInfo, IdKind, RepoKind};

use crate::decorations::Fit;
use crate::diff_window::DiffWindow;
use crate::file_list::RouteMenu;
use crate::pick_list::{self, State};
use crate::route_view::{self, RouteView, Routed, RoutedChange, Source, Targets, WriteChoices};
use crate::strings::SplitBlock;
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, strings, tooltip};

pub use crate::route_view::{
    COMMIT_COLOURS, COMMITS_COUNT_ID, COMMITS_ID, ChangeChoice, PANES_NOTE_ID,
};

/// The element ids tests look up.
pub const SPLIT_ID: &str = "split-write";
pub const ADD_ID: &str = "split-add";
pub const SAVE_ID: &str = "split-save";
pub const PLACEMENT_ID: &str = "split-placement";
pub const REFRESH_ID: &str = "split-refresh";
pub const KEEP_ID: &str = "split-keep";
pub const NOTE_ID: &str = "split-note";
pub const SUMMARY_ID: &str = "split-summary";
pub const RESULT_ID: &str = "split-result";
pub const REMOVE_ID: &str = "split-remove";
pub const CURRENT_ID: &str = "split-current";

/// The id of the row of the commit that Save wrote `index`th, counted from 0, newest first.
#[must_use]
pub fn saved_id(index: usize) -> ElementId {
    ElementId::NamedInteger("split-saved".into(), index as u64)
}

/// The icon of Save.
pub(crate) const SAVE_ICON: IconName = IconName::Save;

/// The id of the row of new commit `commit`, counted from 1 as the command line counts it.
#[must_use]
pub fn commit_id(commit: usize) -> ElementId {
    ElementId::Name(format!("split-commit-{commit}").into())
}

/// The id of the description field of new commit `commit`, counted from 1.
#[must_use]
pub fn description_id(commit: usize) -> ElementId {
    ElementId::Name(format!("split-description-{commit}").into())
}

/// The window's size: the file list, two panes of the diff window and the commits.
const WINDOW_WIDTH: Pixels = px(1280.);
const WINDOW_HEIGHT: Pixels = px(800.);
/// The most new commits: one for each digit key.
const MOST_COMMITS: usize = route_view::KEYED_TARGETS;
/// The title of the left pane when the source has no parent to name: the parents of `@`.
const PARENTS_TITLE: &str = "@-";

/// A listing handed to the window is a listing, not a write.
const LISTED: bool = false;

/// What the split window opens with: the paths it lists, the settings of its panes, and the
/// user's jj config.
pub struct SplitStart {
    pub cwd: PathBuf,
    /// The revset of the commit to split; none for `@`.
    pub rev: Option<String>,
    pub paths: Vec<PathBuf>,
    /// The changes listed before the window opened, shown first; none to list them.
    pub listed: Option<Split>,
    pub settings: WindowSettings,
    pub discovery: Discovery,
}

pub struct SplitWindow {
    start: SplitStart,
    /// Takes what Split did.
    report: Box<dyn Fn(&str)>,
    close: tool_window::Close,
    fit: Fit,
    /// The last listing; none before the first lands.
    listed: Option<Split>,
    /// The files and panes of the listing, and where each change goes.
    routing: Option<(Entity<RouteView>, Subscription)>,
    /// The description field of each new commit, commit 1 first. A render adds the field of a
    /// new commit, because a field needs the window.
    descriptions: Vec<Entity<InputState>>,
    /// The number of new commits.
    commits: usize,
    /// The commits Save wrote, newest first, each with the number of its changes.
    saved: Vec<(ChangeInfo, usize)>,
    /// The window closes when the write in progress lands, as Split asks; Save keeps it.
    close_after_write: bool,
    placement: Placement,
    /// The list is loading, or Split is writing.
    busy: bool,
    note: Option<Note>,
    changes_focus: FocusHandle,
    commits_focus: FocusHandle,
    commits_scroll: ScrollHandle,
}

/// Open the split window on `start` and list the changes. `report` takes what Split did, for
/// the terminal, and `exit` ends the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: SplitStart,
    report: impl Fn(&str) + 'static,
    exit: impl Fn(ExitCode, &mut App) + 'static,
    cx: &mut App,
) -> Opening<SplitWindow> {
    let title = strings::split_title(start.listed.as_ref());
    let opening = tool_window::open(
        start.settings.theme,
        start.settings.colours,
        gpui_kit::size(WINDOW_WIDTH, WINDOW_HEIGHT),
        Some(title),
        SplitWindow::close_requested,
        cx,
        move |changes_focus, cx| SplitWindow {
            start,
            report: Box::new(report),
            close: tool_window::Close::new(exit),
            fit: Fit::default(),
            listed: None,
            routing: None,
            descriptions: Vec::new(),
            commits: 1,
            saved: Vec::new(),
            close_after_write: true,
            placement: Placement::default(),
            busy: false,
            note: None,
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
        dot: Box::new(move |number, to| strings::split_dot(number, to, &source)),
        new_from: route_view::FIRST_TARGET,
    }
}

impl SplitWindow {
    /// The changes listed, in path order then line order.
    #[must_use]
    pub fn changes(&self) -> &[SplitChange] {
        self.listed.as_ref().map_or(&[], |listed| &listed.changes)
    }

    fn routing(&self) -> Option<&Entity<RouteView>> {
        self.routing.as_ref().map(|(view, _)| view)
    }

    /// Each change's commit, from 1; none where it stays in `@`.
    #[must_use]
    pub fn targets<'a>(&self, cx: &'a App) -> &'a [Option<usize>] {
        self.routing().map_or(&[], |view| view.read(cx).targets())
    }

    /// The change the keys route, from 0.
    #[must_use]
    pub fn current(&self, cx: &App) -> Option<usize> {
        self.routing().and_then(|view| view.read(cx).current())
    }

    /// The diff view of the file the panes show, once it has loaded.
    #[must_use]
    pub fn shown_diff<'a>(&self, cx: &'a App) -> Option<&'a Entity<DiffWindow>> {
        self.routing().and_then(|view| view.read(cx).shown_diff())
    }

    /// The items of the menu of the current change.
    #[must_use]
    pub fn change_choices(&self, cx: &App) -> Vec<ChangeChoice> {
        self.routing().map_or_default(|view| view.read(cx).change_choices())
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// List the changes again, off the UI thread; every change starts in `@` again.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.busy {
            self.run(Vec::new(), (Vec::new(), Vec::new()), false, None, cx);
        }
    }

    /// The descriptions typed, commit 1 first, without the space at their ends.
    fn typed(&self, cx: &App) -> Vec<String> {
        self.descriptions.iter().map(|field| field.read(cx).value().trim().to_owned()).collect()
    }

    /// The number of changes that go into `commit`, or stay in `@` for none.
    fn count(&self, commit: Option<usize>, cx: &App) -> usize {
        self.routing().map_or(0, |view| view.read(cx).count(commit))
    }

    /// Whether Split has what it writes: each commit takes a change and has a description,
    /// and no listing or write runs.
    fn can_split(&self, cx: &App) -> bool {
        !self.busy && self.listed.is_some() && self.blocker(cx).is_none()
    }

    /// Whether Done closes without a write: Save wrote commits, and no change or line of a
    /// change goes to a commit now.
    fn finishes_unwritten(&self, cx: &App) -> bool {
        !self.saved.is_empty() && (1..=self.commits).all(|commit| self.count(Some(commit), cx) == 0)
    }

    /// Whether Done can end the work: with nothing left to write after a Save, or as Split.
    fn can_finish(&self, cx: &App) -> bool {
        !self.busy && self.listed.is_some() && (self.finishes_unwritten(cx) || self.can_split(cx))
    }

    /// The first commit that has no change or no description, and what it lacks.
    fn blocker(&self, cx: &App) -> Option<(usize, SplitBlock)> {
        let typed = self.typed(cx);
        (1..=self.commits).find_map(|commit| {
            if self.count(Some(commit), cx) == 0 {
                Some((commit, SplitBlock::NoChange))
            } else if typed.get(commit - 1).is_none_or(String::is_empty) {
                Some((commit, SplitBlock::NoDescription))
            } else {
                None
            }
        })
    }

    /// Why Split is off, as its tooltip tells, while a commit holds it back.
    #[must_use]
    pub fn split_blocked(&self, cx: &App) -> Option<SharedString> {
        self.blocker(cx).map(|(commit, reason)| strings::split_blocked(commit, reason))
    }

    /// The focus of the files and the panes, where the keys route the current change.
    #[must_use]
    pub fn changes_focus_handle(&self) -> FocusHandle {
        self.changes_focus.clone()
    }

    /// Write the choices, checked against the listing's operation, off the UI thread. The
    /// window closes once they are written when `close` holds, and lists `@` again otherwise.
    fn split(&mut self, close: bool, cx: &mut Context<Self>) {
        if close && !self.busy && self.finishes_unwritten(cx) {
            self.close_requested(cx);
            return;
        }
        let Some(listed) = &self.listed else {
            return;
        };
        if !self.can_split(cx) {
            return;
        }
        let operation = listed.operation.clone();
        let (to, lines) = self.routing().map_or_default(|view| view.read(cx).choices());
        let commits = self.typed(cx);
        self.close_after_write = close;
        self.run(commits, (to, lines), true, Some(operation), cx);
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
        self.busy = true;
        let SplitStart { cwd, rev, paths, discovery, .. } = &self.start;
        let (cwd, rev, paths, discovery) =
            (cwd.clone(), rev.clone(), paths.clone(), discovery.clone());
        let placement = self.placement;
        let ran = cx.background_spawn(async move {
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
        });
        tool_window::receive(ran, move |this, ran, cx| this.ran(ran, apply, cx), cx);
        cx.notify();
    }

    fn ran(&mut self, ran: Result<Split, ResolveError>, written: bool, cx: &mut Context<Self>) {
        self.busy = false;
        let written = written.then(|| ran.as_ref().ok()).flatten().map(|split| {
            let moved = split
                .changes
                .iter()
                .filter(|change| change.to.is_some() || !change.lines.is_empty())
                .count();
            strings::split_note(moved, split.commits.len(), split.state == SplitState::Stale)
        });
        if let Some(note) = &written {
            (self.report)(note);
        }
        if self.close.finish_if_ready(self.busy, ExitCode::Resolved, cx) {
            if let Err(error) = &ran {
                tracing::warn!(%error, "split failed as the window closed; the run ends anyway");
            }
            return;
        }
        match (ran, written) {
            (Ok(_), Some(_)) if self.close_after_write => {
                self.close_requested(cx);
                return;
            }
            (Ok(split), Some(note)) => {
                self.keep_saved(&split, cx);
                self.note = Some(Note::Outcome(note.into()));
                self.refresh(cx);
            }
            (Ok(listed), None) => self.listed(listed, cx),
            (Err(error), _) => self.note = Some(Note::failed(&error)),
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
        // Commit 1 is the oldest; the rows go newest first.
        let written = split.commits.iter().enumerate().rev();
        let written: Vec<_> =
            written.map(|(ix, commit)| (commit.clone(), changes(ix + 1))).collect();
        self.saved.splice(0..0, written);
        self.commits = 1;
        self.descriptions.clear();
        self.name_commits(cx);
    }

    /// Show `listed`: every change in the source, on the first change. A source that `-r`
    /// names lists again by its change ID, so a write that rewrites it, or a move of `@`,
    /// keeps the window on it.
    fn listed(&mut self, listed: Split, cx: &mut Context<Self>) {
        if listed.has_children {
            self.placement = Placement::UnderWorkingCopy;
        }
        if self.start.rev.is_some() {
            self.start.rev = Some(listed.source.id(IdKind::Change).to_owned());
        }
        let changes = listed
            .changes
            .iter()
            .map(|change| RoutedChange {
                path: change.path.clone(),
                kind: change.kind,
                lines: change.left.clone().zip(change.right.clone()).map(|(l, r)| [l, r]),
            })
            .collect();
        let source = Source {
            cwd: self.start.cwd.clone(),
            discovery: self.start.discovery.clone(),
            at: listed.source_id.clone(),
            titles: pane_titles(&listed),
            settings: self.start.settings.clone(),
        };
        let targets = vec![None; listed.changes.len()];
        let names = self.names(&listed);
        let view = cx.new(|cx| RouteView::new(source, changes, targets, names, cx));
        let subscription = cx.subscribe(&view, |_, _, _: &Routed, cx| cx.notify());
        self.routing = Some((view, subscription));
        self.listed = Some(listed);
    }

    /// The names of the new commits and of the source of `listed`.
    fn names(&self, listed: &Split) -> Targets {
        let stays_mark = listed.working_copy && listed.repo == RepoKind::Jj;
        commit_names(self.commits, strings::split_source(listed), stays_mark)
    }

    /// Give the routing the names of the new commits, after their number changed.
    fn name_commits(&self, cx: &mut Context<Self>) {
        if let (Some(view), Some(listed)) = (self.routing(), &self.listed) {
            let names = self.names(listed);
            view.update(cx, |view, cx| view.set_names(names, cx));
        }
    }

    fn add_commit(&mut self, cx: &mut Context<Self>) {
        if self.commits < MOST_COMMITS {
            self.commits += 1;
            // The marks change from the commit mark to numbers.
            self.name_commits(cx);
            cx.notify();
        }
    }

    /// Remove the last commit while it takes no change.
    fn remove_commit(&mut self, cx: &mut Context<Self>) {
        if self.commits > 1 && self.count(Some(self.commits), cx) == 0 {
            self.commits -= 1;
            self.descriptions.truncate(self.commits);
            self.name_commits(cx);
            cx.notify();
        }
    }

    fn toggle_placement(&mut self, cx: &mut Context<Self>) {
        self.placement = match self.placement {
            Placement::UnderWorkingCopy => Placement::Parallel,
            Placement::Parallel => Placement::UnderWorkingCopy,
        };
        cx.notify();
    }

    /// Whether the window may close. Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(None, self.busy, ExitCode::Resolved, cx)
    }

    /// Give each new commit its description field, and load the panes of the shown file.
    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.descriptions.len() < self.commits {
            let number = self.descriptions.len() + 1;
            let field = cx.new(|cx| {
                InputState::new(window, cx).placeholder(strings::split_description(number))
            });
            cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            self.descriptions.push(field);
        }
        if let Some(view) = self.routing().cloned() {
            view.update(cx, |view, cx| view.prepare(window, cx));
        }
    }

    /// The button on the last commit that removes it, while it takes no change.
    fn remove_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        (self.commits > 1 && self.count(Some(self.commits), cx) == 0).then(|| {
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

    fn render_commits(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let current = self.current(cx);
        let state = State { disabled: current.is_none(), ..State::default() };
        let current = current.and_then(|change| self.targets(cx).get(change).copied());
        let keep = self.listed.as_ref().map(|listed| {
            let row = pick_list::row(
                KEEP_ID,
                &strings::split_keep(listed, self.count(None, cx)),
                state,
                cx,
            );
            pick_list::choice(row, current == Some(None), cx).into_any_element()
        });
        let commits = self.descriptions.iter().take(self.commits).enumerate().map(|(ix, field)| {
            let commit = ix + 1;
            let content = strings::split_commit(commit, self.count(Some(commit), cx));
            let button = (commit == self.commits).then(|| self.remove_button(cx)).flatten();
            let colour = route_view::target_colour(commit);
            let row = pick_list::row_with(commit_id(commit), &content, state, button, cx);
            let chosen = current == Some(Some(commit));
            let field = (field, description_id(commit), strings::split_description(commit));
            let opacity = self.start.settings.colours.band_opacity.get(cx.theme().is_dark());
            route_view::commit_with_field(row, chosen, colour, field, opacity, cx)
        });
        let saved = self.saved.iter().enumerate().map(|(ix, (commit, changes))| {
            let row = strings::split_saved(commit, *changes);
            let state = State { disabled: true, ..State::default() };
            pick_list::row(saved_id(ix), &row, state, cx).into_any_element()
        });
        keep.into_iter().chain(commits).chain(saved).collect()
    }

    /// The files and the panes, with the current change over the panes.
    fn render_changes(
        &self,
        buttons: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = self.routing()?;
        let current = self.current(cx).map(|change| {
            let row = strings::split_change(&self.changes()[change], self.targets(cx)[change]);
            route_view::current_row(CURRENT_ID, &row, cx).into_any_element()
        });
        let commits = route_view::Commits {
            targets: self.commits,
            buttons,
            focus: &self.commits_focus,
            scroll: &self.commits_scroll,
            rows: self.render_commits(cx),
        };
        let area = route_view::changes_area(view, &self.changes_focus, current, commits, cx)
            .on_action(cx.listener(|this, _: &WriteChoices, _, cx| this.split(true, cx)));
        Some(area.into_any_element())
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

impl Render for SplitWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare(window, cx);
        let summary =
            self.listed.is_some().then(|| strings::split_summary(self.changes().len()).into());
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.busy,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let has_children = self.listed.as_ref().is_some_and(|listed| listed.has_children);
        // git has no data to put the new commits beside one another (spec §1.2).
        let in_git = self.listed.as_ref().is_some_and(|listed| listed.repo == RepoKind::Git);
        let placement = tool_window::button(
            PLACEMENT_ID,
            strings::split_placement(self.placement),
            self.busy || has_children,
            cx,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_placement(cx)));
        let add_label = strings::split_add();
        let add = Button::new(ADD_ID)
            .ghost()
            .small()
            .icon(IconName::Plus)
            .accessibility_label(add_label.clone())
            .disabled(self.busy || self.commits == MOST_COMMITS)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_commit(cx)));
        let add = tooltip::wrap(ADD_ID, add, tooltip::build(add_label));
        let blocked = self.split_blocked(cx);
        let save_label = strings::split_save();
        let save = Button::new(SAVE_ID)
            .ghost()
            .small()
            .icon(SAVE_ICON)
            .accessibility_label(save_label.clone())
            .disabled(!self.can_split(cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.split(false, cx)));
        let save_tip = blocked.clone().unwrap_or(save_label);
        let save = tooltip::wrap(SAVE_ID, save, tooltip::build(save_tip));
        let split =
            tool_window::write_button(SPLIT_ID, strings::split_write(), !self.can_finish(cx), cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.split(true, cx)));
        let blocked = blocked.filter(|_| !self.finishes_unwritten(cx));
        let note = tool_window::note_or_blocked(self.note.as_ref(), blocked.clone());
        let split = match blocked {
            Some(reason) => {
                tooltip::wrap(SPLIT_ID, split, tooltip::build(reason)).into_any_element()
            }
            None => split.into_any_element(),
        };
        let buttons = vec![refresh.into_any_element(), save.into_any_element(), split];
        // The buttons that add or place the new commits stand over them.
        let commit_buttons = (!in_git)
            .then(|| placement.into_any_element())
            .into_iter()
            .chain([add.into_any_element()])
            .collect();
        let result = self.listed.as_ref().map(|listed| {
            let source = strings::split_source(listed);
            let text =
                strings::split_result(self.placement, self.commits, &listed.parents, &source);
            tool_window::footer(RESULT_ID, text.into(), cx)
        });
        let title = strings::split_title(self.listed.as_ref());
        // Before the first listing, the area still holds the focus the window opens on.
        let changes = self
            .render_changes(commit_buttons, cx)
            .unwrap_or_else(|| div().track_focus(&self.changes_focus).flex_1().into_any_element());
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, title, window, cx, move |_, cx| {
            this.update(cx, SplitWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(SUMMARY_ID, summary, buttons, cx))
        .children(tool_window::status(NOTE_ID, note.as_ref(), cx))
        .child(tool_window::body().child(changes))
        .children(result)
    }
}
