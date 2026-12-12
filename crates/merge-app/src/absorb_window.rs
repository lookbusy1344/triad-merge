//! The absorb window (spec §7.5.3): the working copy's hunks against its parents, each with
//! the commit it goes into, beside the commits a hunk may go into. Click a hunk, then a
//! commit or `@`, the working copy, to send it there or keep it; the next hunk is then selected.
//! An outline marks the commit the selected hunk goes into.
//! From the keys: ↑ and ↓ select a hunk, Enter moves to the commits, on the one the hunk
//! goes into; there ↑ and ↓ move, Enter sends the hunk and comes back, Escape comes back.
//! A hunk's button, a double click on it or Space opens its file in the diff window on that
//! hunk, both sides read-only; the choices stay.
//! Apply writes the choices as `absorb --apply --listed-at` does, reports them and ends the
//! run. When it leaves a commit with a new conflict or the working copy stale, the window
//! stays, says so and lists the hunks again; Undo then puts the repository back as it was
//! before Apply. Escape in the hunks, Cancel or closing the window ends the run with 0.

use std::ops::Range;
use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, v_flex};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, ClickEvent, Context, ElementId, Entity,
    FocusHandle, InteractiveElement as _, IntoElement, KeyBinding, KeyContext, ParentElement as _,
    Pixels, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, actions, div, px,
};
use merge_core::diff::DiffOptions;
use merge_core::text::Text;
use merge_session::jj_native::{AbsorbHunk, Absorbed, Destination, HunkChoice, Rewrite, Undone};
use merge_session::native::{AbsorbedFile, NativeError};
use merge_session::repository::{Discovery, Handoff, RunRepository};
use merge_session::resolve::ResolveError;
use merge_view::diff::tone;
use vcs::RepoKind;

use crate::decorations::Fit;
use crate::diff_window::{self, DiffFile, DiffLookup, DiffSettings, DiffWindow};
use crate::pick_list::{self, Activate, Leave, SelectNext, SelectPrevious, State};
use crate::tones::Palette;
use crate::tool_window::{self, Note};
use crate::window::{OpenError, Opening, WindowSettings};
use crate::{ExitCode, Typography, strings, tooltip};

actions!(absorb_window, [OpenDiff]);

/// The key context of the hunks, beside a list's own.
const HUNKS_CONTEXT: &str = "AbsorbHunks";

/// Bind the hunks' own key: Space opens the selected hunk in the diff window.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("space", OpenDiff, Some(HUNKS_CONTEXT))]);
}

/// The element ids tests look up.
pub const APPLY_ID: &str = "absorb-apply";
pub const UNDO_ID: &str = "absorb-undo";
pub const REFRESH_ID: &str = "absorb-refresh";
pub const KEEP_ID: &str = "absorb-keep";
pub const NOTE_ID: &str = "absorb-note";
pub const EMPTY_ID: &str = "absorb-empty";
pub const SUMMARY_ID: &str = "absorb-summary";
const SKIPPED_ID: &str = "absorb-skipped";
const HUNKS_ID: &str = "absorb-hunks";
const COMMITS_ID: &str = "absorb-commits";

/// The id of the button that selects hunk `hunk`, counted from 0.
#[must_use]
pub fn hunk_id(hunk: usize) -> ElementId {
    ElementId::Name(format!("absorb-hunk-{hunk}").into())
}

/// The id of the button that sends the selected hunk into destination `destination`,
/// counted from 0, children first.
#[must_use]
pub fn destination_id(destination: usize) -> ElementId {
    ElementId::Name(format!("absorb-destination-{destination}").into())
}

/// The id of hunk `hunk`'s lines, counted from 0.
#[must_use]
pub fn lines_id(hunk: usize) -> ElementId {
    ElementId::Name(format!("absorb-lines-{hunk}").into())
}

/// The icon on each hunk's button that opens it in the diff window.
pub(crate) const DIFF_ICON: IconName = IconName::FileDiff;

/// The id of the button that opens hunk `hunk`, counted from 0, in the diff window.
#[must_use]
pub fn diff_id(hunk: usize) -> ElementId {
    ElementId::Name(format!("absorb-diff-{hunk}").into())
}

/// The titles of the diff window's sides: the parents of `@`, and `@`.
const PARENTS_TITLE: &str = "@-";
const AT_TITLE: &str = "@";
/// The clicks of a double click.
const DOUBLE_CLICK: usize = 2;

/// The window's size: hunks and their lines beside the commits.
const WINDOW_WIDTH: Pixels = px(900.);
const WINDOW_HEIGHT: Pixels = px(600.);
/// The commits' column, beside the hunks.
const COMMITS_WIDTH: Pixels = px(300.);

/// The hunks' key context: a list's, and their own.
fn hunks_context() -> KeyContext {
    let mut context = KeyContext::default();
    context.add(pick_list::CONTEXT);
    context.add(HUNKS_CONTEXT);
    context
}

/// The row of `@` among the commits, newest first.
const KEEP_ROW: usize = 0;

/// The row of a choice among the commits: `@`, then each destination, children first.
fn commit_row(chosen: Option<usize>) -> usize {
    chosen.map_or(KEEP_ROW, |destination| KEEP_ROW + 1 + destination)
}

/// The choice on commit row `row`: a destination, or none for `@`.
fn choice_on(row: usize) -> Option<usize> {
    row.checked_sub(KEEP_ROW + 1)
}

/// Whether an apply left something to see to: a commit with a conflict it did not have, or
/// a stale working copy.
fn needs_attention(rewrite: &Rewrite) -> bool {
    rewrite.stale || rewrite.rewritten.iter().any(|effect| !effect.gained().is_empty())
}

/// A listing handed to the window is a listing, not an apply.
const LISTED: bool = false;

/// What the absorb window opens with: the paths and `--into` it lists with, the settings
/// whose font and colours show the hunks' lines, and the user's jj config.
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
    /// Each hunk's destination, by index into the listing's destinations; none to keep it.
    chosen: Vec<Option<usize>>,
    selected: Option<usize>,
    /// The list is loading, or Apply is writing.
    busy: bool,
    /// What happened last: an apply, an undo, or an error.
    note: Option<Note>,
    /// The operation Apply last wrote on, for Undo; none once undone.
    applied_at: Option<String>,
    /// The hunks' lines: their font, and their tones by side.
    typography: Typography,
    palette: Palette,
    /// The focus of the hunks' list and the commits', which each take the list keys.
    hunks_focus: FocusHandle,
    commits_focus: FocusHandle,
    hunks_scroll: ScrollHandle,
    commits_scroll: ScrollHandle,
    /// The commit row the keys are on while the commits hold the focus ([`commit_row`]).
    highlighted: Option<usize>,
    /// The diff window open on a hunk.
    open: Option<AnyWindowHandle>,
    /// A hunk's file is loading for its diff window, or the window is opening.
    loading: bool,
}

/// A hunk's file for the diff window, loaded off the UI thread, and the repository its line
/// origins read.
struct Loaded {
    file: AbsorbedFile,
    repo: RunRepository,
    /// The file's path from the repository's root.
    shown: String,
    /// The hunk's lines in the parents and in `@`.
    lines: [Range<usize>; 2],
}

/// Open the absorb window on `start`, take over the app's [`crate::Finish`] so each diff
/// window it opens comes back to it, and list the hunks. `report` takes what Apply and Undo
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
        move |hunks_focus, cx| {
            let typography = start.settings.typography.clone();
            let palette = Palette::new(&start.settings.colours);
            AbsorbWindow {
                start,
                report: Box::new(report),
                close: tool_window::Close::new(exit),
                fit: Fit::default(),
                listed: None,
                chosen: Vec::new(),
                selected: None,
                busy: false,
                note: None,
                applied_at: None,
                typography,
                palette,
                hunks_focus,
                commits_focus: cx.focus_handle(),
                hunks_scroll: ScrollHandle::new(),
                commits_scroll: ScrollHandle::new(),
                highlighted: None,
                open: None,
                loading: false,
            }
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
        tool_window::on_finish(view, |view, _, cx| AbsorbWindow::compared(view, cx), cx);
        view.update(cx, |this, cx| match this.start.listed.take() {
            Some(listed) => this.ran(Ok(listed), LISTED, cx),
            None => this.refresh(cx),
        });
    })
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

    /// Each hunk's chosen commit, by full ID; none where it stays in the working copy.
    #[must_use]
    pub fn targets(&self) -> Vec<Option<&str>> {
        let destinations = self.destinations();
        self.chosen
            .iter()
            .map(|d| d.and_then(|d| destinations.get(d)).map(|d| d.id.as_str()))
            .collect()
    }

    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// List the hunks again, off the UI thread; the choices start over from the listing.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.run(Vec::new(), false, None, cx);
    }

    /// Whether Apply has a hunk to move, and no listing or write runs.
    fn can_apply(&self) -> bool {
        !self.busy && self.chosen.iter().any(Option::is_some)
    }

    /// Write each hunk's choice, checked against the listing's operation, off the UI thread.
    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(listed) = &self.listed else {
            return;
        };
        if !self.can_apply() {
            return;
        }
        let operation = listed.operation.clone();
        let choices = self
            .chosen
            .iter()
            .enumerate()
            .map(|(index, chosen)| {
                let hunk = index + 1;
                match chosen.and_then(|d| listed.destinations.get(d)) {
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
            (Ok(absorbed), Some(_)) if !needs_attention(&absorbed.rewrite) => self.finish(cx),
            (Ok(absorbed), Some(note)) => {
                self.applied_at = Some(absorbed.rewrite.operation);
                self.note = Some(Note::Warning(note.into()));
                // The working copy lost the moved hunks: list what is left.
                self.refresh(cx);
            }
            (Ok(listed), None) => {
                self.chosen = listed
                    .hunks
                    .iter()
                    .map(|hunk| {
                        let target = hunk.target()?;
                        listed.destinations.iter().position(|d| &d.change == target)
                    })
                    .collect();
                self.selected = None;
                self.highlighted = None;
                self.listed = Some(listed);
            }
            (Err(error), _) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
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

    /// Apply is done: end the run, with the diff window open on a hunk.
    fn finish(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.open.take() {
            tool_window::remove(window, cx);
        }
        self.close_requested(cx);
    }

    fn select(&mut self, hunk: usize, cx: &mut Context<Self>) {
        self.selected = Some(hunk);
        self.highlighted = None;
        cx.notify();
    }

    /// Send the selected hunk into `destination`, or keep it with none; then select the
    /// next hunk.
    fn choose(&mut self, destination: Option<usize>, cx: &mut Context<Self>) {
        let Some(hunk) = self.selected else {
            return;
        };
        let Some(chosen) = self.chosen.get_mut(hunk) else {
            return;
        };
        *chosen = destination;
        if hunk + 1 < self.chosen.len() {
            self.selected = Some(hunk + 1);
        }
        cx.notify();
    }

    /// Open hunk `hunk`'s file in the diff window, loaded off the UI thread. While a diff
    /// window is open, bring it forward instead.
    fn open_diff(&mut self, hunk: usize, cx: &mut Context<Self>) {
        if tool_window::raise(self.open, cx) || self.loading {
            return;
        }
        let Some((listed, hunk)) =
            self.listed.as_ref().and_then(|listed| Some((listed, listed.hunks.get(hunk)?)))
        else {
            return;
        };
        self.loading = true;
        let (at, path) = (listed.at.clone(), hunk.path.clone());
        let lines = [hunk.left.clone(), hunk.right.clone()];
        let (cwd, discovery) = (self.start.cwd.clone(), self.start.discovery.clone());
        let loaded = cx.background_spawn(async move {
            let mut repo = discovery.find([cwd.as_path()]);
            let file = merge_session::native::load_absorbed(&mut repo, &at, &path)?;
            Ok::<_, NativeError>(Loaded { file, repo, shown: path.into_string(), lines })
        });
        tool_window::receive(loaded, Self::arrived, cx);
        cx.notify();
    }

    fn arrived(&mut self, loaded: Result<Loaded, NativeError>, cx: &mut Context<Self>) {
        self.loading = false;
        if self.end_if_closing(cx) {
            if let Err(error) = &loaded {
                tracing::warn!(%error, "a hunk's file failed to load as the window closed");
            }
            return;
        }
        let Loaded { file, repo, shown, lines } = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.note = Some(Note::failed(&error));
                return cx.notify();
            }
        };
        let AbsorbedFile { parents, at, path, current } = file;
        let left = DiffFile::revision(parents, PARENTS_TITLE);
        let right = match at {
            Some(text) => DiffFile::revision(text, AT_TITLE),
            None => DiffFile::revision(Text::from_utf8(String::new()), strings::no_file(AT_TITLE)),
        };
        // The lookup describes the working copy's commit, so it fits the listed one only
        // while they are the same.
        let origins =
            current.then(|| DiffLookup::Native { path, rev: None, repo: Handoff::new(repo) });
        let base = self.start.settings.clone();
        // Absorb compares lines whole: a setting that ignores whitespace would hide a hunk.
        let options = DiffOptions {
            algorithm: base.diff_options.algorithm,
            intraline: base.diff_options.intraline,
            ..DiffOptions::default()
        };
        let settings = DiffSettings {
            watch: false,
            open_at: Some(lines),
            ..crate::run::diff_settings(Some(shown), options, base, origins, Some(RepoKind::Jj))
        };
        self.loading = true;
        let opening = diff_window::open(left, right, settings, cx);
        tool_window::receive(opening, Self::opened, cx);
        cx.notify();
    }

    /// The diff window opened, or did not. While this window closes, the diff window closes
    /// with it.
    fn opened(
        &mut self,
        opened: Result<(AnyWindowHandle, Entity<DiffWindow>), OpenError>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        let Some(opened) = self.close.settle_child(opened, self.busy(), ExitCode::Resolved, cx)
        else {
            return;
        };
        match opened {
            Ok((window, _)) => {
                self.open = Some(window);
                self.note = None;
            }
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// The open diff window finished: close it. It wrote nothing, so the list and the
    /// choices stay.
    fn compared(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.open.take() {
            tool_window::remove(window, cx);
        }
    }

    /// Whether the window may close: not while a diff window is open, which comes forward
    /// instead. Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(self.open, self.busy(), ExitCode::Resolved, cx)
    }

    /// A listing, Apply or a load runs off the UI thread.
    fn busy(&self) -> bool {
        self.busy || self.loading
    }

    /// End the run when a close waits and no job runs.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), ExitCode::Resolved, cx)
    }

    /// A click on hunk `hunk` selects it; a double click also opens it.
    fn clicked(&mut self, hunk: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        self.select(hunk, cx);
        if event.click_count() == DOUBLE_CLICK {
            self.open_diff(hunk, cx);
        }
    }

    fn open_selected(&mut self, _: &OpenDiff, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(hunk) = self.selected {
            self.open_diff(hunk, cx);
        }
    }

    /// The icon button that opens hunk `hunk` in the diff window.
    fn diff_button(hunk: usize, cx: &Context<Self>) -> AnyElement {
        let button = Button::new(diff_id(hunk))
            .ghost()
            .small()
            .icon(DIFF_ICON)
            .accessibility_label(strings::absorb_open_diff())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // The row would take the click too.
                cx.stop_propagation();
                this.hunks_focus.focus(window, cx);
                this.select(hunk, cx);
                this.open_diff(hunk, cx);
            }));
        let tip = tooltip::build_with_action(
            strings::absorb_open_diff(),
            Box::new(OpenDiff),
            HUNKS_CONTEXT,
        );
        tooltip::wrap(diff_id(hunk), button, tip).into_any_element()
    }

    /// The commit rows: `@`, then each destination.
    fn commit_rows(&self) -> usize {
        self.destinations().len() + 1
    }

    fn select_next_hunk(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step_hunk(pick_list::next, cx);
    }

    fn select_previous_hunk(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.step_hunk(pick_list::previous, cx);
    }

    fn step_hunk(
        &mut self,
        step: fn(Option<usize>, usize) -> Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.selected = step(self.selected, self.hunks().len());
        if let Some(hunk) = self.selected {
            self.hunks_scroll.scroll_to_item(hunk);
        }
        cx.notify();
    }

    /// Move to the commits, on the row of the selected hunk's choice.
    fn enter_commits(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chosen) = self.selected.and_then(|hunk| self.chosen.get(hunk)) else {
            return;
        };
        let row = commit_row(*chosen);
        self.highlighted = Some(row);
        self.commits_scroll.scroll_to_item(row);
        self.commits_focus.focus(window, cx);
        cx.notify();
    }

    fn select_next_commit(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step_commit(pick_list::next, cx);
    }

    fn select_previous_commit(
        &mut self,
        _: &SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_commit(pick_list::previous, cx);
    }

    fn step_commit(
        &mut self,
        step: fn(Option<usize>, usize) -> Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.highlighted = step(self.highlighted, self.commit_rows());
        if let Some(row) = self.highlighted {
            self.commits_scroll.scroll_to_item(row);
        }
        cx.notify();
    }

    /// Send the selected hunk to the highlighted row and go back to the hunks.
    fn choose_highlighted(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.highlighted else {
            return;
        };
        self.choose(choice_on(row), cx);
        self.leave_commits(&Leave, window, cx);
    }

    fn leave_commits(&mut self, _: &Leave, window: &mut Window, cx: &mut Context<Self>) {
        self.highlighted = None;
        self.hunks_focus.focus(window, cx);
        cx.notify();
    }

    fn render_hunks(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        let theme = cx.theme();
        let font = self.typography.font.clone().unwrap_or_else(|| theme.mono_font_family.clone());
        let tones = self.palette.tones(theme.is_dark());
        let (size, line_height) = (self.typography.size, self.typography.line_height());
        let destinations = self.destinations();
        self.hunks().iter().zip(&self.chosen).enumerate().map(move |(h, (hunk, chosen))| {
            let target = chosen.and_then(|d| destinations.get(d));
            let state = State { selected: self.selected == Some(h), ..State::default() };
            let lines = strings::absorb_lines(hunk)
                .into_iter()
                .map(|(side, line)| div().px_2().bg(tones.band(tone(side))).truncate().child(line));
            v_flex()
                .pb_2()
                .child(
                    pick_list::row_with(
                        hunk_id(h),
                        &strings::absorb_hunk(hunk, target),
                        state,
                        Some(Self::diff_button(h, cx)),
                        cx,
                    )
                    .on_click(cx.listener(
                        move |this, event: &ClickEvent, _, cx| {
                            this.clicked(h, event, cx);
                        },
                    )),
                )
                .child(
                    div()
                        .id(lines_id(h))
                        .test_support()
                        .font_family(font.clone())
                        .text_size(size)
                        .line_height(line_height)
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            this.clicked(h, event, cx);
                        }))
                        .children(lines),
                )
        })
    }

    fn render_commits(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        let disabled = self.selected.is_none();
        let highlighted = self.highlighted;
        // Where the selected hunk goes now.
        let current = self.selected.and_then(|hunk| self.chosen.get(hunk)).copied();
        let state = move |choice| State {
            selected: highlighted == Some(commit_row(choice)),
            disabled,
            ..State::default()
        };
        let counts = |d: Option<usize>| self.chosen.iter().filter(|c| **c == d).count();
        // A listing rewrites nothing, so its target is the working-copy commit as it stands.
        let keep = self.listed.as_ref().map(|listed| {
            let content = strings::absorb_keep(&listed.rewrite.target, counts(None));
            let row = pick_list::row(KEEP_ID, &content, state(None), cx);
            pick_list::choice(row, current == Some(None), cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.choose(None, cx)))
        });
        let rows = self.destinations().iter().enumerate().map(move |(d, destination)| {
            let content = strings::absorb_destination(destination, counts(Some(d)));
            let row = pick_list::row(destination_id(d), &content, state(Some(d)), cx);
            pick_list::choice(row, current == Some(Some(d)), cx).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.choose(Some(d), cx);
                },
            ))
        });
        keep.into_iter().chain(rows)
    }
}

impl Render for AbsorbWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let summary =
            self.listed.is_some().then(|| strings::absorb_summary(self.hunks().len()).into());
        let empty = (self.hunks().is_empty() && self.listed.is_some())
            .then(|| pick_list::note(EMPTY_ID, strings::absorb_empty(), muted));
        let skipped = self.listed.iter().flat_map(|listed| &listed.skipped).enumerate().map(
            |(ix, (path, reason))| {
                let id = ElementId::Name(format!("{SKIPPED_ID}-{ix}").into());
                pick_list::note(id, strings::absorb_skipped(path.as_str(), reason), muted)
            },
        );
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.busy,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let apply =
            tool_window::write_button(APPLY_ID, strings::absorb_apply(), !self.can_apply(), cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply(cx)));
        let undo = self.applied_at.is_some().then(|| {
            tool_window::button(UNDO_ID, strings::absorb_undo(), self.busy, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo(cx)))
        });
        let buttons = std::iter::once(refresh.into_any_element())
            .chain(undo.map(IntoElement::into_any_element))
            .chain([apply.into_any_element()])
            .collect::<Vec<_>>();
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, strings::absorb_title(), window, cx, move |_, cx| {
            this.update(cx, AbsorbWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(SUMMARY_ID, summary, buttons, cx))
        .children(tool_window::status(NOTE_ID, self.note.as_ref(), cx))
        .child(
            tool_window::body()
                .child(
                    pick_list::list(HUNKS_ID, &self.hunks_focus, &self.hunks_scroll)
                        .key_context(hunks_context())
                        .flex_1()
                        .min_w_0()
                        .on_action(cx.listener(Self::select_next_hunk))
                        .on_action(cx.listener(Self::select_previous_hunk))
                        .on_action(cx.listener(Self::enter_commits))
                        .on_action(cx.listener(Self::open_selected))
                        .children(self.render_hunks(cx))
                        .children(empty)
                        .children(skipped),
                )
                .child(
                    pick_list::list(COMMITS_ID, &self.commits_focus, &self.commits_scroll)
                        .w(COMMITS_WIDTH)
                        .border_l_1()
                        .border_color(border)
                        .on_action(cx.listener(Self::select_next_commit))
                        .on_action(cx.listener(Self::select_previous_commit))
                        .on_action(cx.listener(Self::choose_highlighted))
                        .on_action(cx.listener(Self::leave_commits))
                        .children(self.render_commits(cx)),
                ),
        )
    }
}
