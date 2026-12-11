//! The absorb window (spec §7.5.3): the working copy's hunks against its parents, each with
//! the commit it goes into, beside the commits a hunk may go into. Click a hunk, then a
//! commit or `@`, the working copy, to send it there or keep it; the next hunk is then selected.
//! From the keys: ↑ and ↓ select a hunk, Enter moves to the commits, on the one the hunk
//! goes into; there ↑ and ↓ move, Enter sends the hunk and comes back, Escape comes back.
//! Apply writes the choices as `absorb --apply --listed-at` does and lists the hunks
//! again. Escape in the hunks, Cancel or closing the window ends the run with 0.

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, ElementId, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, ScrollHandle, Styled as _,
    TestSupportExt as _, Window, div, px,
};
use merge_session::jj_native::{AbsorbHunk, Absorbed, Destination, HunkChoice};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use merge_view::diff::tone;

use crate::decorations::Fit;
use crate::pick_list::{self, Activate, Leave, SelectNext, SelectPrevious, State};
use crate::tones::Palette;
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, Typography, strings};

/// The element ids tests look up.
pub const APPLY_ID: &str = "absorb-apply";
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

/// The window's size: hunks and their lines beside the commits.
const WINDOW_WIDTH: Pixels = px(900.);
const WINDOW_HEIGHT: Pixels = px(600.);
/// The commits' column, beside the hunks.
const COMMITS_WIDTH: Pixels = px(300.);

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
    close: tool_window::Close,
    fit: Fit,
    /// The last listing; none before the first lands.
    listed: Option<Absorbed>,
    /// Each hunk's destination, by index into the listing's destinations; none to keep it.
    chosen: Vec<Option<usize>>,
    selected: Option<usize>,
    /// The list is loading, or Apply is writing.
    busy: bool,
    /// What happened last: an apply, or an error.
    note: Option<Note>,
    /// The hunks' lines: their font, and their tones by side.
    typography: Typography,
    palette: Palette,
    /// The focus of the hunks' list and the commits', which each take the list keys.
    hunks_focus: FocusHandle,
    commits_focus: FocusHandle,
    hunks_scroll: ScrollHandle,
    commits_scroll: ScrollHandle,
    /// The commit row the keys are on while the commits hold the focus: an index into the
    /// destinations, or one past them for `@`.
    highlighted: Option<usize>,
}

/// Open the absorb window on `start` and list the hunks. `exit` ends the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: AbsorbStart,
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
                close: tool_window::Close::new(exit),
                fit: Fit::default(),
                listed: None,
                chosen: Vec::new(),
                selected: None,
                busy: false,
                note: None,
                typography,
                palette,
                hunks_focus,
                commits_focus: cx.focus_handle(),
                hunks_scroll: ScrollHandle::new(),
                commits_scroll: ScrollHandle::new(),
                highlighted: None,
            }
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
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

    /// Write each hunk's choice, checked against the listing's operation, off the UI thread.
    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(listed) = &self.listed else {
            return;
        };
        if self.busy {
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
        if self.close.finish_if_ready(self.busy, ExitCode::Resolved, cx) {
            if let Err(error) = &ran {
                tracing::warn!(%error, "absorb failed as the window closed; the run ends anyway");
            }
            return;
        }
        match ran {
            Ok(absorbed) if applied => {
                self.note = Some(Note::Outcome(strings::absorb_note(&absorbed).into()));
                // The working copy lost the moved hunks: list what is left.
                self.refresh(cx);
            }
            Ok(listed) => {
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
            Err(error) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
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

    /// Closing ends the run with 0.
    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(None, self.busy, ExitCode::Resolved, cx)
    }

    /// The commit rows: each destination, then `@`.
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
        let row = chosen.unwrap_or(self.destinations().len());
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
        let destination = (row < self.destinations().len()).then_some(row);
        self.choose(destination, cx);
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
                    pick_list::row(hunk_id(h), &strings::absorb_hunk(hunk, target), state, cx)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.select(h, cx);
                        })),
                )
                .child(
                    div()
                        .id(lines_id(h))
                        .test_support()
                        .font_family(font.clone())
                        .text_size(size)
                        .line_height(line_height)
                        .children(lines),
                )
        })
    }

    fn render_commits(&self, cx: &mut Context<Self>) -> impl Iterator<Item = impl IntoElement> {
        let disabled = self.selected.is_none();
        let highlighted = self.highlighted;
        let state =
            move |row| State { selected: highlighted == Some(row), disabled, ..State::default() };
        let counts = |d: Option<usize>| self.chosen.iter().filter(|c| **c == d).count();
        let keep_row = self.destinations().len();
        // A listing rewrites nothing, so its target is the working-copy commit as it stands.
        let keep = self.listed.as_ref().map(|listed| {
            let content = strings::absorb_keep(&listed.rewrite.target, counts(None));
            pick_list::row(KEEP_ID, &content, state(keep_row), cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.choose(None, cx)))
        });
        let rows = self.destinations().iter().enumerate().map(move |(d, destination)| {
            let content = strings::absorb_destination(destination, counts(Some(d)));
            pick_list::row(destination_id(d), &content, state(d), cx).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.choose(Some(d), cx);
                },
            ))
        });
        rows.chain(keep)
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
        let refresh = tool_window::refresh_button(REFRESH_ID, self.busy, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)));
        let apply = tool_window::write_button(
            APPLY_ID,
            strings::absorb_apply(),
            self.busy || self.hunks().is_empty(),
            cx,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply(cx)));
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, strings::absorb_title(), window, cx, move |_, cx| {
            this.update(cx, AbsorbWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(SUMMARY_ID, summary, vec![refresh, apply], cx))
        .children(tool_window::status(NOTE_ID, self.note.as_ref(), cx))
        .child(
            tool_window::body()
                .child(
                    pick_list::list(HUNKS_ID, &self.hunks_focus, &self.hunks_scroll)
                        .flex_1()
                        .min_w_0()
                        .on_action(cx.listener(Self::select_next_hunk))
                        .on_action(cx.listener(Self::select_previous_hunk))
                        .on_action(cx.listener(Self::enter_commits))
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
