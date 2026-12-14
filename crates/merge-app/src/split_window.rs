//! The split window (spec §7.5.6): the files of `@` at the left, the diff panes of the current
//! file in the middle, and `@` with the new commits at the right. At the start every change
//! stays in `@`, and there is one new commit.
//! Each change of the file has a mark in the panes' gutter and a dot in the file list, in the
//! colour of its commit, and the outline of the commit column marks the commit of the current
//! change. A click on a commit puts the caret in its description. A click on a dot or a mark
//! sends its change to the next commit, and from the last commit back to `@`. The menu of a
//! change in the `@` pane sends it to a commit or keeps it. From the keys: Next and Previous
//! Difference go to the next and previous change, across files. 1 to 9 send the current change
//! to that commit and go to the next change. 0 keeps it in `@`. With Shift, the digits route
//! every change of the current file. The menu of a file row does the same for that file.
//! The placement button puts the new commits under `@`, in a chain, or beside it on its
//! parents. The footer shows the result. Done writes the choices as `split --apply
//! --listed-at` does, reports them and ends the run. Save writes them the same way, then lists
//! the changes that stay in `@` again, with one empty new commit. The commits it wrote show
//! under the new commits, with their change IDs, and take no more changes. Done and Save are
//! off while a commit takes no change or has no description. After a Save, with no change sent
//! to a commit, Done ends the run and writes nothing. Cancel or closing the window ends the
//! run with 0.

use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, v_flex};
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle,
    Focusable as _, Hsla, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _,
    Pixels, Render, ScrollHandle, SharedString, Styled as _, Subscription, Task, Window, actions,
    div, hsla, px,
};
use merge_config::settings::{Colour, Colours, Themed};
use merge_core::diff::DiffOptions;
use merge_core::diff2::Side;
use merge_core::text::Text;
use merge_session::jj_native::{ChangeKind, Placement, Split, SplitChange, SplitRequest};
use merge_session::native::{AbsorbedFile, NativeError};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use vcs::{ChangeInfo, RepoKind};

use crate::decorations::Fit;
use crate::diff_window::{
    self, ChangePicked, Chrome, DiffFile, DiffSettings, DiffWindow, LineMark, MarkClicked,
};
use crate::file_list::{Dot, FileEvent, FileList};
use crate::pick_list::{self, State};
use crate::strings::SplitBlock;
use crate::tool_window::{self, Note};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, NextDifference, PreviousDifference, strings, tooltip};

actions!(
    split_window,
    [
        KeepChange,
        SendTo1,
        SendTo2,
        SendTo3,
        SendTo4,
        SendTo5,
        SendTo6,
        SendTo7,
        SendTo8,
        SendTo9,
        KeepFile,
        SendFileTo1,
        SendFileTo2,
        SendFileTo3,
        SendFileTo4,
        SendFileTo5,
        SendFileTo6,
        SendFileTo7,
        SendFileTo8,
        SendFileTo9,
        WriteSplit
    ]
);

/// The key context of the files and the panes, where the keys route the current change.
pub(crate) const CHANGES_CONTEXT: &str = "SplitChanges";

const ENTER: &str = "enter";
const CHANGES_LIST_CONTEXT: &str = "SplitChanges > PickList";
const CHANGES_PANE_CONTEXT: &str = "SplitChanges > Input";

/// Bind the keys that route the current change: 1 to 9 send it to that commit, 0 keeps it.
/// With Shift they route every change of its file.
pub(crate) fn init(cx: &mut App) {
    let context = Some(CHANGES_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("0", KeepChange, context),
        KeyBinding::new("1", SendTo1, context),
        KeyBinding::new("2", SendTo2, context),
        KeyBinding::new("3", SendTo3, context),
        KeyBinding::new("4", SendTo4, context),
        KeyBinding::new("5", SendTo5, context),
        KeyBinding::new("6", SendTo6, context),
        KeyBinding::new("7", SendTo7, context),
        KeyBinding::new("8", SendTo8, context),
        KeyBinding::new("9", SendTo9, context),
        KeyBinding::new("shift-0", KeepFile, context),
        KeyBinding::new("shift-1", SendFileTo1, context),
        KeyBinding::new("shift-2", SendFileTo2, context),
        KeyBinding::new("shift-3", SendFileTo3, context),
        KeyBinding::new("shift-4", SendFileTo4, context),
        KeyBinding::new("shift-5", SendFileTo5, context),
        KeyBinding::new("shift-6", SendFileTo6, context),
        KeyBinding::new("shift-7", SendFileTo7, context),
        KeyBinding::new("shift-8", SendFileTo8, context),
        KeyBinding::new("shift-9", SendFileTo9, context),
        // Enter takes the default action, Split, also from the file list and the panes,
        // whose own contexts bind Enter.
        KeyBinding::new(ENTER, WriteSplit, context),
        KeyBinding::new(ENTER, WriteSplit, Some(CHANGES_LIST_CONTEXT)),
        KeyBinding::new(ENTER, WriteSplit, Some(CHANGES_PANE_CONTEXT)),
    ]);
}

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
pub const PANES_NOTE_ID: &str = "split-panes-note";
const COMMITS_ID: &str = "split-commits";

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
/// The commits' column, beside the panes.
const COMMITS_WIDTH: Pixels = px(300.);
/// The most new commits: one for each digit key.
const MOST_COMMITS: usize = 9;

/// An item of the menu of a change: a commit or `@`, and whether the change goes there.
pub struct ChangeChoice {
    pub label: SharedString,
    pub checked: bool,
    action: Box<dyn Action>,
}

/// The action that sends the current change to new commit `commit`, for 1 to 9.
fn send_action(commit: usize) -> Option<Box<dyn Action>> {
    let action: Box<dyn Action> = match commit {
        1 => Box::new(SendTo1),
        2 => Box::new(SendTo2),
        3 => Box::new(SendTo3),
        4 => Box::new(SendTo4),
        5 => Box::new(SendTo5),
        6 => Box::new(SendTo6),
        7 => Box::new(SendTo7),
        8 => Box::new(SendTo8),
        9 => Box::new(SendTo9),
        _ => return None,
    };
    Some(action)
}
/// The space under a commit's row round its description field.
const FIELD_INSET: Pixels = px(8.);
/// The titles of the panes: the parents of `@`, and `@`.
const PARENTS_TITLE: &str = "@-";
const AT_TITLE: &str = "@";
/// The label of a mark of a change that stays in `@`.
const STAYS_MARK: &str = "@";
/// With one new commit, the marks are a toggle: a change in the commit is filled, one that
/// stays in `@` is hollow, as jj marks a commit.
const CHOSEN_MARK: &str = "●";
const UNCHOSEN_MARK: &str = "○";

/// The colour of each new commit, commit 1 first, on its marks, dots and row. The theme has
/// no series of nine colours, so these are fixed hues at one saturation and lightness, each
/// 3:1 or more against white and against the dark theme's background.
pub const COMMIT_COLOURS: [Hsla; MOST_COMMITS] = [
    hsla(220. / 360., 0.70, 0.50, 1.),
    hsla(25. / 360., 0.85, 0.48, 1.),
    hsla(270. / 360., 0.60, 0.55, 1.),
    hsla(175. / 360., 0.70, 0.36, 1.),
    hsla(330. / 360., 0.65, 0.50, 1.),
    hsla(70. / 360., 0.60, 0.35, 1.),
    hsla(45. / 360., 0.85, 0.40, 1.),
    hsla(300. / 360., 0.55, 0.45, 1.),
    hsla(195. / 360., 0.80, 0.40, 1.),
];

/// A listing handed to the window is a listing, not a write.
const LISTED: bool = false;

/// What the split window opens with: the paths it lists, the settings of its panes, and the
/// user's jj config.
pub struct SplitStart {
    pub cwd: PathBuf,
    pub paths: Vec<PathBuf>,
    /// The changes listed before the window opened, shown first; none to list them.
    pub listed: Option<Split>,
    pub settings: WindowSettings,
    pub discovery: Discovery,
}

/// A listed file: its changes, by index into the listing's.
struct File {
    changes: Range<usize>,
}

/// The panes of one file.
enum Panes {
    Unloaded,
    /// The load in flight. A new listing drops it, so it cannot land on another file.
    Loading {
        _load: Task<()>,
    },
    Shown {
        diff: Entity<DiffWindow>,
        _clicks: [Subscription; 2],
    },
    /// Why the file has no panes, such as a file that is not text.
    Failed(SharedString),
}

pub struct SplitWindow {
    start: SplitStart,
    /// Takes what Split did.
    report: Box<dyn Fn(&str)>,
    close: tool_window::Close,
    fit: Fit,
    /// The last listing; none before the first lands.
    listed: Option<Split>,
    files: Vec<File>,
    /// Each file's panes, made when the file first shows.
    panes: Vec<Panes>,
    file_list: Option<(Entity<FileList>, Subscription)>,
    /// Each change's commit, from 1; none to keep it in `@`.
    targets: Vec<Option<usize>>,
    /// The change the keys route, and whose file the panes show.
    current: Option<usize>,
    /// The panes bring the current change into view once its file has its panes.
    reveal_due: bool,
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
    let title = strings::split_title(start.listed.as_ref().map(|listed| &listed.at));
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
            files: Vec::new(),
            panes: Vec::new(),
            file_list: None,
            targets: Vec::new(),
            current: None,
            reveal_due: false,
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

/// The files of `changes`, which come in path order.
fn files(changes: &[SplitChange]) -> Vec<File> {
    changes.chunk_by(|a, b| a.path == b.path).fold(Vec::new(), |mut files, run| {
        let start = files.last().map_or(0, |file: &File| file.changes.end);
        files.push(File { changes: start..start + run.len() });
        files
    })
}

/// The lines of `change` in each pane, left then right, in a file whose panes hold `lines`
/// lines; none for a change that holds no lines, such as a mode change.
fn change_lines(change: &SplitChange, lines: [usize; 2]) -> Option<[Range<usize>; 2]> {
    match (change.kind, &change.left, &change.right) {
        (ChangeKind::Hunk, Some(left), Some(right)) => Some([left.clone(), right.clone()]),
        (ChangeKind::Added, ..) => Some([0..0, 0..lines[1]]),
        (ChangeKind::Deleted, ..) => Some([0..lines[0], 0..0]),
        _ => None,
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
    pub fn targets(&self) -> &[Option<usize>] {
        &self.targets
    }

    /// The change the keys route, from 0.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// The diff view of the file the panes show, once it has loaded.
    #[must_use]
    pub fn shown_diff(&self) -> Option<&Entity<DiffWindow>> {
        match self.shown().and_then(|file| self.panes.get(file)) {
            Some(Panes::Shown { diff, .. }) => Some(diff),
            _ => None,
        }
    }

    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(Note::text)
    }

    /// The file of the current change.
    fn shown(&self) -> Option<usize> {
        let change = self.current?;
        self.files.iter().position(|file| file.changes.contains(&change))
    }

    /// List the changes again, off the UI thread; every change starts in `@` again.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.busy {
            self.run(Vec::new(), Vec::new(), false, None, cx);
        }
    }

    /// The descriptions typed, commit 1 first, without the space at their ends.
    fn typed(&self, cx: &App) -> Vec<String> {
        self.descriptions.iter().map(|field| field.read(cx).value().trim().to_owned()).collect()
    }

    /// The number of changes that go into `commit`, or stay in `@` for none.
    fn count(&self, commit: Option<usize>) -> usize {
        self.targets.iter().filter(|to| **to == commit).count()
    }

    /// Whether Split has what it writes: each commit takes a change and has a description,
    /// and no listing or write runs.
    fn can_split(&self, cx: &App) -> bool {
        !self.busy && self.listed.is_some() && self.blocker(cx).is_none()
    }

    /// Whether Done closes without a write: Save wrote commits, and no change goes to a
    /// commit now.
    fn finishes_unwritten(&self) -> bool {
        !self.saved.is_empty() && self.targets.iter().all(Option::is_none)
    }

    /// Whether Done can end the work: with nothing left to write after a Save, or as Split.
    fn can_finish(&self, cx: &App) -> bool {
        !self.busy && self.listed.is_some() && (self.finishes_unwritten() || self.can_split(cx))
    }

    /// The first commit that has no change or no description, and what it lacks.
    fn blocker(&self, cx: &App) -> Option<(usize, SplitBlock)> {
        let typed = self.typed(cx);
        (1..=self.commits).find_map(|commit| {
            if self.count(Some(commit)) == 0 {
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
        if close && !self.busy && self.finishes_unwritten() {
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
        let to = self
            .targets
            .iter()
            .enumerate()
            .filter_map(|(index, to)| to.map(|commit| (index + 1, commit)))
            .collect();
        let commits = self.typed(cx);
        self.close_after_write = close;
        self.run(commits, to, true, Some(operation), cx);
    }

    /// `split` with `commits` and `to`, writing when `apply` holds, then [`Self::ran`].
    fn run(
        &mut self,
        commits: Vec<String>,
        to: Vec<(usize, usize)>,
        apply: bool,
        listed_at: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        let SplitStart { cwd, paths, discovery, .. } = &self.start;
        let (cwd, paths, discovery) = (cwd.clone(), paths.clone(), discovery.clone());
        let placement = self.placement;
        let ran = cx.background_spawn(async move {
            let request = SplitRequest {
                paths: &[],
                commits: &commits,
                to: &to,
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
            let moved = split.changes.iter().filter(|change| change.to.is_some()).count();
            strings::split_note(moved, split.commits.len(), split.rewrite.stale)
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
                self.keep_saved(&split);
                self.note = Some(Note::Outcome(note.into()));
                self.refresh(cx);
            }
            (Ok(listed), None) => self.listed(listed, cx),
            (Err(error), _) => self.note = Some(Note::failed(&error)),
        }
        cx.notify();
    }

    /// Keep the commits `split` wrote, for their rows, and start again from one empty commit.
    fn keep_saved(&mut self, split: &Split) {
        let changes =
            |commit| split.changes.iter().filter(|change| change.to == Some(commit)).count();
        // Commit 1 is the oldest; the rows go newest first.
        let written = split.commits.iter().enumerate().rev();
        let written: Vec<_> =
            written.map(|(ix, commit)| (commit.clone(), changes(ix + 1))).collect();
        self.saved.splice(0..0, written);
        self.commits = 1;
        self.descriptions.clear();
    }

    /// Show `listed`: every change in `@`, on the first change.
    fn listed(&mut self, listed: Split, cx: &mut Context<Self>) {
        self.files = files(&listed.changes);
        self.panes = self.files.iter().map(|_| Panes::Unloaded).collect();
        self.targets = vec![None; listed.changes.len()];
        self.current = (!listed.changes.is_empty()).then_some(0);
        self.reveal_due = true;
        if listed.has_children {
            self.placement = Placement::UnderWorkingCopy;
        }
        let rows = self
            .files
            .iter()
            .map(|file| {
                let kinds = listed.changes[file.changes.clone()].iter().map(|change| change.kind);
                strings::split_file(listed.changes[file.changes.start].path.as_str(), kinds)
            })
            .collect();
        let dots = self.dots(cx);
        let list = cx.new(|cx| FileList::routed(rows, dots, self.commits, cx));
        let subscription = cx.subscribe(&list, Self::file_event);
        self.file_list = Some((list, subscription));
        self.listed = Some(listed);
    }

    /// The colour of `to`'s marks: a commit's, or muted text for `@`.
    fn colour(to: Option<usize>, cx: &App) -> Hsla {
        to.and_then(|commit| COMMIT_COLOURS.get(commit - 1).copied())
            .unwrap_or(cx.theme().muted_foreground)
    }

    /// Each file's dots, one for each change, in the colour of its commit.
    fn dots(&self, cx: &App) -> Vec<Vec<Dot>> {
        self.files
            .iter()
            .map(|file| {
                file.changes
                    .clone()
                    .map(|change| Dot {
                        colour: Self::colour(self.targets[change], cx),
                        name: strings::split_dot(change + 1, self.targets[change]),
                    })
                    .collect()
            })
            .collect()
    }

    /// The marks of the shown file's changes, left then right.
    fn line_marks(&self, file: usize, lines: [usize; 2], cx: &App) -> [Vec<LineMark>; 2] {
        let marks = self.files[file].changes.clone().filter_map(|change| {
            let to = self.targets[change];
            let label: SharedString = match to {
                None if self.commits == 1 => UNCHOSEN_MARK.into(),
                None => STAYS_MARK.into(),
                Some(_) if self.commits == 1 => CHOSEN_MARK.into(),
                Some(commit) => commit.to_string().into(),
            };
            let colour = Self::colour(to, cx);
            Some((change_lines(&self.changes()[change], lines)?, label, colour, to.is_some()))
        });
        // The marks stand on the @ side, which holds the changes. A change in a commit takes
        // the commit's colour there. One in @ keeps the colour of what @ adds, and @- keeps
        // the colour of what @ removes.
        let at = marks
            .map(|([_, lines], label, colour, tint)| {
                // A number would read as a line number beside them: it stands on a badge.
                let badge = tint && self.commits > 1;
                LineMark { lines, label, colour, tint, badge }
            })
            .collect();
        [Vec::new(), at]
    }

    /// Show where each change goes: its dot, and its marks in the shown file's panes.
    fn show_targets(&self, cx: &mut Context<Self>) {
        if let Some((list, _)) = &self.file_list {
            let dots = self.dots(cx);
            list.update(cx, |list, cx| list.set_dots(dots, self.commits, cx));
        }
        let Some(file) = self.shown() else {
            return;
        };
        if let Some(Panes::Shown { diff, .. }) = self.panes.get(file) {
            let lines = Self::pane_lines(diff, cx);
            let marks = self.line_marks(file, lines, cx);
            diff.update(cx, |diff, cx| diff.set_line_marks(marks, cx));
        }
        cx.notify();
    }

    /// The number of lines in each pane of `diff`.
    fn pane_lines(diff: &Entity<DiffWindow>, cx: &App) -> [usize; 2] {
        let last = diff.read(cx).document().regions().last();
        [Side::Left, Side::Right].map(|side| last.map_or(0, |region| region.lines(side).end))
    }

    /// Make `change` current: select its file and bring it into view in the panes.
    fn go_to_change(&mut self, change: usize, window: &mut Window, cx: &mut Context<Self>) {
        if change >= self.targets.len() {
            return;
        }
        let before = self.shown();
        self.current = Some(change);
        let file = self.shown();
        if let (Some(file), Some((list, _))) = (file, &self.file_list)
            && before != Some(file)
        {
            list.update(cx, |list, cx| list.select(file, cx));
        }
        if before != file {
            self.show_targets(cx);
        }
        self.reveal_due = true;
        self.reveal(window, cx);
        cx.notify();
    }

    /// Bring the current change into view in the shown file's panes, once they have loaded.
    fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(change), Some(diff)) = (self.current, self.shown_diff().cloned()) else {
            return;
        };
        if !std::mem::take(&mut self.reveal_due) {
            return;
        }
        let lines = Self::pane_lines(&diff, cx);
        if let Some(lines) = change_lines(&self.changes()[change], lines) {
            diff.update(cx, |diff, cx| diff.go_to_lines(&lines, window, cx));
        }
    }

    /// Load the panes of file `file`, off the UI thread.
    fn load(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(listed) = &self.listed else {
            return;
        };
        let at = listed.at_id.clone();
        let path = listed.changes[self.files[file].changes.start].path.clone();
        let (cwd, discovery) = (self.start.cwd.clone(), self.start.discovery.clone());
        let loaded = cx.background_spawn(async move {
            let mut repo = discovery.find([cwd.as_path()]);
            merge_session::native::load_absorbed(&mut repo, &at, &path)
        });
        let landing = cx.spawn_in(window, async move |this, cx| {
            let loaded = loaded.await;
            crate::ignore_closed_view(
                this.update_in(cx, |this, window, cx| this.loaded(file, loaded, window, cx)),
            );
        });
        self.panes[file] = Panes::Loading { _load: landing };
    }

    fn loaded(
        &mut self,
        file: usize,
        loaded: Result<AbsorbedFile, NativeError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let AbsorbedFile { parents, at, .. } = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.panes[file] = Panes::Failed(Note::failed(&error).text().to_owned().into());
                return cx.notify();
            }
        };
        let [left_title, right_title] = self.pane_titles();
        let left = DiffFile::revision(parents, left_title);
        let right = match at {
            Some(text) => DiffFile::revision(text, right_title),
            None => {
                DiffFile::revision(Text::from_utf8(String::new()), strings::no_file(&right_title))
            }
        };
        let base = self.start.settings.clone();
        // The changes are whole lines: a setting that ignores whitespace would hide one.
        let options = DiffOptions {
            algorithm: base.diff_options.algorithm,
            intraline: base.diff_options.intraline,
            ..DiffOptions::default()
        };
        let title = Some(self.changes()[self.files[file].changes.start].path.to_string());
        let settings = DiffSettings {
            watch: false,
            chrome: Chrome::Embedded,
            layout: merge_config::settings::DiffLayout::SideBySide,
            ..crate::run::diff_settings(title, options, directed(base), None, Some(RepoKind::Jj))
        };
        let diff = diff_window::build(left, right, &settings, window, cx);
        let clicks = cx.subscribe(&diff, move |this, _, clicked: &MarkClicked, cx| {
            this.mark_clicked(file, *clicked, cx);
        });
        let picks = cx.subscribe(&diff, move |this, _, picked: &ChangePicked, cx| {
            // @- shows what @ removes: the changes are routed from @ alone.
            if picked.side == Side::Right {
                this.change_picked(file, &picked.lines, cx);
            }
        });
        let this = cx.weak_entity();
        let menu: diff_window::PaneMenu = Rc::new(move |menu, _, cx| match this.upgrade() {
            Some(view) => view.update(cx, |view, cx| view.change_menu(file, menu, cx)),
            None => menu,
        });
        diff.update(cx, |diff, _| diff.set_pane_menu(Side::Right, menu));
        self.panes[file] = Panes::Shown { diff, _clicks: [clicks, picks] };
        if self.shown() == Some(file) {
            self.show_targets(cx);
            self.reveal_due = true;
            self.reveal(window, cx);
        }
        cx.notify();
    }

    /// A click on a mark in file `file`'s panes sends the change it marks to its next commit.
    /// The panes' titles: the change IDs of the parents, and `@` with its change ID.
    fn pane_titles(&self) -> [String; 2] {
        let Some(listed) = &self.listed else {
            return [PARENTS_TITLE.to_owned(), AT_TITLE.to_owned()];
        };
        let id =
            |change: &ChangeInfo| change.change_id.clone().unwrap_or_else(|| change.commit.clone());
        let parents = listed.parents.iter().map(id).collect::<Vec<_>>().join(", ");
        let parents = if parents.is_empty() { PARENTS_TITLE.to_owned() } else { parents };
        [parents, format!("{AT_TITLE} {}", id(&listed.at))]
    }

    /// Make the change of `file` that shares lines with the picked region current.
    /// The change of `file` that has `lines`, the lines of a changed region in the panes.
    fn change_at(&self, file: usize, lines: &[Range<usize>; 2], cx: &App) -> Option<usize> {
        let Some(Panes::Shown { diff, .. }) = self.panes.get(file) else {
            return None;
        };
        let pane_lines = Self::pane_lines(diff, cx);
        let overlaps = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
        self.files[file].changes.clone().find(|&change| {
            change_lines(&self.changes()[change], pane_lines)
                .is_some_and(|ranges| ranges.iter().zip(lines).any(|(a, b)| overlaps(a, b)))
        })
    }

    /// The items of the menu of the current change.
    #[must_use]
    pub fn change_choices(&self) -> Vec<ChangeChoice> {
        self.current.map_or_default(|change| self.choices_for(change))
    }

    /// The items of the menu of `change`: each new commit, then `@`. The actions route the
    /// current change, which a right-click on `change` makes current.
    fn choices_for(&self, change: usize) -> Vec<ChangeChoice> {
        let target = self.targets.get(change).copied().flatten();
        let commits = (1..=self.commits).filter_map(|commit| {
            Some(ChangeChoice {
                label: strings::split_send_to(commit),
                checked: target == Some(commit),
                action: send_action(commit)?,
            })
        });
        let keep = ChangeChoice {
            label: strings::split_keep_in_working_copy(),
            checked: target.is_none(),
            action: Box::new(KeepChange),
        };
        commits.chain([keep]).collect()
    }

    /// The menu of a right-click in the `@` pane of `file`: empty outside a change. The change
    /// under the pointer becomes current, so the menu's actions route it.
    fn change_menu(&mut self, file: usize, menu: NativeMenu, cx: &mut Context<Self>) -> NativeMenu {
        let Some(Panes::Shown { diff, .. }) = self.panes.get(file) else {
            return menu;
        };
        let change = diff
            .read(cx)
            .changed_lines_at_menu(Side::Right, cx)
            .and_then(|lines| self.change_at(file, &lines, cx));
        let Some(change) = change else {
            return menu;
        };
        self.current = Some(change);
        cx.notify();
        let choices = self.choices_for(change);
        let last = choices.len() - 1;
        choices.into_iter().enumerate().fold(menu, |menu, (ix, choice)| {
            let menu = if ix == last && ix > 0 { menu.separator() } else { menu };
            menu.menu_with_check(choice.label, choice.checked, choice.action)
        })
    }

    fn change_picked(&mut self, file: usize, lines: &[Range<usize>; 2], cx: &mut Context<Self>) {
        let change = self.change_at(file, lines, cx);
        if change.is_some() && change != self.current {
            // No reveal: the change is on screen, and a reveal moves the caret off a selection.
            self.current = change;
            cx.notify();
        }
    }

    fn mark_clicked(&mut self, file: usize, clicked: MarkClicked, cx: &mut Context<Self>) {
        // The marks stand on the @ side alone.
        if clicked.side != Side::Right {
            return;
        }
        let Some(Panes::Shown { diff, .. }) = self.panes.get(file) else {
            return;
        };
        let lines = Self::pane_lines(diff, cx);
        let side = usize::from(clicked.side == Side::Right);
        let change = self.files[file].changes.clone().find(|&change| {
            change_lines(&self.changes()[change], lines).is_some_and(|ranges| {
                let lines = &ranges[side];
                // A change with no lines on the side is its gap above `start`.
                lines.contains(&clicked.line) || (lines.is_empty() && lines.start == clicked.line)
            })
        });
        if let Some(change) = change {
            self.cycle(change, cx);
        }
    }

    fn file_event(&mut self, _: Entity<FileList>, event: &FileEvent, cx: &mut Context<Self>) {
        match *event {
            FileEvent::Show(file) => {
                if let Some(first) = self.files.get(file).map(|file| file.changes.start) {
                    // The panes come into view on the next frame, which has the window.
                    self.current = Some(first);
                    self.reveal_due = true;
                    if let Some((list, _)) = &self.file_list {
                        list.update(cx, |list, cx| list.select(file, cx));
                    }
                    self.show_targets(cx);
                }
            }
            FileEvent::Route { file, change } => {
                if let Some(change) = self.files.get(file).map(|file| file.changes.start + change) {
                    self.cycle(change, cx);
                }
            }
            FileEvent::RouteFile { file, to } => self.route_file(file, to, cx),
            FileEvent::Enter | FileEvent::Toggle(_) | FileEvent::ToggleAll => {}
        }
    }

    /// Send `change` to the commit after its own, and from the last commit back to `@`.
    fn cycle(&mut self, change: usize, cx: &mut Context<Self>) {
        let Some(to) = self.targets.get_mut(change) else {
            return;
        };
        *to = match *to {
            None => Some(1),
            Some(commit) if commit < self.commits => Some(commit + 1),
            Some(_) => None,
        };
        self.show_targets(cx);
    }

    /// Send every change of row `file` into `commit`, or keep them in `@` with none. A commit
    /// that does not exist takes nothing.
    fn route_file(&mut self, file: usize, commit: Option<usize>, cx: &mut Context<Self>) {
        if commit.is_some_and(|commit| commit > self.commits) {
            return;
        }
        let Some(changes) = self.files.get(file).map(|file| file.changes.clone()) else {
            return;
        };
        self.targets[changes].fill(commit);
        self.show_targets(cx);
    }

    /// `route_file` on the file of the current change.
    fn route_shown(&mut self, commit: Option<usize>, cx: &mut Context<Self>) {
        if let Some(file) = self.shown() {
            self.route_file(file, commit, cx);
        }
    }

    /// Send the current change into `commit`, or keep it in `@` with none; then go to the
    /// next change. A commit that does not exist takes nothing.
    fn choose(&mut self, commit: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if commit.is_some_and(|commit| commit > self.commits) {
            return;
        }
        let Some(change) = self.current else {
            return;
        };
        self.targets[change] = commit;
        self.show_targets(cx);
        self.go_to_change(change + 1, window, cx);
    }

    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let next = self
            .current
            .and_then(|change| if forward { Some(change + 1) } else { change.checked_sub(1) });
        if let Some(change) = next {
            self.go_to_change(change, window, cx);
        }
    }

    fn add_commit(&mut self, cx: &mut Context<Self>) {
        if self.commits < MOST_COMMITS {
            self.commits += 1;
            // The marks change from the commit mark to numbers.
            self.show_targets(cx);
            cx.notify();
        }
    }

    /// Remove the last commit while it takes no change.
    fn remove_commit(&mut self, cx: &mut Context<Self>) {
        if self.commits > 1 && self.count(Some(self.commits)) == 0 {
            self.commits -= 1;
            self.descriptions.truncate(self.commits);
            self.show_targets(cx);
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
        if let Some(file) = self.shown()
            && matches!(self.panes.get(file), Some(Panes::Unloaded))
        {
            self.load(file, window, cx);
        }
    }

    /// The button on the last commit that removes it, while it takes no change.
    fn remove_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        (self.commits > 1 && self.count(Some(self.commits)) == 0).then(|| {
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
        let disabled = self.current.is_none();
        let current = self.current.and_then(|change| self.targets.get(change)).copied();
        let state = State { disabled, ..State::default() };
        let keep = self.listed.as_ref().map(|listed| {
            let row = pick_list::row(
                KEEP_ID,
                &strings::split_keep(&listed.at, self.count(None)),
                state,
                cx,
            );
            pick_list::choice(row, current == Some(None), cx).into_any_element()
        });
        let commits = self.descriptions.iter().take(self.commits).enumerate().map(|(ix, field)| {
            let commit = ix + 1;
            let content = strings::split_commit(commit, self.count(Some(commit)));
            let button = (commit == self.commits).then(|| self.remove_button(cx)).flatten();
            let colour = Self::colour(Some(commit), cx);
            let row = pick_list::row_with(commit_id(commit), &content, state, button, cx);
            let chosen = current == Some(Some(commit));
            let description = field.read(cx).focus_handle(cx);
            let row = pick_list::choice_in(row, chosen, colour)
                .on_click(move |_: &ClickEvent, window, cx| description.focus(window, cx));
            v_flex()
                .bg(colour
                    .opacity(self.start.settings.colours.band_opacity.get(cx.theme().is_dark())))
                .child(row)
                .child(
                    div().px(FIELD_INSET).pb(FIELD_INSET).child(
                        Input::new(field)
                            .id(description_id(commit))
                            .aria_label(strings::split_description(commit))
                            .small(),
                    ),
                )
                .into_any_element()
        });
        let saved = self.saved.iter().enumerate().map(|(ix, (commit, changes))| {
            let row = strings::split_saved(commit, *changes);
            let state = State { disabled: true, ..State::default() };
            pick_list::row(saved_id(ix), &row, state, cx).into_any_element()
        });
        keep.into_iter().chain(commits).chain(saved).collect()
    }

    /// The current change over the panes of its file, or why the file has none.
    fn render_middle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let current = self.current.map(|change| {
            let row = strings::split_change(&self.changes()[change], self.targets[change]);
            div()
                .flex_none()
                .border_b_1()
                .border_color(border)
                .p(pick_list::LIST_INSET)
                .child(pick_list::row(CURRENT_ID, &row, State::default(), cx))
        });
        let panes = match self.shown().and_then(|file| self.panes.get(file)) {
            Some(Panes::Shown { diff, .. }) => div().flex_1().min_h_0().child(diff.clone()),
            Some(Panes::Failed(reason)) => div()
                .flex_1()
                .p(pick_list::LIST_INSET)
                .child(pick_list::note(PANES_NOTE_ID, reason.clone(), muted)),
            _ => div().flex_1(),
        };
        v_flex().flex_1().min_w_0().h_full().children(current).child(panes)
    }
}

/// The colour of the `@-` pane: grey at the lightness of the tones (spec §6.4), so the side
/// that holds no choice reads as neutral beside the colours of the `@` side.
const BEFORE_GREY: Themed<Colour> =
    Themed { light: Colour::rgb(0x73_73_73), dark: Colour::rgb(0xa6_a6_a6) };

/// `base` with the panes in the colours of a split: `@-` in grey, and what `@` adds in the
/// resolved green.
fn directed(base: WindowSettings) -> WindowSettings {
    let colours = Colours { left: BEFORE_GREY, right: base.colours.resolved, ..base.colours };
    WindowSettings { colours, ..base }
}

impl SplitWindow {
    /// Bind on `root` the keys that step through the changes and route the current one.
    fn on_route_actions(root: gpui_kit::Div, cx: &mut Context<Self>) -> gpui_kit::Div {
        root.on_action(cx.listener(|this, _: &WriteSplit, _, cx| this.split(true, cx)))
            .on_action(cx.listener(|this, _: &NextDifference, window, cx| {
                this.step(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousDifference, window, cx| {
                this.step(false, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &KeepChange, window, cx| this.choose(None, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo1, window, cx| this.choose(Some(1), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo2, window, cx| this.choose(Some(2), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo3, window, cx| this.choose(Some(3), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo4, window, cx| this.choose(Some(4), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo5, window, cx| this.choose(Some(5), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo6, window, cx| this.choose(Some(6), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo7, window, cx| this.choose(Some(7), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo8, window, cx| this.choose(Some(8), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SendTo9, window, cx| this.choose(Some(9), window, cx)),
            )
            .on_action(cx.listener(|this, _: &KeepFile, _, cx| this.route_shown(None, cx)))
            .on_action(cx.listener(|this, _: &SendFileTo1, _, cx| this.route_shown(Some(1), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo2, _, cx| this.route_shown(Some(2), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo3, _, cx| this.route_shown(Some(3), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo4, _, cx| this.route_shown(Some(4), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo5, _, cx| this.route_shown(Some(5), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo6, _, cx| this.route_shown(Some(6), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo7, _, cx| this.route_shown(Some(7), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo8, _, cx| this.route_shown(Some(8), cx)))
            .on_action(cx.listener(|this, _: &SendFileTo9, _, cx| this.route_shown(Some(9), cx)))
    }
}

impl Render for SplitWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare(window, cx);
        let border = cx.theme().border;
        let summary =
            self.listed.is_some().then(|| strings::split_summary(self.changes().len()).into());
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.busy,
            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)),
        );
        let has_children = self.listed.as_ref().is_some_and(|listed| listed.has_children);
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
        let split = match blocked.filter(|_| !self.finishes_unwritten()) {
            Some(reason) => {
                tooltip::wrap(SPLIT_ID, split, tooltip::build(reason)).into_any_element()
            }
            None => split.into_any_element(),
        };
        let buttons = vec![
            refresh.into_any_element(),
            placement.into_any_element(),
            add.into_any_element(),
            save.into_any_element(),
            split,
        ];
        let result = self.listed.as_ref().map(|listed| {
            let text = strings::split_result(self.placement, self.commits, &listed.parents);
            tool_window::footer(RESULT_ID, text.into(), cx)
        });
        let title = strings::split_title(self.listed.as_ref().map(|listed| &listed.at));
        let changes = Self::on_route_actions(div(), cx)
            .key_context(CHANGES_CONTEXT)
            .track_focus(&self.changes_focus)
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .children(self.file_list.as_ref().map(|(list, _)| list.clone()))
            .child(self.render_middle(cx));
        self.reveal(window, cx);
        let this = cx.entity().downgrade();
        tool_window::frame(&self.fit, title, window, cx, move |_, cx| {
            this.update(cx, SplitWindow::close_requested).unwrap_or(true)
        })
        .child(tool_window::header(SUMMARY_ID, summary, buttons, cx))
        .children(tool_window::status(NOTE_ID, self.note.as_ref(), cx))
        .child(
            tool_window::body().child(changes).child(
                pick_list::list(COMMITS_ID, &self.commits_focus, &self.commits_scroll)
                    .w(COMMITS_WIDTH)
                    .flex_none()
                    .border_l_1()
                    .border_color(border)
                    .children(self.render_commits(cx)),
            ),
        )
        .children(result)
    }
}
