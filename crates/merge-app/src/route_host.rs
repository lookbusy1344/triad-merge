//! The parts that the split window and the absorb window share round their routing: the
//! window, its frame, the state of a write, the routing of the last listing and the new
//! commits. Each host keeps what only it has: its request, its targets before the new
//! commits, and its own buttons and footer.

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, PromptButton, PromptLevel, Render,
    ScrollHandle, SharedString, Stateful, Styled as _, Subscription, Window, div,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

use camino::Utf8PathBuf;

use merge_session::jj_native::{LineTo, Placement, Undoable, Undone};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use merge_session::route_json::{ReviewEvent, review_line};
use vcs::ChangeInfo;

use crate::closing::problem_of;
use crate::decorations::Fit;
use crate::diff_window::DiffWindow;
use crate::new_commits::{self, Chosen, NewCommits, RowState};
use crate::notice::{self, Notice};
use crate::pick_list::{self, State};
use crate::route_view::{
    self, ChangeChoice, Commits, RouteView, Routed, RoutedChange, Source, Targets, WholePathRefused,
};
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, Finish, ignore_closed_view, strings, tooltip};

/// The size of a routing window: the file list, two panes of the diff window and the commits.
const WINDOW_WIDTH: Rems = at_base(1280.);
const WINDOW_HEIGHT: Rems = at_base(800.);

/// The title of the left pane when no parent is named: the parents of `@`.
pub(crate) const PARENTS_TITLE: &str = "@-";

/// A listing handed to a window is a listing, not a write.
pub(crate) const LISTED: bool = false;

/// The element ids tests look up.
pub const SAVE_ID: &str = "route-save";
pub const UNDO_ID: &str = "route-undo";
pub const PLACEMENT_ID: &str = "route-placement";
pub const SKIPPED_ID: &str = "route-skipped";
pub const RESULT_ID: &str = "route-result";

/// The id of the row of the commit that a write wrote `index`th, counted from 0, newest
/// first.
#[must_use]
pub fn saved_id(index: usize) -> ElementId {
    ElementId::NamedInteger("route-saved".into(), index as u64)
}

/// A window that routes changes round a [`Host`].
pub(crate) trait RouteHost: Render + Sized {
    fn host(&self) -> &Host;
    fn host_mut(&mut self) -> &mut Host;
    /// List the changes again, off the UI thread.
    fn refresh(&mut self, cx: &mut Context<Self>);
    /// Give the routing the names of the targets, after the number of new commits changed.
    fn commits_changed(&mut self, cx: &mut Context<Self>);
    /// The name of the source, where a change goes back to.
    fn source_name(&self) -> SharedString;
    /// List the changes again after Undo put the repository back as it was before the write.
    fn undone(&mut self, cx: &mut Context<Self>) {
        self.refresh(cx);
    }
    /// Whether Done can end the work now.
    fn can_finish(&self, cx: &App) -> bool;
    /// Done: write the choices and close.
    fn finish(&mut self, cx: &mut Context<Self>);
    /// The label of Done.
    fn done_label() -> SharedString;
}

/// The answers to the question before a close loses choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closing {
    Done,
    Discard,
    KeepEditing,
}

/// The answers to the close question. The first keeps the choices: Done while it can write
/// them, else Keep Editing.
fn closing_answers(can_finish: bool) -> &'static [Closing] {
    if can_finish {
        &[Closing::Done, Closing::Discard, Closing::KeepEditing]
    } else {
        &[Closing::KeepEditing, Closing::Discard]
    }
}

/// The answers to the question before Refresh loses choices, Keep Editing first.
const REFRESH_ANSWERS: [Refreshing; 2] = [Refreshing::KeepEditing, Refreshing::Refresh];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Refreshing {
    KeepEditing,
    Refresh,
}

/// The button of `answer` in the close question, with `done` as the label of Done.
fn closing_button(answer: Closing, done: impl Into<SharedString>) -> PromptButton {
    strings::prompt::button(match answer {
        Closing::Done => done.into(),
        Closing::Discard => strings::prompt::discard(),
        Closing::KeepEditing => strings::prompt::keep_editing(),
    })
}

/// The button of `answer` in the refresh question.
fn refreshing_button(answer: Refreshing) -> PromptButton {
    strings::prompt::button(match answer {
        Refreshing::KeepEditing => strings::prompt::keep_editing(),
        Refreshing::Refresh => strings::refresh(),
    })
}

/// Whether `this` may close. Without choices to lose, it closes at once, as
/// [`Host::close_requested`] does. With choices, it asks first, and the answer closes it.
pub(crate) fn request_close<T: RouteHost>(
    this: &mut T,
    window: &mut Window,
    cx: &mut Context<T>,
) -> bool {
    let host = this.host();
    if host.asking {
        return false;
    }
    // A write takes the choices, so a close waits for it. A read leaves them to lose.
    if (host.busy && !host.reading) || !host.has_choices(cx) {
        return this.host_mut().close_requested(cx);
    }
    let can_finish = this.can_finish(cx);
    this.host_mut().asking = true;
    let answered = |this: &mut T, answer, window: &mut Window, cx: &mut Context<T>| {
        this.host_mut().asking = false;
        match answer {
            Closing::Done => this.finish(cx),
            Closing::Discard => {
                if this.host_mut().close_requested(cx) {
                    window.remove_window();
                }
            }
            Closing::KeepEditing => {}
        }
    };
    ask_close(can_finish, &T::done_label(), answered, window, cx);
    false
}

/// Ask before a close loses choices, with `done` as the label of the answer that writes them,
/// given only when `can_finish` holds. `answered` takes the answer: Keep Editing when the
/// question goes without one.
pub(crate) fn ask_close<T: 'static>(
    can_finish: bool,
    done: &SharedString,
    answered: fn(&mut T, Closing, &mut Window, &mut Context<T>),
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let answers = closing_answers(can_finish);
    let answer = window.prompt(
        PromptLevel::Warning,
        &strings::prompt::close_choices(),
        Some(&strings::prompt::close_choices_detail()),
        &answers.iter().map(|&answer| closing_button(answer, done.clone())).collect::<Vec<_>>(),
        cx,
    );
    cx.spawn_in(window, async move |this, cx| {
        let chosen = answer.await.ok().and_then(|answer| answers.get(answer).copied());
        ignore_closed_view(this.update_in(cx, |this, window, cx| {
            answered(this, chosen.unwrap_or(Closing::KeepEditing), window, cx);
        }));
    })
    .detach();
}

/// List the changes of `this` again. When a change or a line goes elsewhere than the listing
/// sent it, ask first. The new commits and their descriptions stay.
pub(crate) fn request_refresh<T: RouteHost>(
    this: &mut T,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let host = this.host();
    if host.asking || host.busy {
        return;
    }
    if !host.rerouted(cx) {
        this.refresh(cx);
        return;
    }
    this.host_mut().asking = true;
    let answer = window.prompt(
        PromptLevel::Warning,
        &strings::prompt::refresh_choices(),
        Some(&strings::prompt::refresh_choices_detail()),
        &REFRESH_ANSWERS.map(refreshing_button),
        cx,
    );
    cx.spawn(async move |this, cx| {
        let chosen = answer.await.ok().and_then(|answer| REFRESH_ANSWERS.get(answer).copied());
        ignore_closed_view(this.update(cx, |this: &mut T, cx| {
            this.host_mut().asking = false;
            if chosen == Some(Refreshing::Refresh) {
                this.refresh(cx);
            }
        }));
    })
    .detach();
}

/// The answers to the question before a new commit with changes goes.
const REMOVE_ANSWERS: [Removing; 2] = [Removing::Remove, Removing::Cancel];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Removing {
    Remove,
    Cancel,
}

/// The routing of a host: the view of its last listing, none before the first lands. A
/// change in the view renders the host again.
#[derive(Default)]
pub(crate) struct Routing {
    shown: Option<(Entity<RouteView>, [Subscription; 2])>,
    /// The note that a whole path stays. It covers the host's note until the next routing.
    refused: Option<Note>,
}

impl Routing {
    /// Show `changes` from `source`, each going to its target in `targets`, by `names`. A
    /// refusal of a whole path shows as a note over the host's note until the next routing.
    pub(crate) fn show<T: RouteHost>(
        &mut self,
        source: Source,
        changes: Vec<RoutedChange>,
        targets: Vec<Option<usize>>,
        names: Targets,
        band_opacity: merge_config::settings::Themed<f32>,
        cx: &mut Context<T>,
    ) {
        let view = cx.new(|cx| RouteView::new(source, changes, targets, names, band_opacity, cx));
        let routed = cx.subscribe(&view, |this: &mut T, _, _: &Routed, cx| {
            this.host_mut().routing.refused = None;
            cx.notify();
        });
        let refused = cx.subscribe(&view, |this: &mut T, _, _: &WholePathRefused, cx| {
            this.host_mut().routing.refused = Some(Note::warning(strings::whole_path_refused()));
            cx.notify();
        });
        self.shown = Some((view, [routed, refused]));
        self.refused = None;
    }

    pub(crate) fn view(&self) -> Option<&Entity<RouteView>> {
        self.shown.as_ref().map(|(view, _)| view)
    }

    /// Each change's target, from 1; none where it stays in the source.
    pub(crate) fn targets<'a>(&self, cx: &'a App) -> &'a [Option<usize>] {
        self.view().map_or(&[], |view| view.read(cx).targets())
    }

    /// The change the keys route, from 0.
    pub(crate) fn current(&self, cx: &App) -> Option<usize> {
        self.view().and_then(|view| view.read(cx).current())
    }

    /// Where the current change goes.
    pub(crate) fn chosen(&self, cx: &App) -> Chosen {
        let to = self.current(cx).and_then(|change| self.targets(cx).get(change).copied());
        to.map_or(Chosen::Nothing, |to| to.map_or(Chosen::Source, Chosen::Target))
    }

    /// The diff view of the file the panes show, once it has loaded.
    pub(crate) fn shown_diff<'a>(&self, cx: &'a App) -> Option<&'a Entity<DiffWindow>> {
        self.view().and_then(|view| view.read(cx).shown_diff())
    }

    /// The items of the menu of the current change.
    pub(crate) fn change_choices(&self, cx: &App) -> Vec<ChangeChoice> {
        self.view().map_or_else(Vec::new, |view| view.read(cx).change_choices())
    }

    /// The number of changes with a part that goes to `to`, or stays in the source for none.
    pub(crate) fn count(&self, to: Option<usize>, cx: &App) -> usize {
        self.view().map_or(0, |view| view.read(cx).count(to))
    }

    /// The targets of the changes that go to a target, and the lines sent apart from their
    /// change.
    pub(crate) fn choices(&self, cx: &App) -> (Vec<(usize, usize)>, Vec<LineTo>) {
        self.view().map_or_else(Default::default, |view| view.read(cx).choices())
    }

    /// Give the view the names of the targets, after their number changed.
    pub(crate) fn set_names(&self, names: Targets, cx: &mut App) {
        if let Some(view) = self.view() {
            view.update(cx, |view, cx| view.set_names(names, cx));
        }
    }

    /// Lock the choices while a read of them runs, or open them again.
    pub(crate) fn set_locked(&self, locked: bool, cx: &mut App) {
        if let Some(view) = self.view() {
            view.update(cx, |view, _| view.set_locked(locked));
        }
    }

    /// Divide the hunks that `lines` names, each line choice going to its new commit, new
    /// commit 1 at target `first_new` ([`RouteView::divide`]).
    pub(crate) fn divide(&self, lines: &[LineTo], first_new: usize, cx: &mut App) {
        if let Some(view) = self.view() {
            view.update(cx, |view, cx| view.divide(lines, first_new, cx));
        }
    }

    /// Load the panes of the shown file.
    pub(crate) fn prepare(&self, window: &mut Window, cx: &mut App) {
        if let Some(view) = self.view().cloned() {
            view.update(cx, |view, cx| view.prepare(window, cx));
        }
    }
}

/// What a host shares: the report of its writes, its close, its routing and new commits, the
/// state of its job, its status line and its focus.
pub(crate) struct Host {
    /// Takes what a write or an Undo did, for the terminal.
    pub report: Reporter,
    close: tool_window::Close,
    fit: Fit,
    pub routing: Routing,
    pub commits: NewCommits,
    /// A listing or a write runs.
    pub busy: bool,
    /// What happened last, or an error.
    notice: Notice,
    /// The focus of the files and the panes, where the keys route the current change.
    pub changes_focus: FocusHandle,
    commits_focus: FocusHandle,
    commits_scroll: ScrollHandle,
    /// The opacity of a commit's band, which its badges, counts and chip share.
    pub band_opacity: merge_config::settings::Themed<f32>,
    /// Where the new commits go.
    pub placement: Placement,
    /// The name of the source while it has children; none without children. The new commits
    /// then cannot go beside it.
    parent_source: Option<SharedString>,
    /// The write the window makes, which Undo takes back.
    write: Undoable,
    written: Written,
    /// A question before a close or a refresh waits for its answer.
    asking: bool,
    /// A read of the choices runs: they are locked, and a close asks first as without a job.
    reading: bool,
    /// The reason for the choice of each change of the first listing, by its number from 1,
    /// as `--review --note` gives it, escaped. Empty after any other listing.
    notes: BTreeMap<usize, SharedString>,
}

/// A write that Undo takes back: the operation it made, and its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Applied {
    operation: String,
    write: Undoable,
}

/// The writes that kept a window, which Undo and the rows of the saved commits show.
#[derive(Default)]
pub(crate) struct Written {
    /// The last write, for Undo; none once undone, and in git.
    applied: Option<Applied>,
    /// The new commits that writes kept, newest first, each with the number of its changes.
    saved: Vec<(ChangeInfo, usize)>,
    /// The number of rows of `saved` that the last write added, which Undo removes.
    last_saved: usize,
}

/// What a host hands to the view that takes its window over: the report of the run's writes,
/// the close that ends the run, and the writes so far.
pub(crate) struct Ending {
    pub report: Reporter,
    pub exit: tool_window::Close,
    pub written: Written,
}

/// Where a routing window tells the terminal what a write or an Undo did: as a line of text,
/// or under `--review --json` as one JSON object on one line (spec §7.5.3, §7.5.6).
pub(crate) struct Reporter {
    print: Box<dyn Fn(&str)>,
    json: bool,
}

impl Reporter {
    pub(crate) fn new(print: Box<dyn Fn(&str)>, json: bool) -> Self {
        Self { print, json }
    }

    /// A reporter that prints nothing.
    fn silent() -> Self {
        Self { print: Box::new(|_| {}), json: false }
    }

    /// Print `text`, or the JSON line of `event` under `--json`.
    pub(crate) fn tell(&self, text: &str, event: &ReviewEvent<'_>) {
        if !self.json {
            return (self.print)(text);
        }
        match review_line(event) {
            Ok(line) => (self.print)(&line),
            // The write is in the repository: only its report is lost.
            Err(error) => tracing::warn!(%error, "the JSON report could not be written"),
        }
    }
}

/// What a window gives its [`Host`].
pub(crate) struct HostParts {
    pub commits: NewCommits,
    /// Takes what a write or an Undo did, for the terminal.
    pub report: Reporter,
    /// Ends the run.
    pub exit: tool_window::Close,
    pub write: Undoable,
}

/// Open a routing window titled `title`, in the theme and colours of `settings`. `build` makes
/// the host's view from the shared [`Host`] of `parts`. `opened` takes the view once the
/// window shows.
pub(crate) fn open<V: Render>(
    settings: &WindowSettings,
    title: SharedString,
    HostParts { commits, report, exit, write }: HostParts,
    close: fn(&mut V, &mut Window, &mut Context<V>) -> bool,
    build: impl FnOnce(Host) -> V + 'static,
    opened: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    cx: &mut App,
) -> Opening<V> {
    let band_opacity = settings.colours.band_opacity;
    let finish = exit.finish().clone();
    let parts = HostParts { commits, report, exit, write };
    let opening = tool_window::open(
        tool_window::Look {
            theme: settings.theme,
            colours: settings.colours,
            text: settings.typography.size,
            size: gpui_kit::size(WINDOW_WIDTH.into(), WINDOW_HEIGHT.into()),
            title: Some(title),
        },
        close,
        &finish,
        cx,
        move |changes_focus, cx| build(Host::new(parts, changes_focus, band_opacity, cx)),
    );
    crate::window::then_update(opening, cx, move |view, cx| view.update(cx, opened))
}

/// Make the routing view that `build` makes from the [`Host`] of `parts` the root of `window`,
/// in place of the view there, titled `title`. The host keeps `written`, so that Undo takes
/// back the last write of the view it replaces. A close of the window then asks `close` of the
/// new view. `opened` takes the view, as in [`open`].
pub(crate) fn take_window<V: Render>(
    (title, band_opacity): (SharedString, merge_config::settings::Themed<f32>),
    (parts, written): (HostParts, Written),
    close: fn(&mut V, &mut Window, &mut Context<V>) -> bool,
    build: impl FnOnce(Host) -> V,
    opened: impl FnOnce(&mut V, &mut Context<V>),
    window: &mut Window,
    cx: &mut App,
) -> Entity<V> {
    let changes_focus = cx.focus_handle();
    let focus = changes_focus.clone();
    let view =
        cx.new(|cx| build(Host { written, ..Host::new(parts, changes_focus, band_opacity, cx) }));
    window.set_window_title(&title);
    crate::conflict_view::swap(&view, window, cx);
    let weak = view.downgrade();
    crate::closing::on_close(window, cx, move |window, cx| {
        weak.update(cx, |view, cx| close(view, window, cx)).unwrap_or(true)
    });
    focus.focus(window, cx);
    view.update(cx, opened);
    view
}

/// The parts of a routing window's frame that a host fills.
pub(crate) struct Frame {
    pub title: SharedString,
    pub summary_id: &'static str,
    pub summary: Option<SharedString>,
    /// The buttons of the title bar, the write last.
    pub buttons: Vec<AnyElement>,
    pub note_id: &'static str,
    /// Why the write is off, which the status line shows when it has no other note.
    pub blocked: Option<SharedString>,
    /// The files, the panes and the commits.
    pub changes: AnyElement,
}

impl Host {
    fn new(
        HostParts { commits, report, exit, write }: HostParts,
        changes_focus: FocusHandle,
        band_opacity: merge_config::settings::Themed<f32>,
        cx: &mut App,
    ) -> Self {
        let finish = exit.finish().clone();
        Self {
            report,
            close: exit,
            fit: Fit::default(),
            routing: Routing::default(),
            commits,
            busy: false,
            notice: Notice::new(finish, changes_focus.clone(), cx),
            changes_focus,
            commits_focus: cx.focus_handle(),
            commits_scroll: ScrollHandle::new(),
            band_opacity,
            placement: Placement::default(),
            parent_source: None,
            write,
            written: Written::default(),
            asking: false,
            reading: false,
            notes: BTreeMap::new(),
        }
    }

    /// Show `notes`, each the reason for the choice of a change of the listing shown next.
    pub(crate) fn set_notes(&mut self, notes: Vec<(usize, String)>) {
        self.notes = notes
            .into_iter()
            .map(|(change, text)| (change, merge_core::unusual::escaped_owned(text).into()))
            .collect();
    }

    pub(crate) const fn finish(&self) -> &Finish {
        self.close.finish()
    }

    /// Drop the notes: a new listing numbers its changes again.
    pub(crate) fn clear_notes(&mut self) {
        self.notes.clear();
    }

    /// The reason for the choice of the change at `index`, from 0.
    pub(crate) fn reason(&self, index: usize) -> Option<SharedString> {
        self.notes.get(&(index + 1)).cloned()
    }

    /// The report, the end of the run and the writes, for the view that takes this window
    /// over. This host keeps a report that prints nothing, a close that ends nothing, and no
    /// write.
    pub(crate) fn hand_over(&mut self) -> Ending {
        self.notice.set(None);
        let report = std::mem::replace(&mut self.report, Reporter::silent());
        let exit =
            std::mem::replace(&mut self.close, tool_window::Close::new(Finish::new(|_, _| {})));
        Ending { report, exit, written: std::mem::take(&mut self.written) }
    }

    /// Start a job that reads the choices and the descriptions: lock them until
    /// [`Self::end_read`]. A close meanwhile asks first, as it does with no job.
    pub(crate) fn start_read(&mut self, cx: &mut App) {
        self.busy = true;
        self.reading = true;
        self.routing.set_locked(true, cx);
        self.commits.set_locked(true, cx);
    }

    /// End the job of [`Self::start_read`] and open the choices again.
    pub(crate) fn end_read(&mut self, cx: &mut App) {
        self.busy = false;
        self.reading = false;
        self.routing.set_locked(false, cx);
        self.commits.set_locked(false, cx);
    }

    /// Whether a question before a close or a refresh waits for its answer.
    pub(crate) fn asking(&self) -> bool {
        self.asking
    }

    /// The operation of the last write, which Undo takes back; none once undone, and in git.
    pub(crate) fn applied_at(&self) -> Option<&str> {
        self.written.applied.as_ref().map(|applied| applied.operation.as_str())
    }

    /// Keep `operation`, made by the write of this window, for Undo; none in git.
    pub(crate) fn set_applied(&mut self, operation: Option<String>) {
        let write = self.write;
        self.written.applied = operation.map(|operation| Applied { operation, write });
    }

    /// Whether a write kept new commits.
    pub(crate) fn has_saved(&self) -> bool {
        !self.written.saved.is_empty()
    }

    /// Show `note` in place of the last note and of a refusal of a whole path.
    pub(crate) fn set_note(&mut self, note: Note) {
        self.routing.refused = None;
        self.notice.set(note);
    }

    /// The note the status line shows: a refusal of a whole path over the host's note.
    fn shown_note(&self) -> Option<&Note> {
        self.routing.refused.as_ref().or(self.notice.line())
    }

    #[must_use]
    pub(crate) fn note(&self) -> Option<&str> {
        self.routing.refused.as_ref().map(Note::text).or(self.notice.text())
    }

    /// The number of changes with a part that goes to `to`, or stays in the source for none.
    pub(crate) fn count(&self, to: Option<usize>, cx: &App) -> usize {
        self.routing.count(to, cx)
    }

    /// Keep whether the source of a new listing, which `name` names, has children. The
    /// placement stays: the user changes it ([`Self::blocked`]).
    pub(crate) fn set_children(&mut self, has_children: bool, name: SharedString) {
        self.parent_source = has_children.then_some(name);
    }

    /// Why the write is off: `Parallel` for a source with children, or a new commit with no
    /// change or no description.
    pub(crate) fn blocked(&self, cx: &App) -> Option<SharedString> {
        self.parent_source
            .as_ref()
            .filter(|_| self.placement == Placement::Parallel)
            .map(|source| strings::parallel_blocked(source))
            .or_else(|| self.commits.blocked(&|target| self.count(Some(target), cx), cx))
    }

    /// Whether a choice differs from the last listing: a change or a line goes elsewhere, a
    /// new commit is added, or a description is typed. A write lists again, so it starts
    /// with none.
    pub(crate) fn has_choices(&self, cx: &App) -> bool {
        self.rerouted(cx) || self.commits.changed(cx)
    }

    /// Whether a change or a line goes elsewhere than the last listing sent it.
    fn rerouted(&self, cx: &App) -> bool {
        self.routing.view().is_some_and(|view| view.read(cx).rerouted())
    }

    /// Whether the window may close, with no question. Closing ends the run with 0.
    pub(crate) fn close_requested(&mut self, cx: &mut App) -> bool {
        self.close.request(None, self.busy, ExitCode::Resolved, cx)
    }

    /// Take back a close that waits for a write that failed. The window then shows the reason
    /// and keeps the choices.
    pub(crate) fn stay_after_failure(&mut self) {
        let _ = self.close.withdraw();
    }

    /// End the run when a close waits and no job runs.
    pub(crate) fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy, ExitCode::Resolved, cx)
    }

    /// Give each new commit its description field, and load the panes of the shown file.
    pub(crate) fn prepare<T: 'static>(&mut self, window: &mut Window, cx: &mut Context<T>) {
        self.commits.prepare(window, cx);
        self.routing.prepare(window, cx);
    }

    /// What the rows of the commits show: the target of the current change, off without one, and
    /// the opacity of their chips.
    pub(crate) fn row_state(&self, cx: &App) -> RowState {
        RowState {
            chosen: self.routing.chosen(cx),
            state: State { disabled: self.routing.current(cx).is_none(), ..State::default() },
            band_opacity: self.band_opacity.get(cx.theme().is_dark()),
        }
    }

    /// The rows of the new commits. The last takes the button that removes it with `remove`.
    pub(crate) fn commit_rows<T: 'static>(
        &self,
        shown: &RowState,
        remove: new_commits::Remove<T>,
        cx: &Context<T>,
    ) -> Vec<AnyElement> {
        self.commits.rows(shown, &|target| self.count(Some(target), cx), remove, cx)
    }

    /// The commit list: `targets` counted in its heading, with `buttons` and `rows`.
    pub(crate) fn commit_list(
        &self,
        targets: usize,
        buttons: Vec<AnyElement>,
        rows: Vec<AnyElement>,
    ) -> Commits<'_> {
        Commits { targets, buttons, focus: &self.commits_focus, scroll: &self.commits_scroll, rows }
    }

    /// The files and the panes, with `current` over the panes, beside `commits`; none before
    /// the first listing. Enter in them does `write`.
    pub(crate) fn changes_area<T: 'static>(
        &self,
        current: Option<AnyElement>,
        commits: Commits<'_>,
        write: fn(&mut T, &mut Context<T>),
        cx: &Context<T>,
    ) -> Option<Div> {
        let view = self.routing.view()?;
        let area = route_view::changes_area(view, &self.changes_focus, current, commits, cx);
        Some(area.on_action(
            cx.listener(move |this, _: &route_view::WriteChoices, _, cx| write(this, cx)),
        ))
    }

    /// The space of the changes before the first listing, which holds the focus the window
    /// opens on.
    pub(crate) fn changes_placeholder(&self) -> Div {
        div().track_focus(&self.changes_focus).flex_1().min_w_0()
    }

    /// The button that puts the new commits under the source or beside it; off with
    /// `disabled`, and off under a source with children, which lets no commit go beside it.
    pub(crate) fn placement_button<T: RouteHost>(
        &self,
        disabled: bool,
        cx: &Context<T>,
    ) -> AnyElement {
        let label = strings::split_placement(self.placement);
        let only_under =
            self.parent_source.is_some() && self.placement == Placement::UnderWorkingCopy;
        tool_window::button(PLACEMENT_ID, label, self.busy || disabled || only_under, cx)
            .on_click(cx.listener(|this: &mut T, _: &ClickEvent, _, cx| {
                let host = this.host_mut();
                host.placement = match host.placement {
                    Placement::UnderWorkingCopy => Placement::Parallel,
                    Placement::Parallel => Placement::UnderWorkingCopy,
                };
                cx.notify();
            }))
            .into_any_element()
    }

    /// The icon button that writes the choices with `save` and keeps the window; off with
    /// `disabled`, with `tip` as its tooltip.
    pub(crate) fn save_button<T: 'static>(
        (disabled, tip): (bool, SharedString),
        save: fn(&mut T, &mut Context<T>),
        cx: &Context<T>,
    ) -> AnyElement {
        tool_window::icon_button(
            SAVE_ID,
            crate::toolbar::SAVE_ICON,
            (strings::split_save(), tip),
            disabled,
            cx.listener(move |this, _: &ClickEvent, _, cx| save(this, cx)),
        )
        .into_any_element()
    }

    /// The button that undoes the last write that kept the window. It shows from the start,
    /// so the header buttons stay in place, and is off until such a write.
    pub(crate) fn undo_button<T: RouteHost>(
        &self,
        (cwd, discovery): (&PathBuf, &Discovery),
        cx: &Context<T>,
    ) -> AnyElement {
        let source = (cwd.clone(), discovery.clone());
        let off = self.busy || self.written.applied.is_none();
        let label = strings::absorb_undo();
        tool_window::icon_button(
            UNDO_ID,
            crate::toolbar::UNDO_ICON,
            (label.clone(), label),
            off,
            cx.listener(move |this: &mut T, _: &ClickEvent, _, cx| {
                undo(this, source.clone(), cx);
            }),
        )
        .into_any_element()
    }

    /// Keep `written`, the new commits of a write, oldest first, each with the number of its
    /// changes, for their rows.
    pub(crate) fn keep_saved(
        &mut self,
        written: impl DoubleEndedIterator<Item = (ChangeInfo, usize)>,
    ) {
        let written: Vec<_> = written.rev().collect();
        self.written.last_saved = written.len();
        self.written.saved.splice(0..0, written);
    }

    /// A row for each new commit that a write kept, newest first, except those `listed`
    /// names. The rows take no changes.
    pub(crate) fn saved_rows<'a, T: 'static>(
        &'a self,
        listed: impl Fn(&ChangeInfo) -> bool + 'a,
        cx: &'a Context<T>,
    ) -> impl Iterator<Item = AnyElement> + 'a {
        let state = State { disabled: true, ..State::default() };
        self.written.saved.iter().filter(move |(commit, _)| !listed(commit)).enumerate().map(
            move |(ix, (commit, changes))| {
                let row = strings::split_saved(commit, *changes).counting(*changes);
                pick_list::row(saved_id(ix), &row, state, cx).into_any_element()
            },
        )
    }

    /// The frame of the window: the title bar, with the status line, and the changes. `close` decides
    /// whether a close goes ahead.
    pub(crate) fn frame<T: RouteHost>(
        &self,
        parts: Frame,
        close: fn(&mut T, &mut Window, &mut Context<T>) -> bool,
        window: &Window,
        cx: &Context<T>,
    ) -> Stateful<Div> {
        let note = tool_window::note_or_blocked(self.shown_note(), parts.blocked);
        let this = cx.entity().downgrade();
        let bar = tool_window::Bar {
            title: parts.title,
            summary: Some((parts.summary_id, parts.summary)),
            note: tool_window::header_note(parts.note_id, note.as_ref(), cx),
            buttons: parts.buttons,
        };
        let frame = tool_window::frame(&self.fit, bar, window, cx, move |window, cx| {
            this.update(cx, |this, cx| close(this, window, cx)).unwrap_or(true)
        })
        .child(tool_window::body().child(parts.changes));
        notice::over(
            frame,
            |this: &mut T| &mut this.host_mut().notice.cards,
            &self.notice.cards,
            window,
            cx,
        )
    }
}

/// The button that writes the choices with `write`, with `tip` as its tooltip: why it is off,
/// or what it writes.
pub(crate) fn write_button<T: 'static>(
    id: &'static str,
    label: SharedString,
    (disabled, tip): (bool, Option<SharedString>),
    write: fn(&mut T, &mut Window, &mut Context<T>),
    cx: &Context<T>,
) -> AnyElement {
    let button = tool_window::write_button(id, label, disabled, cx)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| write(this, window, cx)));
    match tip {
        Some(tip) => tooltip::wrap(id, button, tooltip::build(tip)).into_any_element(),
        None => button.into_any_element(),
    }
}

/// Undo the last write of `this` in the repository at `cwd`, off the UI thread.
fn undo<T: RouteHost>(this: &mut T, (cwd, discovery): (PathBuf, Discovery), cx: &mut Context<T>) {
    let host = this.host_mut();
    let Some(Applied { operation, write }) = host.written.applied.clone().filter(|_| !host.busy)
    else {
        return;
    };
    host.busy = true;
    let finish = host.finish().clone();
    let undo = move || match write {
        Undoable::Absorb => merge_session::jj_native::undo_absorb(&cwd, &operation, &discovery),
        Undoable::Split => merge_session::jj_native::undo_split(&cwd, &operation, &discovery),
    };
    let Some(undone) = finish.write_repository(cx, undo, problem_of) else {
        return;
    };
    tool_window::receive_written(undone, &finish, undone_in, cx);
    cx.notify();
}

/// Show what the undo did, and list the changes again after it.
fn undone_in<T: RouteHost>(
    this: &mut T,
    undone: Result<Undone, ResolveError>,
    cx: &mut Context<T>,
) {
    let host = this.host_mut();
    host.busy = false;
    if undone.is_err() {
        host.stay_after_failure();
    }
    if let Ok(Undone { stale }) = undone
        && let Some(Applied { write, operation }) = host.written.applied.take()
    {
        let note = strings::undone(write, stale);
        host.report.tell(&note, &ReviewEvent::Undo { write, operation: &operation, stale });
        let written = &mut host.written;
        written.saved.drain(..std::mem::take(&mut written.last_saved));
        host.set_note(if stale { Note::warning(note) } else { Note::Outcome(note.into()) });
    }
    if this.host().end_if_closing(cx) {
        return;
    }
    match undone {
        Ok(_) => this.undone(cx),
        Err(error) => this.host_mut().set_note(Note::failed(&error)),
    }
    cx.notify();
}

/// Remove new commit `commit` of `this`, from 1. A commit that takes changes goes only after
/// the user answers a question, and its changes go back to the source.
pub(crate) fn request_remove<T: RouteHost>(
    this: &mut T,
    commit: usize,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let host = this.host();
    if host.busy {
        return;
    }
    let changes = host.count(Some(host.commits.target(commit)), cx);
    if changes == 0 {
        remove_commit(this, commit, cx);
        return;
    }
    let title = host.commits.remove_title(commit);
    let detail = strings::remove_commit_detail(&this.source_name(), changes);
    let answer = window.prompt(
        PromptLevel::Warning,
        &title,
        Some(&detail),
        &REMOVE_ANSWERS.map(|answer| {
            strings::prompt::button(match answer {
                Removing::Remove => strings::remove_commit_answer(),
                Removing::Cancel => strings::menu::cancel(),
            })
        }),
        cx,
    );
    cx.spawn(async move |this, cx| {
        let chosen = answer.await.ok().and_then(|answer| REMOVE_ANSWERS.get(answer).copied());
        if chosen == Some(Removing::Remove) {
            ignore_closed_view(this.update(cx, |this, cx| remove_commit(this, commit, cx)));
        }
    })
    .detach();
}

/// Remove new commit `commit`: its changes go back to the source, and the later commits move
/// up one place.
fn remove_commit<T: RouteHost>(this: &mut T, commit: usize, cx: &mut Context<T>) {
    let host = this.host_mut();
    if host.busy {
        return;
    }
    let target = host.commits.target(commit);
    if !host.commits.remove(commit) {
        return;
    }
    if let Some(view) = host.routing.view() {
        view.update(cx, |view, _| view.drop_target(target));
    }
    this.commits_changed(cx);
    cx.notify();
}

/// The footer that lists the paths a listing skipped, each with the reason; none without one.
pub(crate) fn skipped_footer(skipped: &[(Utf8PathBuf, String)], cx: &App) -> Option<AnyElement> {
    (!skipped.is_empty()).then(|| {
        let lines = skipped
            .iter()
            .map(|(path, reason)| strings::absorb_skipped(path.as_str(), reason))
            .collect::<Vec<_>>();
        tool_window::footer(SKIPPED_ID, SharedString::from(lines.join("\n")), cx).into_any_element()
    })
}

/// The footer that shows where the new commits go: `commits` new commits numbered from
/// `first`, placed as `placement` says, on `parents`, with `source` on them.
pub(crate) fn result_footer(
    placement: Placement,
    numbers: (usize, usize),
    (parents, source): (&[ChangeInfo], &str),
    cx: &App,
) -> AnyElement {
    let text = strings::split_result(placement, numbers, parents, source);
    tool_window::footer(RESULT_ID, text.into(), cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Pixels, px};

    use super::*;

    use crate::i18n::{Arg, Locale, format_in};

    /// The space of a note in the title bar at the default window width, a hand sum of the
    /// absorb window's bar on Windows, the narrowest (STYLE.md § Tool windows): 12 px at each
    /// side, the three window buttons over 102 px, a title that shrinks to nothing, a summary
    /// of up to 80 px, an 8 px gap after each part, the note's 4 px inset at each side, and
    /// the buttons Refresh, Undo, Save and Done over 124 px.
    const NOTE_SPACE: Pixels = px(1280. - 24. - 102. - 80. - 24. - 8. - 124.);
    /// The widest mean advance of a narrow character in the 12 px UI font, measured with
    /// CoreText over notes in English, German and Ukrainian (5.7 to 6.2 px), with a margin.
    const NARROW_ADVANCE: Pixels = px(6.5);
    /// The advance of a CJK or Hangul character in the 12 px UI font: one em.
    const WIDE_ADVANCE: Pixels = px(12.);

    fn wide(c: char) -> bool {
        matches!(c, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7af}'
            | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ff60}')
    }

    fn width(text: &str) -> Pixels {
        text.chars().map(|c| if wide(c) { WIDE_ADVANCE } else { NARROW_ADVANCE }).sum()
    }

    #[test]
    fn each_note_of_the_title_bar_fits_its_line_in_every_language() {
        // The longest list of `new_conflict_note`: two change IDs and an ellipsis.
        let ids = "kkkkkkkk, pppppppp, …";
        for locale in Locale::ALL {
            let text = |id: &str, args: &[(&str, Arg<'_>)]| format_in(locale, id, args);
            let hunks = text("count-hunks", &[("count", 12.into())]);
            let commits = text("count-commits", &[("count", 3.into())]);
            let changes = text("count-changes", &[("count", 12.into())]);
            let new_commits = text("count-new-commits", &[("count", 3.into())]);
            let stale = text("working-copy-stale", &[]);
            let notes = [
                [
                    text(
                        "absorb-note",
                        &[("hunks", (&*hunks).into()), ("commits", (&*commits).into())],
                    ),
                    text("absorb-kept", &[("count", 12.into()), ("source", "@".into())]),
                    text(
                        "absorb-new-note",
                        &[("changes", (&*changes).into()), ("commits", (&*new_commits).into())],
                    ),
                ]
                .join(" · "),
                format!("{} · {stale}", text("absorb-conflict-short", &[("changes", ids.into())])),
                format!(
                    "{} · {stale}",
                    text(
                        "split-note",
                        &[("changes", (&*changes).into()), ("commits", (&*commits).into())]
                    )
                ),
                format!("{} · {stale}", text("absorb-undone", &[])),
                format!("{} · {stale}", text("split-undone", &[])),
                text("absorb-whole-path-refused", &[]).into_owned(),
                text("absorb-blocked-description", &[("commit", 9.into())]).into_owned(),
                text("absorb-blocked-change", &[("commit", 9.into())]).into_owned(),
                text("split-blocked-description", &[("commit", 9.into())]).into_owned(),
                text("split-blocked-change", &[("commit", 9.into())]).into_owned(),
                text(
                    "route-blocked-parallel",
                    &[
                        ("source", "kkkkkkkk".into()),
                        ("under", (&*text("split-under", &[])).into()),
                        ("parallel", (&*text("split-parallel", &[])).into()),
                    ],
                )
                .into_owned(),
            ];
            for note in notes {
                assert!(
                    width(&note) <= NOTE_SPACE,
                    "{locale:?}, {:?} past {NOTE_SPACE:?}: {note}",
                    width(&note)
                );
            }
        }
    }

    #[test]
    fn the_close_question_offers_done_first_while_done_can_write() {
        assert_eq!(closing_answers(true), [Closing::Done, Closing::Discard, Closing::KeepEditing]);
    }

    #[test]
    fn the_close_question_keeps_editing_first_while_done_is_off() {
        assert_eq!(closing_answers(false), [Closing::KeepEditing, Closing::Discard]);
    }

    /// Whether each answer's button is the one Escape presses.
    fn cancels(buttons: &[PromptButton]) -> Vec<(String, bool)> {
        buttons.iter().map(|button| (button.label().to_string(), button.is_cancel())).collect()
    }

    #[test]
    fn escape_in_the_close_question_keeps_editing() {
        let buttons = closing_answers(true).iter().map(|&answer| closing_button(answer, "Done"));
        let expected = [("Done", false), ("Discard", false), ("Keep Editing", true)];
        assert_eq!(cancels(&buttons.collect::<Vec<_>>()), expected.map(|(l, c)| (l.to_owned(), c)));
    }

    #[test]
    fn escape_in_the_refresh_question_keeps_editing() {
        let expected = [("Keep Editing", true), ("Refresh", false)];
        assert_eq!(
            cancels(&REFRESH_ANSWERS.map(refreshing_button)),
            expected.map(|(l, c)| (l.to_owned(), c))
        );
    }
}
