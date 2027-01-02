//! Changes routed to targets, shared by the split window (spec §7.5.6) and the absorb window
//! (spec §7.5.3): a column at the left with the files of the source over the host's commits,
//! and the diff panes of the current file. Each list of the column scrolls on its own. The
//! source is `@`, or the commit `split -r` names. A target is a commit that a change can go
//! into. A change with no target stays in the source.
//! Each change has a mark in the panes' gutter and a dot in the file list, in the colour of
//! its target. A click on a dot or a mark sends its change to the next target, and from the
//! last target back to `@`. The menu of a change in the `@` pane sends it to a target or keeps it. From
//! the keys: Next and Previous Difference go to the next and previous change, across files.
//! 1 to 9 send the current change to that target and go to the next change. 0 keeps it in
//! `@`. With Shift, the digits route every change of the current file. The menu of a file row
//! does the same for that file. Enter takes the host's default action.
//! The host owns the view, shows its parts with [`changes_area`], and keeps the targets.

use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use crate::scale::{self, at_base};
use camino::{Utf8Path, Utf8PathBuf};
use gpui_kit::Rems;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, Context, Div, Entity, EventEmitter, FocusHandle,
    Hsla, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TestSupportExt as _, Window, actions, div, hsla,
};
use merge_config::settings::{Colour, Colours, Themed};
use merge_core::diff::DiffOptions;
use merge_core::diff2::Side;
use merge_core::text::Text;
use merge_session::jj_native::{ChangeKind, LineSide, LineTo};
use merge_session::native::{AbsorbedFile, NativeError};
use merge_session::repository::Discovery;
use vcs::{CommitId, RepoKind};

use crate::diff_window::{
    self, ChangePicked, Chrome, Compared, DiffFile, DiffSettings, DiffWindow, LineMark, MarkClicked,
};
use crate::file_list::{self, Count, Counted, Dot, FileEvent, FileList, Marks, RouteMenu};
use crate::pick_list::{self, State};
use crate::tool_window::{self, Note};
use crate::window::WindowSettings;
use crate::{Finish, NextDifference, PreviousDifference, alert, strings};

actions!(
    triad_route_view,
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
        WriteChoices
    ]
);

/// The key context of the files and the panes, where the keys route the current change.
pub(crate) const CHANGES_CONTEXT: &str = "TriadRoutedChanges";

/// The lower half of the column: the heading and the list of the host's commits.
pub const COMMITS_ID: &str = "route-commits";
/// The list of the host's commits, under their heading.
const COMMIT_LIST_ID: &str = "route-commit-list";
/// The heading of the commits, which counts them as changes, by the change IDs they show.
pub const COMMITS_COUNT_ID: &str = "route-commits-count";
/// The left column: the files over the commits (`docs/STYLE.md` § File list).
const COLUMN_WIDTH: Rems = at_base(320.);

const ENTER: &str = "enter";
/// Enter on a button ([`crate::button::CONTEXT`]) clicks the button.
const CHANGES_ENTER_CONTEXT: &str = "TriadRoutedChanges && !TriadButtons";
const CHANGES_LIST_CONTEXT: &str = "(TriadRoutedChanges > TriadPickList) && !TriadButtons";
const CHANGES_PANE_CONTEXT: &str = "TriadRoutedChanges > Input";

/// Bind the keys that route the current change: 1 to 9 send it to that target, 0 keeps it.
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
        // Enter takes the host's default action, also from the file list and the panes,
        // whose own contexts bind Enter.
        KeyBinding::new(ENTER, WriteChoices, Some(CHANGES_ENTER_CONTEXT)),
        KeyBinding::new(ENTER, WriteChoices, Some(CHANGES_LIST_CONTEXT)),
        KeyBinding::new(ENTER, WriteChoices, Some(CHANGES_PANE_CONTEXT)),
    ]);
}

/// The id of the note that tells why a file has no panes.
pub const PANES_NOTE_ID: &str = "route-panes-note";

/// The targets that a digit key reaches.
pub(crate) const KEYED_TARGETS: usize = 9;

/// The colour of each target, target 1 first, on its marks, dots and row. Target 10 takes
/// the colour of target 1 again. The theme has no series of nine colours, so these are fixed
/// hues at one saturation and lightness, each 3:1 or more against white and against the dark
/// theme's background. Each hue is 25° or more from the default change-ID chip, so a chip
/// stands out on the band of its row.
pub const COMMIT_COLOURS: [Hsla; KEYED_TARGETS] = [
    hsla(215. / 360., 0.70, 0.50, 1.),
    hsla(25. / 360., 0.85, 0.48, 1.),
    hsla(245. / 360., 0.60, 0.55, 1.),
    hsla(175. / 360., 0.70, 0.36, 1.),
    hsla(330. / 360., 0.65, 0.50, 1.),
    hsla(70. / 360., 0.60, 0.35, 1.),
    hsla(45. / 360., 0.85, 0.40, 1.),
    hsla(310. / 360., 0.55, 0.45, 1.),
    hsla(195. / 360., 0.80, 0.40, 1.),
];

/// The label of a mark of a change that stays in `@`, as jj marks the working-copy commit.
pub(crate) const STAYS_IN_WORKING_COPY: &str = "@";
/// With one target, the marks are a toggle: a change in the target is filled, one that stays
/// in the source is hollow, as jj marks a commit. A change that stays in a source other than
/// `@` takes the hollow mark with more targets too.
const CHOSEN_MARK: &str = "●";

/// The index of the `@` pane in the panes' marks: the right pane, which holds the changes.
const AT_SIDE: usize = 1;
pub(crate) const UNCHOSEN_MARK: &str = "○";

/// The colour of the `@-` pane: grey at the lightness of the tones (spec §6.4), so the side
/// that holds no choice reads as neutral beside the colours of the `@` side.
const BEFORE_GREY: Themed<Colour> =
    Themed { light: Colour::rgb(0x73_73_73), dark: Colour::rgb(0xa6_a6_a6) };

/// The colour of a target's marks, dots and row, from 1.
#[must_use]
pub fn target_colour(target: usize) -> Hsla {
    COMMIT_COLOURS[(target - 1) % KEYED_TARGETS]
}

/// The fill of the chip that names a target on its card, from 1: the pale shade of its badges
/// in the panes and of its counts in the file list.
#[must_use]
pub fn chip_colour(target: usize, band_opacity: f32) -> Hsla {
    Hsla { a: band_opacity, ..target_colour(target) }
}

/// The colour of `to`'s marks: a target's, or muted text for `@`.
fn colour(to: Option<usize>, cx: &App) -> Hsla {
    to.map_or(cx.theme().muted_foreground, target_colour)
}

/// The fill of a count of changes that go to `to`, or stay in the source with `muted`: a
/// pale shade of the colour of the target's row in the commit column.
pub(crate) fn count_fill(to: Option<usize>, band_opacity: f32, muted: Hsla) -> Hsla {
    to.map_or(Hsla { a: band_opacity, ..muted }, |target| chip_colour(target, band_opacity))
}

/// The action that sends the current change to target `target`, for 1 to 9.
fn send_action(target: usize) -> Option<Box<dyn Action>> {
    let action: Box<dyn Action> = match target {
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

/// One change to route: its path, its kind, and for a hunk its lines in the parents' file and
/// in `@`, from 0, end excluded.
pub(crate) struct RoutedChange {
    pub path: Utf8PathBuf,
    pub kind: ChangeKind,
    pub lines: Option<[Range<usize>; 2]>,
    /// The targets before [`Targets::new_from`] that take the change, from 1; none when each
    /// target takes it.
    pub fits: Option<Vec<usize>>,
}

impl RoutedChange {
    /// A change of `kind` at `path`, with its lines in the parents' file and in `@` when it is a
    /// hunk, that each target takes.
    pub(crate) fn new(
        path: &Utf8PathBuf,
        kind: ChangeKind,
        left: Option<&Range<usize>>,
        right: Option<&Range<usize>>,
    ) -> Self {
        let lines = left.cloned().zip(right.cloned()).map(<[_; 2]>::from);
        Self { path: path.clone(), kind, lines, fits: None }
    }

    /// The change, taken only by `fits` of the targets before [`Targets::new_from`].
    pub(crate) fn fitting(self, fits: Option<Vec<usize>>) -> Self {
        Self { fits, ..self }
    }
}

/// The lines of `change` in each pane, left then right, in a file whose panes hold `lines`
/// lines; none for a change that holds no lines, such as a mode change.
fn change_lines(change: &RoutedChange, lines: [usize; 2]) -> Option<[Range<usize>; 2]> {
    match (change.kind, &change.lines) {
        (ChangeKind::Hunk, Some(lines)) => Some(lines.clone()),
        (ChangeKind::Added, _) => Some([0..0, 0..lines[1]]),
        (ChangeKind::Deleted, _) => Some([0..lines[0], 0..0]),
        _ => None,
    }
}

/// What the files' panes show: `@` of the listing, read from the repository at `cwd`, under
/// the pane titles, in the colours and fonts of `settings`.
pub(crate) struct Source {
    pub cwd: PathBuf,
    pub discovery: Discovery,
    pub at: CommitId,
    /// The left pane's title and the right's.
    pub titles: [String; 2],
    pub settings: WindowSettings,
    /// The end of the window, which waits for a load: an open of the repository can write.
    pub finish: Finish,
}

/// The number of the first target.
pub(crate) const FIRST_TARGET: usize = 1;

/// The names that the targets and the source show by.
pub(crate) struct Targets {
    /// The menu items of each target, target 1 first, `Send to commit 1`, then the item that
    /// keeps a change in the source.
    pub menu: RouteMenu,
    /// The gutter mark of a change that stays in the source, while there is more than one
    /// target.
    pub stays_mark: SharedString,
    /// The accessible name of change `number`'s dot, from 1: the target it goes to, from 1,
    /// or none for the source.
    pub dot: Box<dyn Fn(usize, Option<usize>) -> SharedString>,
    /// The accessible name of the count of `count` changes of one file that go to a target,
    /// from 1, or stay in the source for none.
    pub count: Box<dyn Fn(usize, Option<usize>) -> SharedString>,
    /// The accessible name of the count of `count` changes of one file that go to `commits`
    /// targets past the other counts.
    pub rest: Box<dyn Fn(usize, usize) -> SharedString>,
    /// The first target that is a new commit, from 1. Only a new commit, or the source,
    /// takes the lines of a hunk. A target before it takes whole hunks, and the whole paths
    /// that name it in [`RoutedChange::fits`].
    pub new_from: usize,
}

/// The target of each line of a hunk divided by its lines: its removed lines, then its added
/// lines.
type LineTargets = [Vec<Option<usize>>; 2];

/// The runs of `targets`, the targets of the lines in `held`: each run's lines and target.
fn runs<'a>(
    held: &Range<usize>,
    targets: &'a [Option<usize>],
) -> impl Iterator<Item = (Range<usize>, Option<usize>)> + 'a {
    targets.chunk_by(|a, b| a == b).scan(held.start, |at, run| {
        let start = *at;
        *at += run.len();
        Some((start..*at, run[0]))
    })
}

impl Targets {
    fn len(&self) -> usize {
        self.menu.send_to.len()
    }
}

/// An item of the menu of a change: a target or `@`, and whether the change goes there.
pub struct ChangeChoice {
    pub label: SharedString,
    pub checked: bool,
    action: Box<dyn Action>,
}

/// The view tells its host that a target or the current change changed.
pub(crate) struct Routed;

/// The view tells its host that a whole path stays, as a later commit changes its path.
pub(crate) struct WholePathRefused;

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

pub(crate) struct RouteView {
    source: Source,
    changes: Vec<RoutedChange>,
    /// Each file's changes, by index into `changes`, which come in path order.
    files: Vec<Range<usize>>,
    /// Each file's panes, made when the file first shows.
    panes: Vec<Panes>,
    file_list: Entity<FileList>,
    _file_events: Subscription,
    /// Each change's target, from 1; none to keep it in `@`.
    targets: Vec<Option<usize>>,
    /// The targets of the lines of each hunk divided by its lines. They replace its target.
    line_targets: Vec<Option<LineTargets>>,
    /// Each change's target as the listing gave it.
    listed_targets: Vec<Option<usize>>,
    /// The change the keys route, and whose file the panes show.
    current: Option<usize>,
    /// The panes bring the current change into view once its file has its panes.
    reveal_due: bool,
    names: Targets,
    /// The opacity of a commit's band, which the counts of the files take.
    band_opacity: Themed<f32>,
    /// A read of the choices runs: no key, dot or menu routes a change.
    locked: bool,
}

impl EventEmitter<Routed> for RouteView {}
impl EventEmitter<WholePathRefused> for RouteView {}

/// The files of `changes`, which come in path order.
fn files(changes: &[RoutedChange]) -> Vec<Range<usize>> {
    changes.chunk_by(|a, b| a.path == b.path).fold(Vec::new(), |mut files, run| {
        let start = files.last().map_or(0, |file: &Range<usize>| file.end);
        files.push(start..start + run.len());
        files
    })
}

impl RouteView {
    /// Whether `target` takes lines of a hunk: the source, with none, or a new commit.
    fn takes_lines(&self, target: Option<usize>) -> bool {
        target.is_none_or(|target| target >= self.names.new_from)
    }

    /// Whether `change` can go to `target`, or stay in the source with none.
    fn allows(&self, change: usize, target: Option<usize>) -> bool {
        target.is_none_or(|target| {
            target <= self.names.len()
                && (target >= self.names.new_from
                    || self.changes[change].fits.as_ref().is_none_or(|fits| fits.contains(&target)))
        })
    }

    /// The view of `changes`, each going to its target in `targets`, on the first change.
    pub(crate) fn new(
        source: Source,
        changes: Vec<RoutedChange>,
        targets: Vec<Option<usize>>,
        names: Targets,
        band_opacity: Themed<f32>,
        cx: &mut Context<Self>,
    ) -> Self {
        let files = files(&changes);
        let rows = files
            .iter()
            .map(|file| {
                let kinds = changes[file.clone()].iter().map(|change| change.kind);
                strings::split_file(changes[file.start].path.as_str(), kinds)
            })
            .collect();
        let band = band_opacity.get(cx.theme().is_dark());
        let dots = marks(&files, &targets, &vec![None; targets.len()], &names, band, cx);
        let menu = names.menu.clone();
        let file_list = cx.new(|cx| FileList::routed(rows, dots, menu, cx));
        let file_events = cx.subscribe(&file_list, Self::file_event);
        Self {
            source,
            panes: files.iter().map(|_| Panes::Unloaded).collect(),
            current: (!changes.is_empty()).then_some(0),
            changes,
            files,
            file_list,
            _file_events: file_events,
            line_targets: targets.iter().map(|_| None).collect(),
            listed_targets: targets.clone(),
            targets,
            reveal_due: true,
            names,
            band_opacity,
            locked: false,
        }
    }

    /// Each change's target, from 1; none where it stays in `@`.
    pub(crate) fn targets(&self) -> &[Option<usize>] {
        &self.targets
    }

    /// Whether a choice differs from the listing: a change goes to another target, or its
    /// lines are divided.
    pub(crate) fn rerouted(&self) -> bool {
        self.targets != self.listed_targets || self.line_targets.iter().any(Option::is_some)
    }

    /// The change the keys route, from 0.
    pub(crate) fn current(&self) -> Option<usize> {
        self.current
    }

    /// The number of changes with a part that goes to `target`, or stays in `@` for none.
    pub(crate) fn count(&self, target: Option<usize>) -> usize {
        self.targets
            .iter()
            .zip(&self.line_targets)
            .filter(|(to, lines)| match lines {
                Some(sides) => sides.iter().flatten().any(|line| *line == target),
                None => **to == target,
            })
            .count()
    }

    /// The choices to write: each whole change with its target, from 1, then the lines of
    /// each divided hunk that go to a target.
    pub(crate) fn choices(&self) -> (Vec<(usize, usize)>, Vec<LineTo>) {
        let mut lines = Vec::new();
        let mut to = Vec::new();
        for (index, (target, divided)) in self.targets.iter().zip(&self.line_targets).enumerate() {
            let change = index + 1;
            match (divided, &self.changes[index].lines) {
                (Some(sides), Some(held)) => {
                    for (side, (held, targets)) in held.iter().zip(sides).enumerate() {
                        let side = if side == 0 { LineSide::Removed } else { LineSide::Added };
                        lines.extend(runs(held, targets).filter_map(|(lines, target)| {
                            Some(LineTo { change, side, lines, commit: target? })
                        }));
                    }
                }
                _ => to.extend(target.map(|commit| (change, commit))),
            }
        }
        (to, lines)
    }

    /// The diff view of the file the panes show, once it has loaded.
    pub(crate) fn shown_diff(&self) -> Option<&Entity<DiffWindow>> {
        match self.shown().and_then(|file| self.panes.get(file)) {
            Some(Panes::Shown { diff, .. }) => Some(diff),
            _ => None,
        }
    }

    /// Take target `gone` away: its changes and lines go back to the source, and each later
    /// target moves down one place. [`Self::set_names`] then shows the result.
    pub(crate) fn drop_target(&mut self, gone: usize) {
        let lines = self.line_targets.iter_mut().flatten().flat_map(|sides| sides.iter_mut());
        for to in self.targets.iter_mut().chain(lines.flatten()) {
            *to = match *to {
                Some(target) if target == gone => None,
                Some(target) if target > gone => Some(target - 1),
                other => other,
            };
        }
    }

    /// Show the targets by `names`: the marks change with their number. A change sent to a
    /// target past the last goes back to `@`.
    pub(crate) fn set_names(&mut self, names: Targets, cx: &mut Context<Self>) {
        let last = names.len();
        let lines = self.line_targets.iter_mut().flatten().flat_map(|sides| sides.iter_mut());
        self.targets
            .iter_mut()
            .chain(lines.flatten())
            .filter(|to| to.is_some_and(|t| t > last))
            .for_each(|to| {
                *to = None;
            });
        for change in 0..self.targets.len() {
            self.join_lines(change);
        }
        self.names = names;
        self.show_targets(cx);
    }

    /// The next change of `file` that `to` counts after the current change, from the last back
    /// to the first. Without a current change in `file`, its first change that `to` counts.
    fn next_of(&self, file: usize, to: &Counted) -> Option<usize> {
        let changes = self.files.get(file)?.clone();
        let after =
            self.current.filter(|change| changes.contains(change)).map_or(changes.start, |c| c + 1);
        (after..changes.end)
            .chain(changes.start..after)
            .find(|&change| to.holds(self.targets[change]))
    }

    /// The file of the current change.
    fn shown(&self) -> Option<usize> {
        let change = self.current?;
        self.files.iter().position(|file| file.contains(&change))
    }

    /// Make `change` whole again when all its lines go to one target.
    fn join_lines(&mut self, change: usize) {
        let Some(sides) = &self.line_targets[change] else {
            return;
        };
        let mut all = sides.iter().flatten();
        if let Some(&first) = all.next()
            && all.all(|target| *target == first)
        {
            self.targets[change] = first;
            self.line_targets[change] = None;
        }
    }

    /// Show where each change goes: its dot, and its marks in the shown file's panes.
    fn show_targets(&self, cx: &mut Context<Self>) {
        let band = self.band_opacity.get(cx.theme().is_dark());
        let dots = marks(&self.files, &self.targets, &self.line_targets, &self.names, band, cx);
        let menu = self.names.menu.clone();
        self.file_list.update(cx, |list, cx| list.set_marks(dots, menu, cx));
        if let Some(file) = self.shown()
            && let Some(Panes::Shown { diff, .. }) = self.panes.get(file)
        {
            let lines = pane_lines(diff, cx);
            let marks = self.line_marks(file, lines, cx);
            diff.update(cx, |diff, cx| diff.set_line_marks(marks, cx));
        }
        cx.emit(Routed);
        cx.notify();
    }

    /// The marks of the shown file's changes, left then right.
    fn line_marks(&self, file: usize, lines: [usize; 2], cx: &App) -> [Vec<LineMark>; 2] {
        let single = self.names.len() == 1;
        let mark = |lines: Range<usize>, to: Option<usize>, side: usize| {
            let label: SharedString = match to {
                None if single => UNCHOSEN_MARK.into(),
                None => self.names.stays_mark.clone(),
                Some(_) if single => CHOSEN_MARK.into(),
                Some(target) => target.to_string().into(),
            };
            let tint = to.is_some() && side == AT_SIDE;
            // A number would read as a line number beside them: it stands on a badge.
            let badge = to.is_some() && !single;
            LineMark { lines, label, colour: colour(to, cx), tint, badge }
        };
        // The marks stand on the @ side, which holds the changes. A change sent to a target
        // takes the target's colour there. One in @ keeps the colour of what @ adds, and @-
        // keeps the colour of what @ removes. A hunk divided by its lines also marks its
        // removed lines on the @- side, by the target of each: a label in the target's
        // colour, on the grey of @-.
        let mut marks = [Vec::new(), Vec::new()];
        for change in self.files[file].clone() {
            let Some(held) = change_lines(&self.changes[change], lines) else {
                continue;
            };
            match &self.line_targets[change] {
                None => {
                    let to = self.targets[change];
                    marks[AT_SIDE].push(mark(held[AT_SIDE].clone(), to, AT_SIDE));
                }
                Some(sides) => {
                    for (side, (held, targets)) in held.iter().zip(sides).enumerate() {
                        let runs = runs(held, targets).map(|(lines, to)| mark(lines, to, side));
                        marks[side].extend(runs);
                    }
                }
            }
        }
        marks
    }

    /// Make `change` current: select its file and bring it into view in the panes.
    fn go_to_change(&mut self, change: usize, window: &mut Window, cx: &mut Context<Self>) {
        if change >= self.targets.len() {
            return;
        }
        self.show_change(change, cx);
        self.reveal(window, cx);
    }

    /// Make `change` current and select its file. The panes bring it into view on the next
    /// frame, which has the window.
    fn show_change(&mut self, change: usize, cx: &mut Context<Self>) {
        let before = self.shown();
        self.current = Some(change);
        let file = self.shown();
        if let Some(file) = file
            && before != Some(file)
        {
            self.file_list.update(cx, |list, cx| list.select(file, cx));
        }
        self.reveal_due = true;
        if before == file {
            cx.emit(Routed);
            cx.notify();
        } else {
            self.show_targets(cx);
        }
    }

    /// Bring the current change into view in the shown file's panes, once they have loaded.
    pub(crate) fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(change), Some(diff)) = (self.current, self.shown_diff().cloned()) else {
            return;
        };
        if !std::mem::take(&mut self.reveal_due) {
            return;
        }
        let lines = pane_lines(&diff, cx);
        if let Some(lines) = change_lines(&self.changes[change], lines) {
            diff.update(cx, |diff, cx| diff.go_to_lines(&lines, window, cx));
        }
    }

    /// Load the panes of the shown file when it has none, and bring the current change into
    /// view. A host calls it on each render.
    pub(crate) fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.shown()
            && matches!(self.panes.get(file), Some(Panes::Unloaded))
        {
            self.load(file, window, cx);
        }
        self.reveal(window, cx);
    }

    /// Load and compare the panes of file `file`, off the UI thread.
    fn load(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.source.at.clone();
        let path = self.changes[self.files[file].start].path.clone();
        let (cwd, discovery) = (self.source.cwd.clone(), self.source.discovery.clone());
        let (titles, base) = (self.source.titles.clone(), self.source.settings.clone());
        if self.source.finish.is_over() {
            return;
        }
        let writing = self.source.finish.begin_write();
        let loaded = cx.background_spawn(async move {
            let mut repo = discovery.find([cwd.as_path()]);
            let loaded = merge_session::native::load_absorbed(&mut repo, &at, &path);
            // Only the open of the repository can write, so the end of the request does not wait
            // for the comparison.
            drop(writing);
            Ok(compare(loaded?, &path, titles, base))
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
        loaded: Result<(Compared, DiffSettings), NativeError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (compared, settings) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.panes[file] = Panes::Failed(Note::failed(&error).text().to_owned().into());
                return cx.notify();
            }
        };
        let diff = diff_window::build_compared(compared, &settings, Finish::of_part(), window, cx);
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

    /// The change of `file` that has `lines`, the lines of a changed region in the panes.
    fn change_at(&self, file: usize, lines: &[Range<usize>; 2], cx: &App) -> Option<usize> {
        let Some(Panes::Shown { diff, .. }) = self.panes.get(file) else {
            return None;
        };
        let pane_lines = pane_lines(diff, cx);
        let overlaps = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
        self.files[file].clone().find(|&change| {
            change_lines(&self.changes[change], pane_lines)
                .is_some_and(|ranges| ranges.iter().zip(lines).any(|(a, b)| overlaps(a, b)))
        })
    }

    /// The items of the menu of the current change.
    pub(crate) fn change_choices(&self) -> Vec<ChangeChoice> {
        self.current.map_or_default(|change| self.choices_for(change))
    }

    /// The items of the menu of `change`: each target that a digit reaches, then `@`. The
    /// actions route the current change, which a right-click on `change` makes current.
    fn choices_for(&self, change: usize) -> Vec<ChangeChoice> {
        let target = self.targets.get(change).copied().flatten();
        let targets = self.names.menu.send_to.iter().enumerate().filter_map(|(ix, label)| {
            self.allows(change, Some(ix + 1)).then_some(())?;
            Some(ChangeChoice {
                label: label.clone(),
                checked: target == Some(ix + 1),
                action: send_action(ix + 1)?,
            })
        });
        let keep = ChangeChoice {
            label: self.names.menu.keep.clone(),
            checked: target.is_none(),
            action: Box::new(KeepChange),
        };
        targets.chain([keep]).collect()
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
        cx.emit(Routed);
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
        if let Some(picked) = change
            && change != self.current
        {
            self.current = change;
            self.reveal_in_place(picked, cx);
            cx.emit(Routed);
            cx.notify();
        }
    }

    /// Bring `change` into view in the shown file's panes, and leave their carets and
    /// selections.
    fn reveal_in_place(&self, change: usize, cx: &mut Context<Self>) {
        let Some(diff) = self.shown_diff().cloned() else {
            return;
        };
        let lines = pane_lines(&diff, cx);
        if let Some(lines) = change_lines(&self.changes[change], lines) {
            diff.update(cx, |diff, cx| diff.reveal_lines(&lines, cx));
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
        let lines = pane_lines(diff, cx);
        let side = usize::from(clicked.side == Side::Right);
        let change = self.files[file].clone().find(|&change| {
            change_lines(&self.changes[change], lines).is_some_and(|ranges| {
                let lines = &ranges[side];
                // A change with no lines on the side is its gap above `start`.
                lines.contains(&clicked.line) || (lines.is_empty() && lines.start == clicked.line)
            })
        });
        if let Some(change) = change {
            self.cycle(change, cx);
            self.reveal_in_place(change, cx);
        }
    }

    fn file_event(&mut self, _: Entity<FileList>, event: &FileEvent, cx: &mut Context<Self>) {
        match *event {
            FileEvent::Show(file) => {
                if let Some(first) = self.files.get(file).map(|file| file.start) {
                    self.show_change(first, cx);
                }
            }
            FileEvent::Route { file, change } => {
                if let Some(change) = self.files.get(file).map(|file| file.start + change) {
                    self.cycle(change, cx);
                }
            }
            FileEvent::RouteFile { file, to } => self.route_file(file, to, cx),
            FileEvent::NextOf { file, ref to } => {
                if let Some(change) = self.next_of(file, to) {
                    self.show_change(change, cx);
                }
            }
            FileEvent::Enter | FileEvent::Toggle(_) | FileEvent::ToggleAll => {}
        }
    }

    /// Send `change` to the next target after its own that takes it, and from the last such
    /// target back to `@`.
    fn cycle(&mut self, change: usize, cx: &mut Context<Self>) {
        let Some(&to) = self.targets.get(change).filter(|_| !self.locked) else {
            return;
        };
        let after = to.map_or(1, |target| target + 1);
        let next = (after..=self.names.len()).find(|&target| self.allows(change, Some(target)));
        if to.is_none() && next.is_none() && self.changes[change].kind != ChangeKind::Hunk {
            cx.emit(WholePathRefused);
            return;
        }
        self.targets[change] = next;
        self.line_targets[change] = None;
        self.show_targets(cx);
    }

    /// Send every change of row `file` that `target` takes to it, or keep them in `@` with
    /// none. A target that does not exist takes nothing.
    fn route_file(&mut self, file: usize, target: Option<usize>, cx: &mut Context<Self>) {
        if self.locked || target.is_some_and(|target| target > self.names.len()) {
            return;
        }
        let Some(changes) = self.files.get(file).cloned() else {
            return;
        };
        for change in changes {
            if self.allows(change, target) {
                self.targets[change] = target;
                self.line_targets[change] = None;
            }
        }
        self.show_targets(cx);
    }

    /// `route_file` on the file of the current change.
    fn route_shown(&mut self, target: Option<usize>, cx: &mut Context<Self>) {
        if let Some(file) = self.shown() {
            self.route_file(file, target, cx);
        }
    }

    /// Lock the choices while a read of them runs, or open them again.
    pub(crate) fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Divide the hunks that `lines` names as a listing gives them: each line choice sends
    /// its lines to new commit `commit`, at target `first_new + commit - 1`. The other lines of
    /// a hunk keep its target when that takes lines, else they stay in the source.
    pub(crate) fn divide(&mut self, lines: &[LineTo], first_new: usize, cx: &mut Context<Self>) {
        for choice in lines {
            let change = choice.change - 1;
            let Some(RoutedChange { kind: ChangeKind::Hunk, lines: Some(hunk), .. }) =
                self.changes.get(change)
            else {
                continue;
            };
            let hunk = hunk.clone();
            let side = usize::from(choice.side == LineSide::Added);
            let held = &hunk[side];
            if choice.lines.start < held.start || choice.lines.end > held.end {
                continue;
            }
            let whole = self.targets[change].filter(|_| self.takes_lines(self.targets[change]));
            self.targets[change] = whole;
            let sides = self.line_targets[change]
                .get_or_insert_with(|| hunk.clone().map(|held| vec![whole; held.len()]));
            let start = choice.lines.start - held.start;
            sides[side][start..start + choice.lines.len()]
                .fill(Some(first_new + choice.commit - 1));
            self.join_lines(change);
        }
        self.show_targets(cx);
    }

    /// Send the current change to `target`, or keep it in `@` with none; then go to the next
    /// change. A target that does not exist or does not take the change takes nothing.
    pub(crate) fn choose(
        &mut self,
        target: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(change) = self.current.filter(|_| !self.locked) else {
            return;
        };
        if !self.allows(change, target) {
            // Past the last target nothing exists; a target that exists refuses a whole path that a
            // later commit changes.
            if target.is_some_and(|target| target <= self.names.len()) {
                cx.emit(WholePathRefused);
            }
            return;
        }
        if self.choose_lines(change, target, window, cx) {
            return;
        }
        self.targets[change] = target;
        self.line_targets[change] = None;
        self.show_targets(cx);
        self.go_to_change(change + 1, window, cx);
    }

    /// Send to `target` the lines of hunk `change` that the selection in the focused pane
    /// touches, when it holds part of the hunk's lines on its side and `target` takes lines.
    /// Whether it did. The other lines keep the hunk's target when it takes lines, else they
    /// stay in the source. The hunk stays current, for the next part of its lines.
    fn choose_lines(
        &mut self,
        change: usize,
        target: Option<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let hunk = match &self.changes[change] {
            RoutedChange { kind: ChangeKind::Hunk, lines: Some(lines), .. }
                if self.takes_lines(target) =>
            {
                lines.clone()
            }
            _ => return false,
        };
        let Some(diff) = self.shown_diff() else {
            return false;
        };
        let picked = [Side::Left, Side::Right].into_iter().enumerate().find_map(|(ix, side)| {
            let selected = diff.read(cx).focused_selection_lines(side, window, cx)?;
            let held = &hunk[ix];
            let lines = selected.start.max(held.start)..selected.end.min(held.end);
            (!lines.is_empty() && lines != *held).then_some((ix, lines))
        });
        let Some((side, lines)) = picked else {
            return false;
        };
        let whole = self.targets[change].filter(|_| self.takes_lines(self.targets[change]));
        self.targets[change] = whole;
        let sides = self.line_targets[change]
            .get_or_insert_with(|| hunk.clone().map(|held| vec![whole; held.len()]));
        let start = lines.start - hunk[side].start;
        sides[side][start..start + lines.len()].fill(target);
        self.join_lines(change);
        self.show_targets(cx);
        true
    }

    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let next = self
            .current
            .and_then(|change| if forward { Some(change + 1) } else { change.checked_sub(1) });
        if let Some(change) = next {
            self.go_to_change(change, window, cx);
        }
    }

    /// The panes of the shown file, or why it has none.
    fn render_panes(&self, cx: &App) -> AnyElement {
        match self.shown().and_then(|file| self.panes.get(file)) {
            Some(Panes::Shown { diff, .. }) => {
                div().flex_1().min_h_0().child(diff.clone()).into_any_element()
            }
            Some(Panes::Failed(reason)) => div()
                .flex_1()
                .p(pick_list::LIST_INSET)
                .child(
                    alert::style(div().id(PANES_NOTE_ID), cx.theme().danger)
                        .role(Role::Alert)
                        .aria_label(reason.clone())
                        .px(pick_list::ROW_PADDING)
                        .child(reason.clone())
                        .test_support(),
                )
                .into_any_element(),
            _ => div().flex_1().into_any_element(),
        }
    }
}

/// Each file's dots, one for each change, in the colour of its target. A hunk divided by
/// its lines keeps the colour of the target its lines had before.
fn marks(
    files: &[Range<usize>],
    targets: &[Option<usize>],
    line_targets: &[Option<LineTargets>],
    names: &Targets,
    band_opacity: f32,
    cx: &App,
) -> Vec<Marks> {
    files
        .iter()
        .map(|file| {
            if file.len() > file_list::MAX_DOTS {
                return Marks::Counts(counts(file, targets, names, band_opacity, cx));
            }
            Marks::Dots(
                file.clone()
                    .map(|change| Dot {
                        colour: colour(targets[change], cx),
                        name: match line_targets[change] {
                            Some(_) => strings::route_dot_divided(change + 1),
                            None => (names.dot)(change + 1, targets[change]),
                        },
                    })
                    .collect(),
            )
        })
        .collect()
}

/// The changes of `file` that go to each target, in target order, then those that stay in the
/// source. A hunk divided by its lines counts where its dot would show it. Past
/// [`file_list::MAX_COUNTS`] counts, the source keeps its count, the first targets keep
/// theirs, and the last count holds the other targets.
fn counts(
    file: &Range<usize>,
    targets: &[Option<usize>],
    names: &Targets,
    band_opacity: f32,
    cx: &App,
) -> Vec<Count> {
    // A file goes to few targets, so a search of the groups costs less than a map.
    let mut groups: Vec<(Option<usize>, usize)> = Vec::new();
    for &to in &targets[file.clone()] {
        match groups.iter_mut().find(|(group, _)| *group == to) {
            Some((_, count)) => *count += 1,
            None => groups.push((to, 1)),
        }
    }
    groups.sort_by_key(|&(to, _)| (to.is_none(), to));
    let one = |(to, changes): (Option<usize>, usize)| Count {
        to: Counted::Target(to),
        colour: count_fill(to, band_opacity, cx.theme().muted_foreground),
        changes,
        name: (names.count)(changes, to),
    };
    if groups.len() <= file_list::MAX_COUNTS {
        return groups.into_iter().map(one).collect();
    }
    let source = groups.pop_if(|(to, _)| to.is_none());
    let rest = groups.split_off(file_list::MAX_COUNTS - 1 - usize::from(source.is_some()));
    let changes = rest.iter().map(|&(_, changes)| changes).sum();
    let rest = Count {
        to: Counted::Rest(rest.iter().filter_map(|&(to, _)| to).collect()),
        colour: cx.theme().muted_foreground,
        changes,
        name: (names.rest)(changes, rest.len()),
    };
    groups.into_iter().chain(source).map(one).chain(std::iter::once(rest)).collect()
}

/// The number of lines in each pane of `diff`.
fn pane_lines(diff: &Entity<DiffWindow>, cx: &App) -> [usize; 2] {
    let last = diff.read(cx).document().regions().last();
    [Side::Left, Side::Right].map(|side| last.map_or(0, |region| region.lines(side).end))
}

/// The two sides of `path` with their differences, and the settings of its panes.
fn compare(
    AbsorbedFile { parents, at, .. }: AbsorbedFile,
    path: &Utf8Path,
    [left_title, right_title]: [String; 2],
    base: WindowSettings,
) -> (Compared, DiffSettings) {
    let left = DiffFile::revision(parents, left_title);
    let right = match at {
        Some(text) => DiffFile::revision(text, right_title),
        None => DiffFile::revision(Text::from_utf8(String::new()), strings::no_file(&right_title)),
    };
    // The changes are whole lines: a setting that ignores whitespace would hide one.
    let options = DiffOptions {
        algorithm: base.diff_options.algorithm,
        intraline: base.diff_options.intraline,
        ..DiffOptions::default()
    };
    let title = Some(strings::shown_path(path.as_str()).into_owned());
    let compared = Compared::new([left, right], options.clone());
    let settings = DiffSettings {
        watch: false,
        chrome: Chrome::Embedded,
        layout: merge_config::settings::DiffLayout::SideBySide,
        ..crate::form::diff_settings(title, options, directed(base), None, Some(RepoKind::Jj))
    };
    (compared, settings)
}

/// `base` with the panes in the colours of a routing: `@-` in grey, and what `@` adds in the
/// resolved green.
fn directed(base: WindowSettings) -> WindowSettings {
    let colours = Colours { left: BEFORE_GREY, right: base.colours.resolved, ..base.colours };
    WindowSettings { colours, ..base }
}

/// The input for the description of a new commit.
pub(crate) fn description_input(field: &Entity<InputState>) -> Input {
    pick_list::field_text(scale::small_field(Input::new(field)))
}

/// The row over the panes that names the current change, as its listing line.
pub(crate) fn current_row(
    id: &'static str,
    row: &pick_list::Row,
    reason: Option<(&'static str, SharedString)>,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    div()
        .flex_none()
        .border_b_1()
        .border_color(cx.theme().border)
        .p(pick_list::LIST_INSET)
        .child(pick_list::inert(pick_list::row(id, row, State::default(), cx)))
        .children(reason.map(|(id, text)| pick_list::note(id, text, muted)))
}

/// The commit list of a host: the targets it counts, the buttons of its heading, its focus,
/// its scroll and its rows.
pub(crate) struct Commits<'a> {
    pub targets: usize,
    pub buttons: Vec<AnyElement>,
    pub focus: &'a FocusHandle,
    pub scroll: &'a ScrollHandle,
    pub rows: Vec<AnyElement>,
}

/// The column of the files over `commits`, and the panes with `current` over them. The files
/// and the panes take the keys that route the current change. The commits are outside that
/// key context, so a digit typed in a commit's field stays text. The host adds the handler
/// of `WriteChoices`.
pub(crate) fn changes_area(
    view: &Entity<RouteView>,
    focus: &FocusHandle,
    current: Option<AnyElement>,
    commits: Commits<'_>,
    cx: &App,
) -> Div {
    let routing = view.read(cx);
    let files = div().key_context(CHANGES_CONTEXT).size_full().child(routing.file_list.clone());
    let middle = v_flex()
        .key_context(CHANGES_CONTEXT)
        .track_focus(focus)
        .flex_1()
        .min_w_0()
        .h_full()
        .children(current)
        .child(routing.render_panes(cx));
    on_route_actions(div(), view)
        .flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(column(files, commits, cx))
        .child(middle)
}

/// The left column: `files` over `commits`, each in half of it, each with its own scroll.
pub(crate) fn column(files: impl IntoElement, commits: Commits<'_>, cx: &App) -> Div {
    let border = cx.theme().border;
    // Each half is a box without padding, so the list's inset stays inside its half.
    let heading = strings::commits_summary(commits.targets).into();
    let list = pick_list::list(COMMIT_LIST_ID, commits.focus, commits.scroll)
        .flex_1()
        .min_h_0()
        .gap_1()
        .children(commits.rows);
    let list = pick_list::with_scrollbar(COMMIT_LIST_ID, list, commits.scroll, cx);
    let commits = v_flex()
        .id(COMMITS_ID)
        .test_support()
        .flex_1()
        .min_h_0()
        .border_t_1()
        .border_color(border)
        .child(tool_window::header(COMMITS_COUNT_ID, Some(heading), commits.buttons, cx))
        .child(list);
    v_flex()
        .flex_none()
        .w(COLUMN_WIDTH)
        .h_full()
        .border_r_1()
        .border_color(border)
        .child(div().flex_1().min_h_0().child(files))
        .child(commits)
}

/// Bind on `root` the keys that step through the changes of `view` and route the current one.
fn on_route_actions(root: Div, view: &Entity<RouteView>) -> Div {
    let choose = |target: Option<usize>| {
        let view = view.clone();
        move |window: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.choose(target, window, cx));
        }
    };
    let route = |target: Option<usize>| {
        let view = view.clone();
        move |cx: &mut App| view.update(cx, |view, cx| view.route_shown(target, cx))
    };
    let step = |forward: bool| {
        let view = view.clone();
        move |window: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.step(forward, window, cx));
        }
    };
    macro_rules! on_choose {
        ($root:expr, $($action:ty => $target:expr),* $(,)?) => {
            $root$(.on_action({
                let choose = choose($target);
                move |_: &$action, window, cx| choose(window, cx)
            }))*
        };
    }
    macro_rules! on_route {
        ($root:expr, $($action:ty => $target:expr),* $(,)?) => {
            $root$(.on_action({
                let route = route($target);
                move |_: &$action, _, cx| route(cx)
            }))*
        };
    }
    let root = root
        .on_action({
            let step = step(true);
            move |_: &NextDifference, window, cx| step(window, cx)
        })
        .on_action({
            let step = step(false);
            move |_: &PreviousDifference, window, cx| step(window, cx)
        });
    let root = on_choose!(root,
        KeepChange => None,
        SendTo1 => Some(1),
        SendTo2 => Some(2),
        SendTo3 => Some(3),
        SendTo4 => Some(4),
        SendTo5 => Some(5),
        SendTo6 => Some(6),
        SendTo7 => Some(7),
        SendTo8 => Some(8),
        SendTo9 => Some(9),
    );
    on_route!(root,
        KeepFile => None,
        SendFileTo1 => Some(1),
        SendFileTo2 => Some(2),
        SendFileTo3 => Some(3),
        SendFileTo4 => Some(4),
        SendFileTo5 => Some(5),
        SendFileTo6 => Some(6),
        SendFileTo7 => Some(7),
        SendFileTo8 => Some(8),
        SendFileTo9 => Some(9),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::InputState;
    use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
    use gpui_kit::{AppContext as _, Hsla, Styled as _, TestAppContext, rems, rgb};
    use merge_config::settings::DEFAULT_COLOURS;

    use super::{COMMIT_COLOURS, KEYED_TARGETS, chip_colour, count_fill, description_input};
    use crate::contrast::{contrast, over};

    /// The least distance, in degrees of hue, between a commit's band and the change-ID chip
    /// on it, so the chip stands out from the band.
    const LEAST_HUE_GAP: f32 = 25.;
    const FULL_TURN: f32 = 360.;

    fn hue_gap(a: f32, b: f32) -> f32 {
        let gap = (a - b).abs() * FULL_TURN;
        gap.min(FULL_TURN - gap)
    }

    /// STYLE.md § Controls: 12 px on 16 px lines, as the rows round the field.
    #[gpui_kit::test]
    fn the_description_of_a_new_commit_has_the_text_size_of_the_lists(cx: &mut TestAppContext) {
        cx.update(gpui_kit::component::init);
        cx.add_empty_window().update(|window, cx| {
            let field = cx.new(|cx| InputState::new(window, cx));
            let mut input = description_input(&field);
            let text = &input.style().text;
            assert_eq!(text.font_size, Some(rems(0.75).into()));
            assert_eq!(text.line_height, Some(rems(1.).into()));
        });
    }

    #[test]
    fn a_count_takes_the_pale_band_of_its_commit_row() {
        let muted = gpui_kit::hsla(0., 0., 0.5, 1.);
        assert_eq!(count_fill(Some(2), 0.4, muted), Hsla { a: 0.4, ..COMMIT_COLOURS[1] });
        assert_eq!(count_fill(None, 0.25, muted), gpui_kit::hsla(0., 0., 0.5, 0.25));
    }

    /// STYLE.md § Tool windows, Commit cards: the chip has the pale fill of the commit's badges.
    #[test]
    fn the_chip_of_a_commit_has_the_fill_of_its_badges() {
        assert_eq!(chip_colour(2, 0.4), Hsla { a: 0.4, ..COMMIT_COLOURS[1] });
        // Commit 10 takes the colour of commit 1 again.
        assert_eq!(chip_colour(10, 0.4), Hsla { a: 0.4, ..COMMIT_COLOURS[0] });
    }

    /// STYLE.md § Tool windows, Commit cards. On hover, the row under the chip is `muted`.
    #[gpui_kit::test]
    fn the_number_of_a_commit_reads_on_its_chip_in_both_themes(cx: &mut TestAppContext) {
        /// WCAG's least contrast for text.
        const READABLE: f32 = 4.5;
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let band = DEFAULT_COLOURS.band_opacity.get(theme.is_dark());
                for commit in 1..=KEYED_TARGETS {
                    for under in [theme.background, theme.muted] {
                        let fill = over(chip_colour(commit, band), under.into());
                        let ratio = contrast(theme.foreground.into(), fill);
                        assert!(ratio >= READABLE, "{mode:?}, commit {commit}: {ratio:.2}");
                    }
                }
            });
        }
    }

    #[test]
    fn no_commit_band_takes_the_hue_of_the_change_id_chips_on_it() {
        let chips = [DEFAULT_COLOURS.change_id.light, DEFAULT_COLOURS.change_id.dark]
            .map(|colour| Hsla::from(rgb(colour.hex())).h);
        for (ix, commit) in COMMIT_COLOURS.iter().enumerate() {
            for chip in chips {
                let gap = hue_gap(commit.h, chip);
                assert!(gap >= LEAST_HUE_GAP, "commit {} is {gap}° from the chip", ix + 1);
            }
        }
    }
}
