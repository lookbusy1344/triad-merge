//! The two-way diff window (DESIGN.md §A6.5): the toolbar, two editable panes over a
//! [`DiffDocument`], and the status bar.
//!
//! As in the merge window, the core is the source of truth. Each editor makes the user's
//! edits first; the window sends them to the core and applies the core's corrections. Undo
//! and redo come from the core as patches. Regions are recomputed off the UI thread once
//! edits pause for [`DIFF_DEBOUNCE`], or at once when navigation needs them.
//!
//! Line origins load off the UI thread after the window shows (spec §7.3). Each pane keeps
//! its revision's annotation and the text it describes, and carries it onto the pane's text
//! in the same background step as each recompute.

mod measuring;
mod resolving;

use std::borrow::Cow;

use merge_core::unusual::escaped;
use std::ops::Range;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::scale::{self, at_base};
use camino::Utf8PathBuf;
use gpui_kit::AbsoluteLength;
use gpui_kit::Rems;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::base::input::{GutterMark, GutterMarkColumn, InputHighlighterFactory, SpacerNote};
use gpui_kit::component::input::{
    Editor, EditorState, InputEvent, RangeDecoration, RangeDecorationCollection,
    RangeDecorationStyle, RopeExt as _,
};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Bounds, ClickEvent, ClipboardItem, Context, DispatchPhase, Div,
    ElementId, Entity, EventEmitter, Focusable as _, Hsla, InteractiveElement as _, IntoElement,
    MouseDownEvent, ParentElement as _, Pixels, Point, PromptLevel, Render, Role, ScrollEvent,
    SharedString, Size, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TestSupportExt as _, Window, WindowOptions, canvas, div, point, prelude::FluentBuilder as _,
    px,
};
use merge_config::settings::{Collapsing, Colours, DEFAULT_COLOURS, DiffLayout, Scrollbars};
use merge_content::ByteLimit;
use merge_core::diff::DiffOptions;
use merge_core::diff2::{DiffDocument, Edited, Kind2, Marking, Region2, Side};
use merge_core::edit::TextPatch;
use merge_core::index::RegionIx;
use merge_core::line_map::LineMap;
use merge_core::merge3::Source;
use merge_core::patch::{DEFAULT_CONTEXT, Scope, Titles};
use merge_core::text::{Encoding, Text, share_fallback, windows_1252_offset};
use merge_session::SessionError;
use merge_session::diff_session::{DiffSaved, DiffSession, DiffSide, SaveReport};
use merge_session::origin::{Found, carry};
use merge_session::repository::{Handoff, WorkingCopy};
use merge_syntax::language::Language;
use merge_view::diff::{
    self, MOVE_MARK, Pin, change_holding, differences, first_change, held_region, move_ends,
    move_target, next_change, previous_change, region_bytes, region_spacers_by, spacers, tone,
};
use merge_view::fold::{self, FillerNote, Fold, FoldRow, Opened};
use merge_view::scroll::{Follow, ScrollSync, TopAnchor};
use merge_view::spacer::RegionSpacer;
use vcs::{Annotation, CommitId, IdKind, LineOrigin, RepoKind, RevSpec, VcsError};

use crate::blink::{self, EdgeBar, Flash, SearchSteps};
use crate::closing::WriteTask;
use crate::editor_sync::{self, Caret};
use crate::error_text::describe;
use crate::file_watch::Watch;
use crate::lookalike_frames::{self, EditorFrames};
use crate::move_pill::{MOVE_PILL_INSET, move_pill};
use crate::notice::{self, Cards, Lasting, Work};
use crate::origin_column::{
    Annotated, Described, HeadingText, OriginCell, OriginColumn, RevisionChip, Visibility,
    is_outside_repository,
};
use crate::pick_list;
use crate::recorder::Recorded;
use crate::ruler;
use crate::scrollbars;
use crate::settings_banner::{self, render as render_banner};
use crate::status_bar;
use crate::strings::{self, prompt};
use crate::syntax::Colouring;
use crate::tones::{Palette, Tones};
use crate::toolbar::{self, DIFF_GROUPS, Labels};
use crate::unified_pane::{UnifiedLook, UnifiedPane};
use crate::window::{
    GO_AHEAD, HeadingLook, INTRALINE_ALPHA, Opening, SCROLL_EPSILON, SOFT_WRAP_MAX_LINES, Syntax,
    heading_height, pane_heading,
};
use crate::wrap::Wrap;
use crate::{
    Cancel, CopyAsPatch, CopyDifferenceAsPatch, Find, Finish, GoToMoveEnd, NextDifference,
    PreviousDifference, Redo, Save, SaveAndExit, ToggleCollapseUnchanged, ToggleOriginColumn,
    ToggleSoftWrap, ToggleSyntax, ToggleUnified, ToggleWhitespace, Typography, Undo, alert,
    ignore_closed_view,
};
use merge_view::lookalikes;

use resolving::Resolving;
pub(crate) use resolving::held_markers;
pub use resolving::{
    ConflictHelp, ConflictMerge, MergeSource, Pairing, RESOLVE_ID, Resolver, SHOW_MERGE_ID,
    markers_banner_id,
};

/// How long edits must pause before the regions are recomputed (spec §4.6).
pub const DIFF_DEBOUNCE: Duration = Duration::from_millis(100);
const COPY_BUTTON_WIDTH: Rems = at_base(14.);
/// The copy buttons' column between the panes: one button each way.
const GUTTER_WIDTH: Rems = at_base(28.);
/// The line between two read-only panes, which have no copy buttons.
const READ_ONLY_GUTTER_WIDTH: Pixels = px(1.);
/// Changed regions show in one colour on both sides (spec §5).
const SIDES: [Side; 2] = [Side::Left, Side::Right];

/// What wrapped panes were levelled for: the version of each pane's display rows. A pane's
/// total row count can stay the same while the rows of its lines change.
type WrapFit = [usize; 2];
/// The temporary directory `jj diff --tool` makes, and its sides' directories.
/// The answers to a change on disk under unsaved edits, in button order (spec §6.1). The
/// first keeps the edits, so the default button never loses them.
fn on_disk_change() -> [SharedString; 2] {
    [prompt::keep_mine(), prompt::reload()]
}

/// The key contexts of the bindings in [`crate::init`].
pub(crate) const DIFF_CONTEXT: &str = "TriadDiffWindow";
/// The key context of each pane, also for the keys of a host.
pub const PANE_CONTEXT: &str = "TriadDiffPane";

/// The banner's element id.
pub const BANNER_ID: &str = "banner";
/// The unified pane (spec §5).
pub const UNIFIED_PANE_ID: &str = "unified-pane";
/// The status bar's element id.
pub const STATUS_ID: &str = "diff-status";
/// The status bar's text.
pub const STATUS_TEXT_ID: &str = "diff-status-text";
/// The overview ruler beside the right pane.
pub const DIFF_RULER_ID: &str = "diff-ruler";
/// The column of copy buttons between the panes.
pub const DIFF_GUTTER_ID: &str = "diff-gutter";

/// Whether the view draws a window's chrome or only its panes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Chrome {
    /// The menu bar, the toolbar, the banners and the status bar round the panes.
    #[default]
    Window,
    /// The panes alone, inside a view of another window that owns the keys of a window.
    Embedded,
}

/// A mark in a pane's gutter beside some of its lines: `label` in `colour` on the first row.
#[derive(Debug, Clone, PartialEq)]
pub struct LineMark {
    /// The pane's lines, from 0, end excluded. An empty range shows no mark.
    pub lines: Range<usize>,
    pub label: SharedString,
    pub colour: Hsla,
    /// Whether the lines take `colour` for their band and changed characters, in place of
    /// their side's tone.
    pub tint: bool,
    /// Whether the label stands on a badge of `colour`, apart from the line numbers.
    pub badge: bool,
}

/// In embedded chrome, a click that puts a changed region in hand: the caret in its lines,
/// or a click on its filler rows. `lines` are its lines, left then right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangePicked {
    /// The pane of the caret or the click.
    pub side: Side,
    pub lines: [Range<usize>; 2],
}

/// The builder of the right-click menu of one pane, which a host sets in embedded chrome.
pub type PaneMenu = Rc<dyn Fn(NativeMenu, &mut Window, &mut App) -> NativeMenu>;

/// What a host of the view sets and reads in embedded chrome.
#[derive(Default)]
struct Host {
    /// The host's right-click menu and the pane it shows in.
    pane_menu: Option<(Side, PaneMenu)>,
    /// The changed region the last [`ChangePicked`] named.
    picked: Option<RegionIx>,
    /// The side and caret the last caret pick read: a redraw with the caret in place picks
    /// nothing.
    picked_at: Option<(Side, usize)>,
}

/// A press on a host's mark, before the line numbers: the pane and the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkClicked {
    pub side: Side,
    pub line: usize,
}

/// The element id of `side`'s pane, also used by tests.
#[must_use]
pub fn pane_id(side: Side) -> ElementId {
    ElementId::Name(format!("pane-{side:?}").into())
}

/// The button on changed region `region` that copies it into side `to`.
#[must_use]
pub fn copy_id(region: RegionIx, to: Side) -> ElementId {
    ElementId::Name(format!("copy-{region}-{to:?}").into())
}

/// The pill over `side`'s end of the move that leaves region `from`.
#[must_use]
pub fn move_pill_id(side: Side, from: RegionIx) -> ElementId {
    ElementId::Name(format!("move-{from}-{side:?}").into())
}

/// Where a side's text comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A file on disk, which the side saves to and watches.
    File(PathBuf),
    /// A text that is in no commit yet, named by `title`. The side saves it to `path`.
    Draft { path: PathBuf, title: String },
    /// A revision of a file in a repository, named by `title` (spec §6.1). It has no file
    /// to save to or watch.
    Revision { title: String },
}

impl Origin {
    fn path(&self) -> Option<&Path> {
        match self {
            Self::File(path) | Self::Draft { path, .. } => Some(path),
            Self::Revision { .. } => None,
        }
    }

    pub(crate) fn name(&self) -> Cow<'_, str> {
        match self {
            Self::File(path) => path.to_string_lossy(),
            Self::Draft { title, .. } | Self::Revision { title } => Cow::Borrowed(title),
        }
    }
}

/// One side of a diff, decoded.
#[derive(Debug, Clone)]
pub struct DiffFile {
    pub origin: Origin,
    pub text: Text,
    pub read_only: bool,
}

impl DiffFile {
    /// A revision's text, titled `title`. Revisions are always read-only (spec §6.1).
    #[must_use]
    pub fn revision(text: Text, title: impl Into<String>) -> Self {
        Self { origin: Origin::Revision { title: title.into() }, text, read_only: true }
    }
}

/// Where a diff run's line origins come from (spec §7.3). `repo` holds the repository the
/// command line opened; an empty slot finds it from the paths.
#[derive(Debug, Clone)]
pub enum DiffLookup {
    /// `diff PATH`: the working-tree file, and the revision it is compared with.
    Native { path: PathBuf, rev: Option<RevSpec>, repo: Handoff },
    /// `diff LEFT RIGHT`, as `git difftool` and `jj diff --tool` run it, in `cwd`.
    Tool { paths: [PathBuf; 2], title: Option<String>, cwd: PathBuf, repo: Handoff },
    /// Two versions of the file `path`, from the root of the repository, each at its commit.
    Versions { path: Utf8PathBuf, commits: [Option<CommitId>; 2], repo: Handoff },
}

impl DiffLookup {
    /// The jj working copy a save snapshots: `diff PATH`'s, in a jj repository. A tool diff
    /// belongs to the jj or git command that ran it, which takes the files in itself.
    #[must_use]
    pub fn working_copy(&self) -> Option<WorkingCopy> {
        match self {
            Self::Native { repo, .. } => repo.working_copy(),
            Self::Tool { .. } | Self::Versions { .. } => None,
        }
    }

    /// The commit that each side shows, and the one that its lines take their origins from.
    fn find(&self, inputs: [&Text; 2]) -> Result<Found, VcsError> {
        match self {
            Self::Native { path, rev, repo } => {
                let repo = repo.take();
                merge_session::origin::find_diff(repo, path, rev.as_ref(), inputs)
            }
            Self::Tool { paths, title, cwd, repo } => {
                let repo = repo.take();
                let paths = paths.each_ref().map(|path| cwd.join(path));
                merge_session::origin::find_diff_tool(repo, &paths, title.as_deref(), cwd, inputs)
            }
            Self::Versions { path, commits, repo } => {
                merge_session::origin::find_versions(repo.take(), path, commits.clone(), inputs)
            }
        }
    }
}

/// A pane's annotation and the text it describes, the pane's text when the window opened.
#[derive(Clone)]
struct Carried {
    text: Text,
    annotation: Arc<Annotation>,
    /// The origin of the lines the user changes: jj's `@`, when the pane shows it. In each
    /// other pane a changed line has none.
    changed: Option<Arc<LineOrigin>>,
}

#[derive(Debug, Clone)]
pub struct DiffSettings {
    /// The window title; [`strings::APP_NAME`] without one.
    pub title: Option<String>,
    /// The heading of the right side, in place of the path of its file.
    pub right_heading: Option<String>,
    /// The names of the sides in a patch, left then right, where the name in the heading is
    /// not the name of the file.
    pub patch_names: [Option<String>; 2],
    pub options: DiffOptions,
    /// Watch both files for changes on disk (spec §6.1). Tests call
    /// [`DiffWindow::disk_changed`] instead.
    pub watch: bool,
    pub typography: Typography,
    /// The size the window opens at; no larger than its display.
    pub window_size: Size<Pixels>,
    /// Where the sides' line origins come from; none without a lookup.
    pub origins: Option<DiffLookup>,
    /// Whether the panes open with the origin column (spec §6.4).
    pub origin_column: Visibility,
    /// The ID that names a jj revision in the headings and the origin column (spec §6.4).
    pub revision_id: IdKind,
    /// The windows' appearance (spec §6.4).
    pub theme: merge_config::settings::Theme,
    /// The tones' colours (spec §6.4).
    pub colours: Colours,
    /// The repository the files lie in, which the status bar names; none outside one.
    pub repo: Option<RepoKind>,
    /// The panes colour their text by the language their file names name (spec §6.4).
    pub syntax: Syntax,
    /// The most bytes a side read from disk may hold (spec §4.1).
    pub limit: ByteLimit,
    /// The panes open with soft wrap, for sides of up to [`SOFT_WRAP_MAX_LINES`] lines.
    pub soft_wrap: bool,
    /// Whether the panes open with their whitespace shown (spec §5).
    pub whitespace: Visibility,
    /// Whether the panes frame their lookalike characters (spec §5).
    pub lookalikes: Visibility,
    /// Whether the panes open with their unchanged regions collapsed (spec §5).
    pub collapsing: Collapsing,
    /// Whether the window opens side by side or unified (spec §5).
    pub layout: DiffLayout,
    /// When the panes show their scrollbars (spec §6.4).
    pub scrollbars: Scrollbars,
    /// The run's working directory, which relative paths resolve against; none when the
    /// process has none.
    pub cwd: Option<PathBuf>,
    /// A side is a copy this tool deletes after the run, opened read-only: a banner says so
    /// (spec §7.1).
    pub temporary: Option<merge_session::diff_tool::Tool>,
    /// The jj working copy each save snapshots: in triad's own runs in a jj repository
    /// (spec §6.1). None when jj or git ran triad as its tool, since the run is theirs.
    pub working_copy: Option<WorkingCopy>,
    /// The lines, left then right, whose difference the window opens on; the first
    /// difference without them, or when no difference holds them.
    pub open_at: Option<[Range<usize>; 2]>,
    /// What the banner over the right side's conflict markers offers (spec §6.1).
    pub conflict_help: ConflictHelp,
    /// Where the sides' stored conflicts come from, which open in the merge window in place
    /// of this one (spec §7.5.4).
    pub merge: Option<Box<ConflictMerge>>,
    /// Why the conflict that would have opened in the merge window did not.
    pub failed: Option<SharedString>,
    pub chrome: Chrome,
    /// The measured run `TRIAD_MEASURE` asks for (DESIGN.md §A6.7); none outside one.
    pub measure: Option<crate::measure::Measure>,
}

impl Default for DiffSettings {
    fn default() -> Self {
        Self {
            title: None,
            right_heading: None,
            patch_names: [None, None],
            options: DiffOptions::default(),
            watch: false,
            typography: Typography::default(),
            window_size: crate::window_size(merge_config::settings::DEFAULT_WINDOW_SIZE),
            origins: None,
            origin_column: Visibility::Hidden,
            revision_id: IdKind::default(),
            theme: merge_config::settings::Theme::System,
            colours: DEFAULT_COLOURS,
            repo: None,
            syntax: Syntax::Highlighted,
            limit: ByteLimit::DEFAULT,
            soft_wrap: false,
            whitespace: Visibility::Hidden,
            lookalikes: Visibility::Shown,
            collapsing: Collapsing::default(),
            layout: DiffLayout::SideBySide,
            scrollbars: Scrollbars::Always,
            cwd: None,
            temporary: None,
            working_copy: None,
            open_at: None,
            conflict_help: ConflictHelp::None,
            merge: None,
            failed: None,
            chrome: Chrome::Window,
            measure: None,
        }
    }
}

/// The answers when the window closes with unsaved edits, in button order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Closing {
    Save,
    Discard,
    KeepEditing,
}

const CLOSING: [Closing; 3] = [Closing::Save, Closing::Discard, Closing::KeepEditing];

/// The current difference whose filler rows take the edge bar.
#[derive(Clone, Copy, PartialEq)]
struct FillerMark {
    region: RegionIx,
    /// The edge bar's colour.
    colour: Hsla,
    /// Whether the rows show the jump's frame.
    framed: bool,
}

/// A [`LineMark`] with no lines on its side: it marks the filler rows above `line`.
struct GapMark {
    line: usize,
    mark: GutterMark,
    fill: Option<Hsla>,
}

struct Pane {
    origin: Origin,
    /// The name in the heading, in place of the origin's.
    heading: Option<String>,
    editor: Entity<EditorState>,
    recorded: Recorded,
    bands: RangeDecorationCollection,
    /// The host's marks beside the pane's lines.
    line_marks: RangeDecorationCollection,
    /// The bytes of the tinted marks and their colours: bands and changed characters that
    /// start in them take the colour.
    tints: Vec<(Range<usize>, Hsla)>,
    /// The host's marks on the filler rows above a line, for changes with no lines here.
    gaps: Vec<GapMark>,
    /// The bytes and colours of the bands last set in `bands`.
    painted: Vec<(Range<usize>, Hsla)>,
    /// The characters that differ from the paired line in the other pane (spec §5).
    marks: RangeDecorationCollection,
    /// The frame a jump blinks around its region.
    flash: RangeDecorationCollection,
    /// The fill a search step blinks over the match it reached.
    found: RangeDecorationCollection,
    /// The frames around the pane's lookalike characters (spec §5).
    lookalikes: EditorFrames,
    /// The bar beside the current difference.
    edge: EdgeBar,
    /// Each region's spacer rows in region order, and the fold rows under them, as the editor
    /// stacks them.
    fillers: Vec<RegionSpacer>,
    fold_rows: Vec<FoldRow>,
    /// The current difference whose filler rows take the edge bar.
    filler_mark: Option<FillerMark>,
    /// The steps the pane's search takes.
    steps: SearchSteps,
    read_only: bool,
    /// A prompt about a change on disk is open.
    asking: bool,
    /// The read of the file running after a change on disk, and what follows it.
    reading: Option<(OnRead, Task<()>)>,
    title: SharedString,
    /// The annotation the pane's origins are carried from, once it has loaded.
    annotated: Option<Carried>,
}

/// Whether the window asks to exit once the save has written every side.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterSave {
    Stay,
    Exit,
}

/// What follows a read of a pane's file after a change on disk.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnRead {
    /// Reload a pane without edits; ask first in a pane with edits.
    Ask,
    /// Reload: the user said so.
    Reload,
}

/// A file read from disk after a change, with the map from the pane's text as it stood when
/// the read began; no map when the texts match.
struct DiskRead {
    text: Result<Text, SessionError>,
    map: Option<LineMap>,
}

/// A region waiting to come into view.
#[derive(Clone, Copy)]
struct Reveal {
    region: RegionIx,
    /// The panes' shared top before the jump, read before the carets move and scroll them.
    top: f32,
    /// The carets moved to the start of a line, so the panes go back to the left edge.
    to_left_edge: bool,
    /// The panes show the region, and go to it again in each frame until the wrap is complete.
    placed: bool,
}

/// The view top a reload keeps (spec §6.1). Both panes take it once they lay out with the
/// new text, and again once the recompute after the reload re-levels them.
#[derive(Clone, Copy)]
struct HeldTop {
    side: Side,
    anchor: TopAnchor,
    /// The panes take it before they next lay out.
    due: bool,
    /// The recompute has landed: this is the last time the panes take it.
    last: bool,
}

/// How far a pane scrolls right and down when it next lays out; an axis left unset keeps
/// the pane's own. A pane reads back its old offset until it lays out, so one call gives it
/// both axes: two calls, one per axis, would undo each other.
#[derive(Clone, Copy, Default, PartialEq)]
struct ScrollTarget {
    left: Option<Pixels>,
    top: Option<Pixels>,
}

impl ScrollTarget {
    fn left(left: Pixels) -> Self {
        Self { left: Some(left), top: None }
    }

    fn top(top: Pixels) -> Self {
        Self { left: None, top: Some(top) }
    }

    fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Take each axis `later` sets.
    fn set(&mut self, later: Self) {
        self.left = later.left.or(self.left);
        self.top = later.top.or(self.top);
    }

    /// The editor's scroll offset for this target over the pane's `offset` now.
    fn over(self, offset: gpui_kit::Point<Pixels>) -> gpui_kit::Point<Pixels> {
        point(self.left.map_or(offset.x, |left| -left), self.top.map_or(offset.y, |top| -top))
    }
}

pub struct DiffWindow {
    /// Where the end of the window goes.
    finish: Finish,
    chrome: Chrome,
    host: Host,
    menu_bar: crate::menu_bar::WindowMenu,
    /// The window's title while this view shows.
    window_title: SharedString,
    /// Keeps the window at `window_size` across a frame triad draws.
    fit: crate::decorations::Fit,
    /// The document, each side's file and its unsaved edits: the source of truth.
    session: DiffSession,
    palette: Palette,
    panes: [Pane; 2],
    /// [`DiffSettings::patch_names`].
    patch_names: [Option<String>; 2],
    comparison: String,
    repo: Option<RepoKind>,
    /// The most bytes a side read from disk may hold.
    limit: ByteLimit,
    status: SharedString,
    recompute: Option<Task<()>>,
    /// The latest save. Each save waits for the one before, so writes to a file land in the
    /// order asked.
    saving: Option<WriteTask>,
    /// Whether the recompute task has taken its snapshot and is diffing it.
    computing: bool,
    /// Navigations and patch copies asked for while the regions lag the text, in order. Each
    /// runs once the recompute installs; an edit drops them.
    waiting: Vec<Waiting>,
    /// Whether the window shows the two panes or the unified pane (spec §5).
    layout: DiffLayout,
    /// The unified pane while it shows; made again each time it opens.
    unified: Option<UnifiedPane>,
    /// When the panes' scrollbars show, for a unified pane made later.
    scrollbar_mode: ScrollbarMode,
    /// The region navigation last made current, on the side it started from, and the caret
    /// it left there. While that caret stays put, the region is current: an empty region
    /// holds no line, so the caret alone cannot name it.
    pinned: Option<Pin>,
    /// The pane that last took the focus: its caret names the current difference.
    active: Side,
    /// The blink of the region a jump reached.
    flash: Flash<RegionIx>,
    /// The blink of the match a search step reached: its pane and bytes.
    found: Flash<(Side, usize, usize)>,
    /// Why edits here do not last, when they do not.
    banner: Option<SharedString>,
    /// The sides' conflict markers, and the merge window that resolves them.
    resolving: Resolving,
    cards: Cards,
    /// The config file's bad lines, which the settings banner shows.
    settings_errors: Option<SharedString>,
    /// Each pane's scroll top after the last sync, left then right.
    synced: [Pixels; 2],
    /// The scroll offset each pane takes when it next lays out, left then right.
    targets: [ScrollTarget; 2],
    /// Where the panes stood sideways at the last sync, left as the rows and right as the
    /// result.
    sideways_sync: ScrollSync,
    /// The right pane's scroll, for the ruler's thumb.
    ruler_feed: scrollbars::Feed,
    ruler_drag: ruler::Dragging,
    /// The right pane's tinted line marks, in line order: the ruler shows their lines in
    /// their colours.
    ruler_tints: Vec<(Range<usize>, Hsla)>,
    /// Whether the panes wrap long lines.
    wrap: Wrap,
    /// Whether both panes show their whitespace (spec §5).
    whitespace: Visibility,
    /// What the wrapped panes' spacers were levelled for; `None` until they are, and after
    /// the regions change.
    wrap_fit: Option<WrapFit>,
    /// The region `go_to` moved to, which both panes scroll into view once laid out.
    reveal: Option<Reveal>,
    /// The view top a reload keeps, until the recompute after it re-levels the panes.
    held_top: Option<HeldTop>,
    /// The collapsed unchanged regions.
    collapse: Collapse,
    /// How far the left pane's first row sits below the top of the copy buttons' column.
    gutter_offset: Pixels,
    typography: Typography,
    /// Each pane's origins, carried onto its text at the last installed recompute, and
    /// their column.
    origin_column: OriginColumn,
    colouring: Colouring,
    /// The chunked highlighter of each pane, the unified pane's included; none without a
    /// language. The panes share its grammar.
    highlighter: Option<InputHighlighterFactory>,
    measuring: measuring::Measuring,
    _watch: Option<Watch>,
    _subscriptions: Vec<Subscription>,
}

/// The diff window's collapsed unchanged regions (spec §5).
struct Collapse {
    on: bool,
    /// The lines a collapsed region keeps at each end that faces a change.
    context: usize,
    /// The regions the user opened.
    opened: Opened,
    /// The folds the panes show.
    folds: Vec<Fold>,
}

impl Collapse {
    fn new(collapsing: Collapsing) -> Self {
        Self {
            on: collapsing.on,
            context: collapsing.context_lines,
            opened: Opened::default(),
            folds: Vec::new(),
        }
    }

    /// Open the folds `patches` to `side` touch, and move the opened regions past them, as
    /// [`Opened::note_patches`] does.
    fn note_edits<S: AsRef<str>>(
        &mut self,
        side: Side,
        patches: &[TextPatch],
        line_start: impl Fn(usize) -> (usize, usize),
        slice: impl Fn(Range<usize>) -> S,
    ) {
        if self.on {
            self.opened.note_patches(&self.folds, side, patches, line_start, slice);
        }
    }
}

/// A step to the next or previous difference, from `side`'s current region.
#[derive(Clone, Copy)]
struct Navigation {
    step: fn(&DiffDocument, RegionIx) -> Option<RegionIx>,
    side: Side,
}

/// Where a host sends the panes of a diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStep {
    First,
    Previous,
    Next,
    Last,
}

/// What a patch copy holds (spec §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PatchTarget {
    /// Every difference.
    File,
    /// The difference holding the caret of the pane it started from.
    Difference,
}

/// A command that needs the regions of the current text.
#[derive(Clone, Copy)]
enum Waiting {
    Step(Navigation),
    CopyPatch(PatchTarget, Side),
}

/// Open a diff window. The task fails with [`crate::OpenError::Window`] when the platform refuses a
/// window. The end of the window goes to `finish`. This compares the files on the calling thread.
/// The product compares them off the UI thread and calls [`open_compared`].
pub fn open(
    left: DiffFile,
    right: DiffFile,
    settings: DiffSettings,
    finish: Finish,
    cx: &mut App,
) -> Opening<DiffWindow> {
    let compared = Compared::new([left, right], settings.options.clone());
    open_compared(compared, settings, finish, cx)
}

/// [`open`] on files that are compared already, under the options of `settings`.
pub(crate) fn open_compared(
    compared: Compared,
    settings: DiffSettings,
    finish: Finish,
    cx: &mut App,
) -> Opening<DiffWindow> {
    let text = settings.typography.size;
    if let Err(over) =
        crate::window::apply_look(settings.theme, &settings.colours, text, &finish, cx)
    {
        return Task::ready(Err(over));
    }
    let options = WindowOptions {
        window_bounds: Some(crate::window_bounds(settings.window_size, cx)),
        ..crate::menu_bar::window_options(cx)
    };
    crate::window::open_window(options, &finish.clone(), cx, move |window, cx| {
        let view = build_compared(compared, &settings, finish, window, cx);
        show(&view, window, cx);
        view
    })
}

/// Two files with their differences, which a view of them starts from.
#[derive(Debug)]
pub(crate) struct Compared {
    files: [DiffFile; 2],
    doc: DiffDocument,
    /// Whether each side holds a conflict's first marker.
    markers: [bool; 2],
}

impl Compared {
    /// Compare `files`. The cost grows with their size, so large files belong off the UI thread.
    pub(crate) fn new(mut files: [DiffFile; 2], options: DiffOptions) -> Self {
        let [left, right] = &mut files;
        share_fallback(&mut [&mut left.text, &mut right.text]);
        let [left, right] = files.each_ref().map(|file| &file.text);
        let doc = DiffDocument::new(left, right, options);
        let markers = held_markers([left, right]);
        Self { files, doc, markers }
    }
}

/// The diff window's view on `compared`, files compared under the options of `settings`, built in
/// `window`, on its first difference.
pub(crate) fn build_compared(
    compared: Compared,
    settings: &DiffSettings,
    finish: Finish,
    window: &mut Window,
    cx: &mut App,
) -> Entity<DiffWindow> {
    let view = cx.new(|cx| DiffWindow::new(compared, settings, finish, window, cx));
    view.update(cx, |this, cx| {
        // Also records each pane's filler rows, which the edge bar marks.
        this.set_spacers(cx);
        let wanted = settings
            .open_at
            .as_ref()
            .and_then(|lines| change_holding(this.session.document(), lines));
        if let Some(region) = wanted.or_else(|| first_change(this.session.document())) {
            this.go_to(region, Side::Left, window, cx);
        }
        if this.layout == DiffLayout::Unified {
            this.show_unified(window, cx);
            if let Some(region) = wanted {
                this.go_to_unified(region, window, cx);
            }
        }
    });
    view
}

/// Make `view` the one `window` shows: its title, its focus and its close.
pub(crate) fn show(view: &Entity<DiffWindow>, window: &mut Window, cx: &mut App) {
    window.set_window_title(&view.read(cx).window_title);
    // Keys reach the window only through a focused element: the unified pane when it shows.
    // While it waits on a recompute, the recompute gives it the focus.
    let view_ref = view.read(cx);
    let editor =
        view_ref.unified.as_ref().map_or(&view_ref.panes[0].editor, UnifiedPane::editor).clone();
    editor.update(cx, |state, cx| state.focus(window, cx));
    let this = view.downgrade();
    crate::closing::on_close(window, cx, move |window, cx| {
        ignore_closed_view(this.update(cx, |this, cx| this.close(window, cx)));
        false
    });
}

/// The title of a window on one file: the path `title` as [`strings::shown_path`] shows it,
/// escaped, or the app's name without one.
pub(crate) fn window_title(title: Option<&str>) -> SharedString {
    title.map_or(SharedString::from(strings::APP_NAME), |title| {
        escaped(&strings::shown_path(title)).into_owned().into()
    })
}

/// The cards of a new window: why the merge window that it stands in for did not open.
fn resolve_cards(
    settings: &DiffSettings,
    panes: &[Pane; 2],
    finish: &Finish,
    cx: &mut App,
) -> Cards {
    let home = panes[index(Side::Left)].editor.focus_handle(cx);
    let mut cards = Cards::new(finish.clone(), home, cx);
    if let Some(reason) = settings.failed.clone() {
        cards.fail(Work::Resolve, reason);
    }
    cards
}

impl DiffWindow {
    /// Whether a side has an edit that is not saved.
    pub(crate) fn any_modified(&self) -> bool {
        self.session.any_modified()
    }

    /// Follow `side`'s editor: its edits, spacer and gutter clicks, and search steps.
    fn subscribe_pane(
        editor: &Entity<EditorState>,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [Subscription; 2] {
        [
            cx.subscribe_in(editor, window, move |this, _, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::Change => this.send_edits(side, window, cx),
                    InputEvent::SpacerClick { line } => {
                        this.open_fold_above(side, *line, cx);
                        this.pick_filler(side, *line, cx);
                        // A click on a gap does what a click on its mark does.
                        if this.pane(side).gaps.iter().any(|gap| gap.line == *line) {
                            cx.emit(MarkClicked { side, line: *line });
                        }
                    }
                    InputEvent::GutterMarkClick { line, column: GutterMarkColumn::Outer } => {
                        cx.emit(MarkClicked { side, line: *line });
                    }
                    InputEvent::GutterMarkClick { line, column: GutterMarkColumn::Inner } => {
                        if move_target(this.session.document(), side, *line).is_some() {
                            this.go_to_other_end(side, *line, window, cx);
                        }
                    }
                    InputEvent::Focus => {
                        this.active = side;
                        this.mark_current(cx);
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {}
                }
            }),
            cx.observe_in(editor, window, move |this, _, window, cx| {
                this.follow_search_step(side, cx);
                if this.focused(window, cx) == Some(side) {
                    this.active = side;
                }
                this.mark_current(cx);
            }),
        ]
    }

    fn new(
        compared: Compared,
        settings: &DiffSettings,
        finish: Finish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Compared { files, doc, markers } = compared;
        let [left, right] = &files;
        Self::load_marks(doc.marking(), window, cx);
        if let Some(lookup) = settings.origins.clone() {
            // Texts share their content, so the copies are O(1).
            let texts = [left.text.clone(), right.text.clone()];
            Self::load_origins(lookup, texts, &finish, window, cx);
        }
        let palette = Palette::new(&settings.colours);
        let language = language_of([left, right], settings.title.as_deref());
        let colouring = Colouring::new(language, settings.syntax);
        // Sides that open past the limit never wrap, though edits may shorten them.
        let wrap =
            Wrap::new(settings.soft_wrap, [left, right].iter().map(|file| file.text.line_count()));
        let ruler_feed = scrollbars::Feed::default();
        let look = Look {
            presentation: editor_sync::Presentation {
                language: colouring.editor_language(),
                wrap: wrap.wraps(),
                whitespace: settings.whitespace.shown(),
                tabs: settings.typography.tab_size(),
            },
            scrollbars: scrollbars::mode(settings.scrollbars),
            ruler_feed: &ruler_feed,
            tones: palette.tones(cx.theme().is_dark()),
            highlighter: colouring.editor_factory(),
            host_marks: settings.chrome == Chrome::Embedded,
            lookalikes: lookalike_frames::marking(settings.lookalikes.shown(), language),
        };
        let resolving = Resolving::new(settings, markers);
        let mut subscriptions = Vec::with_capacity(SIDES.len());
        let sides = files.each_ref().map(|file| DiffSide {
            path: file.origin.path().map(Path::to_path_buf),
            encoding: file.text.encoding(),
            read_only: file.read_only,
        });
        let [left, right] = files;
        let panes = [(Side::Left, left), (Side::Right, right)].map(|(side, file)| {
            let pane = new_pane(&doc, side, file, &look, window, cx).headed(side, settings);
            subscriptions.extend(Self::subscribe_pane(&pane.editor, side, window, cx));
            pane
        });
        subscriptions.push(cx.observe_window_activation(window, |this, _, cx| {
            // Another window may have changed the menu bar meanwhile.
            this.menu_bar.forget();
            cx.notify();
        }));
        let cards = resolve_cards(settings, &panes, &finish, cx);
        let comparison = strings::diff_comparison(&settings.options);
        let watch = settings.watch.then(|| watch_panes(&panes, settings, window, cx));
        let origin_column =
            OriginColumn::new(SIDES.len(), 0, settings.origin_column, settings.revision_id);
        Self {
            finish,
            chrome: settings.chrome,
            host: Host::default(),
            menu_bar: crate::menu_bar::WindowMenu::new(cx),
            fit: crate::decorations::Fit::default(),
            colouring,
            highlighter: look.highlighter.clone(),
            status: strings::diff_status(settings.repo, differences(&doc), &comparison).into(),
            repo: settings.repo,
            limit: settings.limit,
            session: DiffSession::new(doc, sides, settings.working_copy.clone()),
            panes,
            patch_names: settings.patch_names.clone(),
            comparison,
            recompute: None,
            saving: None,
            computing: false,
            waiting: Vec::new(),
            layout: settings.layout,
            unified: None,
            scrollbar_mode: look.scrollbars,
            pinned: None,
            active: Side::Left,
            flash: Flash::default(),
            found: Flash::default(),
            banner: settings.temporary.map(strings::temporary_banner),
            resolving,
            window_title: window_title(settings.title.as_deref()),
            cards,
            settings_errors: None,
            synced: [Pixels::ZERO; 2],
            targets: [ScrollTarget::default(); 2],
            sideways_sync: ScrollSync::default(),
            ruler_feed,
            ruler_drag: ruler::Dragging::default(),
            ruler_tints: Vec::new(),
            wrap,
            whitespace: settings.whitespace,
            wrap_fit: None,
            reveal: None,
            held_top: None,
            collapse: Collapse::new(settings.collapsing),
            gutter_offset: Pixels::ZERO,
            typography: settings.typography.clone(),
            palette,
            origin_column,
            measuring: measuring::Measuring::new(settings.measure),
            _watch: watch,
            _subscriptions: subscriptions,
        }
    }

    #[must_use]
    pub fn document(&self) -> &DiffDocument {
        self.session.document()
    }

    /// Show `menu` on a right-click in the pane of `side`, in place of the editor's own menu.
    pub fn set_pane_menu(&mut self, side: Side, menu: PaneMenu) {
        self.host.pane_menu = Some((side, menu));
    }

    /// The lines of the changed region under the pointer at the last right-click in the pane
    /// of `side`, left then right. Without one, the region at the caret.
    #[must_use]
    pub fn changed_lines_at_menu(&self, side: Side, cx: &App) -> Option<[Range<usize>; 2]> {
        let editor = self.pane(side).editor.read(cx);
        let at = editor.context_menu_offset().unwrap_or_else(|| editor.cursor());
        let region = held_region(self.session.document(), self.pinned, side, at);
        let r = self.session.document().regions().get(region.get())?;
        (r.kind == Kind2::Changed).then(|| [r.lines(Side::Left), r.lines(Side::Right)])
    }

    /// The lines, from 0, end excluded, that the selection in the pane of `side` touches,
    /// while that pane has the focus. None for a caret without a selection.
    #[must_use]
    pub fn focused_selection_lines(
        &self,
        side: Side,
        window: &Window,
        cx: &App,
    ) -> Option<Range<usize>> {
        let editor = self.pane(side).editor.read(cx);
        let selected = editor.selected_range();
        if selected.is_empty() || !editor.focus_handle(cx).is_focused(window) {
            return None;
        }
        let text = editor.text();
        let first = text.offset_to_point(selected.start).row;
        let end = text.offset_to_point(selected.end);
        // A selection that ends at the start of a line does not touch that line.
        Some(first..if end.column == 0 { end.row } else { end.row + 1 })
    }

    /// Show `marks` beside each pane's lines, left then right, in place of the marks before.
    pub fn set_line_marks(&mut self, marks: [Vec<LineMark>; 2], cx: &mut Context<Self>) {
        let tones = self.palette.tones(cx.theme().is_dark()).clone();
        let (muted, ink) = (cx.theme().muted_foreground, cx.theme().foreground);
        let [_, right] = &marks;
        self.ruler_tints = right
            .iter()
            .filter(|mark| mark.tint)
            .map(|mark| (mark.lines.clone(), mark.colour))
            .collect();
        self.ruler_tints.sort_by_key(|(lines, _)| lines.start);
        for (side, marks) in SIDES.into_iter().zip(marks) {
            let text = self.pane(side).editor.read(cx).text().clone();
            let (gaps, marks): (Vec<_>, Vec<_>) =
                marks.into_iter().partition(|mark| mark.lines.is_empty());
            let gaps = gaps
                .into_iter()
                .map(|mark| GapMark {
                    line: mark.lines.start,
                    fill: mark.tint.then(|| tones.translucent(mark.colour)),
                    mark: gutter_mark(&mark, &tones, ink),
                })
                .collect();
            let placed: Vec<_> = marks
                .into_iter()
                .filter(|mark| !mark.lines.is_empty() && mark.lines.start < text.lines_len())
                .map(|mark| {
                    let last = mark.lines.end.min(text.lines_len()) - 1;
                    (text.line_start_offset(mark.lines.start)..text.line_end_offset(last), mark)
                })
                .collect();
            let tints = placed
                .iter()
                .filter(|(_, mark)| mark.tint)
                .map(|(bytes, mark)| (bytes.clone(), mark.colour))
                .collect();
            let decorations = placed
                .into_iter()
                .map(|(bytes, mark)| {
                    // A full-line range without a fill paints nothing but its mark.
                    RangeDecoration::new(bytes)
                        .with_style(RangeDecorationStyle::FullLine)
                        .with_color(gpui_kit::transparent_black())
                        .with_gutter_mark(gutter_mark(&mark, &tones, ink).clickable())
                })
                .collect();
            let pane = self.pane_mut(side);
            pane.tints = tints;
            pane.gaps = gaps;
            let notes = filler_notes(pane, muted);
            pane.line_marks.set(decorations, cx);
            pane.editor.update(cx, |state, cx| state.set_spacer_notes(notes, cx));
            self.refresh_bands(side, cx);
            self.refresh_marks(side, cx);
        }
        cx.notify();
    }

    /// Make the difference that holds `lines`, left then right, current, and bring it into
    /// view. Lines that no difference holds do nothing.
    /// Bring the change that holds `lines` into view as a jump does, and leave the carets,
    /// the selection and the sideways scroll.
    pub fn reveal_lines(&mut self, lines: &[Range<usize>; 2], cx: &mut Context<Self>) {
        if let Some(region) = change_holding(self.session.document(), lines) {
            self.set_reveal(region, false, cx);
            cx.notify();
        }
    }

    /// Bring `region` into view at the next layout. A reveal that still waits keeps the top
    /// the view showed last.
    fn set_reveal(&mut self, region: RegionIx, to_left_edge: bool, cx: &App) {
        let reveal = match self.reveal {
            Some(waiting) if !waiting.placed => {
                Reveal { region, to_left_edge: waiting.to_left_edge || to_left_edge, ..waiting }
            }
            _ => {
                let top = f32::from(self.shared_top(cx));
                Reveal { region, top, to_left_edge, placed: false }
            }
        };
        self.reveal = Some(reveal);
    }

    pub fn go_to_lines(
        &mut self,
        lines: &[Range<usize>; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(region) = change_holding(self.session.document(), lines) {
            self.go_to(region, Side::Right, window, cx);
            self.mark_current(cx);
        }
    }

    /// The colour of the band behind `line`, from 0, in `side`'s pane, if one lies there.
    #[must_use]
    pub fn band_at(&self, side: Side, line: usize, cx: &App) -> Option<Hsla> {
        let text = self.pane(side).editor.read(cx).text();
        let byte = (line < text.lines_len()).then(|| text.line_start_offset(line))?;
        tint_at(&self.pane(side).painted, byte)
    }

    /// The colour of the ruler's mark across `line`, from 0, of the right pane, if one lies
    /// there.
    #[must_use]
    pub fn ruler_at(&self, line: usize, cx: &App) -> Option<Hsla> {
        self.ruler_strip().colour_at(line, self.palette.tones(cx.theme().is_dark()))
    }

    #[must_use]
    pub fn editor(&self, side: Side) -> &Entity<EditorState> {
        &self.pane(side).editor
    }

    /// The bytes of `side` that its lookalike frames cover now.
    #[must_use]
    pub fn lookalike_frames(&self, side: Side, cx: &App) -> Vec<Range<usize>> {
        self.pane(side).lookalikes.ranges(cx)
    }

    /// The bytes of the unified pane that its lookalike frames cover now; none while it hides.
    #[must_use]
    pub fn unified_lookalike_frames(&self, cx: &App) -> Option<Vec<Range<usize>>> {
        self.unified.as_ref().map(|pane| pane.lookalike_frames(cx))
    }

    /// The unified pane's editor while it shows.
    #[must_use]
    pub fn unified_editor(&self) -> Option<&Entity<EditorState>> {
        self.unified.as_ref().map(UnifiedPane::editor)
    }

    /// The unified pane's lines while it shows.
    #[must_use]
    pub fn unified_view(&self) -> Option<&merge_view::unified::Unified> {
        self.unified.as_ref().map(UnifiedPane::view)
    }

    /// The byte ranges of the unified pane's bands, as its editor holds them; none while it
    /// is hidden.
    #[must_use]
    pub fn unified_band_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.unified.as_ref().map_or_default(|pane| pane.band_ranges(cx))
    }

    /// The byte ranges of `side`'s marks on the characters that differ, as the editor holds
    /// them.
    #[must_use]
    pub fn mark_ranges(&self, side: Side, cx: &App) -> Vec<Range<usize>> {
        self.pane(side).marks.get_ranges(cx)
    }

    /// The byte ranges of `side`'s bands, as the editor holds them.
    #[must_use]
    pub fn band_ranges(&self, side: Side, cx: &App) -> Vec<Range<usize>> {
        self.pane(side).bands.get_ranges(cx)
    }

    /// Whether a diff of a snapshot of the text runs off the UI thread.
    #[must_use]
    pub fn computing(&self) -> bool {
        self.computing
    }

    /// The banner over the panes, if any.
    #[must_use]
    pub fn banner(&self) -> Option<&SharedString> {
        self.banner.as_ref()
    }

    /// Why jj did not snapshot the last save, if it did not.
    #[must_use]
    pub fn snapshot_failed(&self) -> Option<&SharedString> {
        self.cards.lasting(Lasting::Snapshot)
    }

    #[must_use]
    pub fn status_text(&self) -> &SharedString {
        &self.status
    }

    /// The pane's title: its path or revision, with a marker while it has unsaved edits.
    #[must_use]
    pub fn title(&self, side: Side) -> &SharedString {
        &self.pane(side).title
    }

    /// The origin of `side`'s line `line`: none for a line without one, or before the
    /// origins have loaded.
    #[must_use]
    pub fn origin_cell(&self, side: Side, line: usize) -> Option<OriginCell> {
        self.origin_column.cell(Source::Side(index(side)), Some(line))
    }

    /// Find and annotate both sides off the UI thread, then carry the annotations onto the
    /// panes' text.
    fn load_origins(
        lookup: DiffLookup,
        texts: [Text; 2],
        finish: &Finish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let writing = finish.begin_write();
        cx.spawn_in(window, async move |this, cx| {
            let (texts, annotated) = cx
                .background_spawn(async move {
                    let inputs = texts.each_ref();
                    let found = lookup.find(inputs);
                    // Only the open of the repository can write, so the end of the request does
                    // not wait for the annotation.
                    drop(writing);
                    let annotated = found.map(|found| (found.annotate(&inputs), found.describe()));
                    (texts, annotated)
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.loaded_origins(texts, annotated, window, cx);
            }));
        })
        .detach();
    }

    fn loaded_origins(
        &mut self,
        texts: [Text; 2],
        annotated: Result<(Annotated, Described), VcsError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (annotated, described) = match annotated {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "cannot find the sides' line origins; none show");
                if !is_outside_repository(&error) {
                    self.cards.stay(Lasting::Origins, strings::origins_failed(&describe(&error)));
                    cx.notify();
                }
                return;
            }
        };
        let working_copies: Vec<Option<Arc<LineOrigin>>> = described
            .iter()
            .map(|shown| shown.as_ref().ok()?.as_ref().filter(|origin| origin.working_copy))
            .map(|origin| origin.cloned().map(Arc::new))
            .collect();
        let sources = SIDES.map(|side| Source::Side(index(side)));
        let mut problems = self.origin_column.described(sources, described);
        let sides = SIDES.into_iter().zip(texts).zip(working_copies);
        for (((side, text), changed), annotation) in sides.zip(annotated) {
            match annotation {
                Ok(Some(annotation)) => {
                    self.pane_mut(side).annotated =
                        Some(Carried { text, annotation: Arc::new(annotation), changed });
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%error, ?side, "cannot annotate a side; it shows no origins");
                    problems.push(describe(&error));
                }
            }
        }
        self.cards.stay_if_any(Lasting::Origins, &problems, strings::origins_failed);
        self.schedule_recompute(window, cx);
    }

    /// `side`'s heading as drawn: its title, with its modified marker and without a leading
    /// ID its chip shows, and the revision chip.
    #[must_use]
    pub fn heading_text(&self, side: Side) -> HeadingText {
        self.origin_column.heading(Source::Side(index(side)), &self.pane(side).title)
    }

    /// The revision chip of `side`'s heading: none for a side that shows no commit.
    #[must_use]
    pub fn revision_chip(&self, side: Side) -> Option<RevisionChip> {
        self.heading_text(side).chip
    }

    /// What the recompute carries each pane's annotation from. Cloning shares the texts and
    /// the annotations.
    fn carry_job(&self) -> [Option<Carried>; 2] {
        self.panes.each_ref().map(|pane| pane.annotated.clone())
    }

    /// Show the origins `carried` gives, for the text a recompute just installed.
    fn install_origins(&mut self, carried: [Option<Annotation>; 2]) {
        for (side, annotation) in SIDES.into_iter().zip(carried) {
            let Some(annotation) = annotation else {
                continue;
            };
            self.origin_column.set(Source::Side(index(side)), annotation);
        }
    }

    fn pane(&self, side: Side) -> &Pane {
        &self.panes[index(side)]
    }

    fn pane_mut(&mut self, side: Side) -> &mut Pane {
        &mut self.panes[index(side)]
    }

    /// Send the edits `side`'s editor made to the core.
    fn send_edits(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.pane(side);
        let text = self.session.document().text(side);
        let Some(batch) = editor_sync::take_batch(&pane.editor, &pane.recorded, &text, cx) else {
            return;
        };
        self.collapse.note_edits(
            side,
            &batch.0,
            |byte| {
                let line = text.byte_to_line(byte);
                (line, text.line_to_byte(line))
            },
            |bytes| Cow::from(text.byte_slice(bytes)),
        );
        let before = self.session.document().version();
        match self.session.edit(side, batch) {
            Ok(edited) => self.follow(before, &edited, Caret::Follow, window, cx),
            Err(error) => {
                tracing::error!(%error, ?side, "the core refused an edit; reloading the pane");
                let caret = self.editor(side).read(cx).cursor();
                self.reload(side, caret, window, cx);
            }
        }
    }

    /// Bring `edited`'s side up to date with the core, and recompute once edits pause. A
    /// change took the document past version `before`.
    fn follow(
        &mut self,
        before: u64,
        edited: &Edited,
        caret: Caret,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = edited.side;
        let text = self.panes[index(side)].editor.read(cx).text();
        self.collapse.note_edits(
            side,
            &edited.patches,
            |byte| {
                let line = text.offset_to_point(byte).row;
                (line, text.line_start_offset(line))
            },
            |bytes| Cow::from(text.slice(bytes)),
        );
        let pane = self.pane(side);
        editor_sync::apply_patches(
            &pane.editor,
            &pane.recorded,
            &edited.patches,
            caret,
            window,
            cx,
        );
        self.pane(side).lookalikes.refresh(cx);
        if edited.version != before {
            self.pinned = None;
            self.held_top = None;
            self.waiting.clear();
            self.refresh_title(side);
            self.schedule_recompute(window, cx);
        }
        self.refresh_bands(side, cx);
    }
    /// Give `side`'s editor the core's text, with the caret at `caret`, cut to the text.
    fn reload(&mut self, side: Side, caret: usize, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.session.document().text(side).to_string();
        let pane = self.pane_mut(side);
        editor_sync::reload(&pane.editor, &pane.recorded, text, caret, window, cx);
        pane.lookalikes.refresh(cx);
    }

    /// Recompute the regions [`DIFF_DEBOUNCE`] after the last edit, or at once while a
    /// navigation or a patch copy waits for them.
    fn schedule_recompute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let delay = self.waiting.is_empty().then_some(DIFF_DEBOUNCE);
        self.start_recompute(delay, window, cx);
    }

    /// Recompute the regions off the UI thread after `delay`. Replacing a task still waiting
    /// out its delay cancels it. One diff runs at a time: while one runs, this does nothing,
    /// and a diff that lands for an older text starts the next.
    fn start_recompute(
        &mut self,
        delay: Option<Duration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.computing {
            return;
        }
        self.recompute = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(delay) = delay {
                cx.background_executor().timer(delay).await;
            }
            let Ok((job, origins)) = this.update(cx, |this, _| {
                this.computing = true;
                (this.session.document().recompute(), this.carry_job())
            }) else {
                return;
            };
            let (diffed, (carried, markers, bands)) = cx
                .background_spawn(async move {
                    job.run_with(|diffed, texts| {
                        let bands =
                            SIDES.map(|side| diff::bands_in(diffed, texts[index(side)], side));
                        (carried(&origins, texts), held_markers(texts), bands)
                    })
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                let began = Instant::now();
                this.computing = false;
                if this.session.install(diffed) {
                    this.install_origins(carried);
                    this.resolving.install(markers);
                    if !markers[index(Side::Right)] {
                        this.cards.clear(Work::Resolve);
                    }
                    this.refresh(bands, cx);
                    if this.layout == DiffLayout::Unified {
                        this.show_unified(window, cx);
                    }
                    for waiting in std::mem::take(&mut this.waiting) {
                        match waiting {
                            Waiting::Step(navigation) => this.step(navigation, window, cx),
                            Waiting::CopyPatch(target, side) => {
                                this.copy_patch(target, side, window, cx);
                            }
                        }
                    }
                    this.measure_landing(began);
                } else {
                    this.schedule_recompute(window, cx);
                }
            }));
        }));
    }

    /// Give each pane's gutter its origins, while the column shows: a label per run of its
    /// annotation, whose hover card builds its text when it shows.
    fn refresh_labels(&self, cx: &mut Context<Self>) {
        let size = self.origin_column.size(self.typography.size, cx);
        for side in SIDES {
            let runs = self.origin_column.origins().runs(Source::Side(index(side)));
            let labels = self.origin_column.run_labels(runs, size);
            self.pane(side).editor.update(cx, |state, cx| state.set_line_labels(labels, cx));
        }
    }

    fn toggle_origin_column(
        &mut self,
        _: &ToggleOriginColumn,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.origin_column.toggle();
        self.refresh_labels(cx);
        cx.notify();
    }

    /// Whether the panes wrap long lines. None if a side opened past [`SOFT_WRAP_MAX_LINES`],
    /// because it then never wraps.
    #[must_use]
    pub fn wraps(&self) -> Option<bool> {
        (self.wrap != Wrap::TooLong).then(|| self.wrap.wraps())
    }

    /// Start or stop soft wrap in both panes.
    pub fn set_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.wraps() == Some(!wrap) {
            self.toggle_soft_wrap(&ToggleSoftWrap, window, cx);
        }
    }

    /// Go to a difference of the panes and tell if there is one. The focus stays where it is.
    pub fn go(&mut self, step: DiffStep, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let side = self.focused(window, cx).unwrap_or(Side::Left);
        let doc = self.session.document();
        let mut changes = (0..doc.regions().len())
            .map(RegionIx::new)
            .filter(|region| doc.regions()[region.get()].kind == Kind2::Changed);
        let found = match step {
            DiffStep::First => changes.next(),
            DiffStep::Last => changes.next_back(),
            DiffStep::Next => next_change(doc, self.current(side, cx)),
            DiffStep::Previous => previous_change(doc, self.current(side, cx)),
        };
        let Some(region) = found else { return false };
        let focused = window.focused(cx);
        self.show_change(region, side, window, cx);
        match focused {
            Some(focused) => focused.focus(window, cx),
            None => window.blur(cx),
        }
        true
    }

    /// Turn soft wrap in both panes on or off (spec §5, §6.4). Sides that opened past
    /// [`SOFT_WRAP_MAX_LINES`] never wrap.
    fn toggle_soft_wrap(
        &mut self,
        _: &ToggleSoftWrap,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wrap = self.wrap.toggled();
        if self.wrap == Wrap::TooLong {
            tracing::info!(max_lines = SOFT_WRAP_MAX_LINES, "the sides are too long to wrap");
            return;
        }
        let wrap = self.wrap.wraps();
        for editor in self.editors() {
            editor.update(cx, |state, cx| state.set_soft_wrap(wrap, window, cx));
        }
        // Wrapped panes level once laid out (`level_wrapped`); unwrapped ones level by lines.
        self.set_spacers(cx);
    }

    /// Show or hide the whitespace in both panes (spec §5).
    fn toggle_whitespace(
        &mut self,
        _: &ToggleWhitespace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.whitespace = self.whitespace.toggled();
        let shown = self.whitespace.shown();
        for editor in self.editors() {
            editor.update(cx, |state, cx| state.set_show_whitespaces(shown, window, cx));
        }
        cx.notify();
    }

    /// Collapse every unchanged region, or show them all (spec §5).
    fn toggle_collapse_unchanged(
        &mut self,
        _: &ToggleCollapseUnchanged,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.collapse.on = !self.collapse.on;
        self.collapse.opened.clear();
        self.set_spacers(cx);
        cx.notify();
    }

    /// Open the fold whose row sits above `line` of `side`, if any.
    fn open_fold_above(&mut self, side: Side, line: usize, cx: &mut Context<Self>) {
        let Some(above) = fold::fold_above(&self.collapse.folds, side, line) else {
            return;
        };
        self.collapse.opened.open(above);
        self.set_spacers(cx);
        cx.notify();
    }

    /// Open the folds that hide `line` of `side`. The editor scrolls its caret into view
    /// when it next lays out.
    fn open_folds_at(&mut self, side: Side, line: usize, cx: &mut Context<Self>) {
        let over: Vec<_> = fold::folds_over(&self.collapse.folds, side, line..line + 1).collect();
        if over.is_empty() {
            return;
        }
        for fold in over {
            self.collapse.opened.open(fold);
        }
        self.set_spacers(cx);
        cx.notify();
    }

    /// Turn both panes' syntax colours off or on (spec §6.4).
    fn toggle_syntax(&mut self, _: &ToggleSyntax, _: &mut Window, cx: &mut Context<Self>) {
        self.colouring.toggle();
        let language = self.colouring.editor_language();
        for editor in self.editors() {
            editor.update(cx, |state, cx| state.set_highlighter(language, cx));
        }
    }

    /// Both panes' editors, then the unified pane's while it shows.
    fn editors(&self) -> impl Iterator<Item = Entity<EditorState>> + use<> {
        let unified = self.unified.as_ref().map(|pane| pane.editor().clone());
        SIDES.map(|side| self.editor(side).clone()).into_iter().chain(unified)
    }

    /// Show the unified pane or the two panes (spec §5).
    fn toggle_unified(&mut self, _: &ToggleUnified, window: &mut Window, cx: &mut Context<Self>) {
        match self.layout {
            DiffLayout::SideBySide => {
                self.layout = DiffLayout::Unified;
                self.show_unified(window, cx);
            }
            DiffLayout::Unified => {
                self.layout = DiffLayout::SideBySide;
                self.unified = None;
                self.editor(Side::Left).update(cx, |state, cx| state.focus(window, cx));
                self.mark_current(cx);
            }
        }
        cx.notify();
    }

    /// Bring the unified pane up to the current text and regions, or make it with the focus
    /// in it. While the regions lag the text, the recompute that catches up shows it.
    fn show_unified(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.document().regions_current() {
            self.start_recompute(None, window, cx);
            return;
        }
        let tones = self.palette.tones(cx.theme().is_dark());
        if let Some(pane) = &mut self.unified {
            pane.update(self.session.document(), tones, window, cx);
            return;
        }
        let look = UnifiedLook {
            soft_wrap: self.wrap.wraps(),
            whitespace: self.whitespace.shown(),
            scrollbars: self.scrollbar_mode,
            typography: &self.typography,
            tones,
            language: self.colouring.editor_language(),
            highlighter: self.highlighter.clone(),
            lookalikes: self.pane(Side::Left).lookalikes.marking(),
        };
        let pane = UnifiedPane::new(self.session.document(), &look, Self::mark_current, window, cx);
        pane.editor().update(cx, |state, cx| state.focus(window, cx));
        self.unified = Some(pane);
        self.mark_current(cx);
        cx.notify();
    }

    /// The View menu items this window ticks. It has no base pane and no result.
    fn view_ticks(&self) -> crate::ViewTicks {
        crate::ViewTicks {
            origin_column: self.origin_column.shown(),
            origins_loaded: self.origin_column.origins().loaded(),
            syntax: self.colouring.shown(),
            soft_wrap: self.wrap.wraps(),
            whitespace: self.whitespace.shown(),
            collapse_unchanged: self.collapse.on,
            unified: self.layout == DiffLayout::Unified,
            ..crate::ViewTicks::default()
        }
    }

    /// Redraw both panes' bands, spacers, origins and the status from the core, with each
    /// side's bands, left then right, from the recompute that installed. It built them off
    /// the UI thread.
    fn refresh(&mut self, bands: [Vec<diff::Band>; 2], cx: &mut Context<Self>) {
        self.refresh_labels(cx);
        for (side, bands) in SIDES.into_iter().zip(bands) {
            self.set_bands(side, bands, cx);
            self.refresh_marks(side, cx);
        }
        self.collapse.opened.renew(self.session.document());
        self.set_spacers(cx);
        if self.session.document().regions_current()
            && let Some(held) = &mut self.held_top
        {
            held.due = true;
            held.last = true;
        }
        self.status =
            strings::diff_status(self.repo, differences(self.session.document()), &self.comparison)
                .into();
        self.mark_current(cx);
        cx.notify();
    }

    /// Give each pane the spacer rows that level it with the other (spec §5): by lines, or
    /// under soft wrap by the display rows each pane's lines wrap to. With unchanged regions
    /// collapsed, each pane hides its folds' lines and shows a fold row for each. While the
    /// regions lag the text, the folds stay as they are, as the spacers do.
    fn set_spacers(&mut self, cx: &mut Context<Self>) {
        self.wrap_fit = None;
        if self.session.document().regions_current() {
            self.collapse.folds = if self.collapse.on {
                fold::folds(self.session.document(), self.collapse.context, &self.collapse.opened)
            } else {
                Vec::new()
            };
            for side in SIDES {
                let hidden = self.collapse.folds.iter().map(|fold| fold.lines(side)).collect();
                self.editor(side).update(cx, |state, cx| state.set_hidden_lines(hidden, cx));
            }
        }
        let wrapped = self.wrap.wraps();
        let colour = cx.theme().muted_foreground;
        for side in SIDES {
            let tagged: Vec<_> = if wrapped {
                region_spacers_by(self.session.document(), side, self.line_rows(cx)).collect()
            } else {
                region_spacers_by(self.session.document(), side, |_, lines| lines.len()).collect()
            };
            let (rows, fold_rows) = fold::fold_spacers(
                tagged.iter().map(|found| found.spacer),
                &self.collapse.folds,
                side,
            );
            // `fold_spacers` keeps the spacers' order and puts the fold rows after them.
            let pane = &mut self.panes[index(side)];
            pane.fillers = tagged
                .iter()
                .zip(&rows)
                .map(|(found, &spacer)| RegionSpacer { region: found.region, spacer })
                .collect();
            pane.fold_rows = fold_rows;
            let notes = filler_notes(pane, colour);
            let editor = pane.editor.clone();
            crate::spacer_rows::set(&editor, &rows, cx);
            editor.update(cx, |state, cx| state.set_spacer_notes(notes, cx));
        }
        if wrapped {
            self.wrap_fit = Some(self.wrap_fit(cx));
        }
    }

    /// The display rows a run of one side's lines takes in its pane: one per line, or under
    /// soft wrap the rows each line wraps to.
    fn line_rows<'a>(&self, cx: &'a App) -> impl Fn(Side, Range<usize>) -> usize + use<'a> {
        let maps = SIDES.map(|side| self.editor(side).read(cx).display_map());
        let wrapped = self.wrap.wraps();
        move |side, lines: Range<usize>| {
            if wrapped {
                let map = maps[index(side)];
                lines.map(|line| map.visible_wrap_row_count_for_buffer_line(line)).sum()
            } else {
                lines.len()
            }
        }
    }

    fn wrap_fit(&self, cx: &App) -> WrapFit {
        SIDES.map(|side| self.editor(side).read(cx).display_map().version())
    }

    /// Level wrapped panes again when either wrapped differently since the spacers were set:
    /// after a resize, or once soft wrap first lays out. Runs in prepaint, after both panes
    /// wrapped; the new spacers show from the next frame.
    fn level_wrapped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.wrap.wraps() || self.wrap_fit == Some(self.wrap_fit(cx)) {
            return;
        }
        self.set_spacers(cx);
        window.refresh();
    }

    fn refresh_bands(&mut self, side: Side, cx: &mut Context<Self>) {
        self.set_bands(side, diff::bands(self.session.document(), side), cx);
    }

    /// Paint `bands` on `side`. The editor stores only the span that differs from the
    /// bands it holds, which its edits have moved.
    fn set_bands(&mut self, side: Side, bands: Vec<diff::Band>, cx: &mut Context<Self>) {
        let tones = self.palette.tones(cx.theme().is_dark());
        let decorations = decorations(bands, tones, &self.pane(side).tints);
        let pane = self.pane_mut(side);
        pane.painted = painted(&decorations);
        pane.bands.reconcile(decorations, cx);
    }

    /// Fill the characters the core marks on `side`. While the regions lag the text, the
    /// editor carries the fills through the edits instead.
    fn refresh_marks(&self, side: Side, cx: &mut Context<Self>) {
        if !self.session.document().regions_current() {
            return;
        }
        let colour = self.palette.tones(cx.theme().is_dark()).mark(tone(side));
        let tints = &self.pane(side).tints;
        let marks = self.session.document().marks().side(side).iter().map(|bytes| {
            let colour = tint_at(tints, bytes.start).unwrap_or(colour);
            RangeDecoration::new(bytes.clone())
                .with_style(RangeDecorationStyle::Fill)
                .with_color(colour.opacity(INTRALINE_ALPHA))
        });
        self.pane(side).marks.set(marks.collect(), cx);
    }

    /// Mark the characters that differ off the UI thread: a large file's marks cost more than
    /// its diff (`DESIGN.md` §A4.7).
    fn load_marks(marking: Option<Marking>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(marking) = marking else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let (version, marks) = cx.background_spawn(async move { marking.run() }).await;
            ignore_closed_view(this.update(cx, |this, cx| {
                if this.session.install_marks(version, marks) {
                    for side in SIDES {
                        this.refresh_marks(side, cx);
                    }
                }
            }));
        })
        .detach();
    }

    /// Give `side`'s heading its unsaved-edits marker, or take it away.
    fn refresh_title(&mut self, side: Side) {
        let modified = self.session.modified(side);
        let pane = self.pane_mut(side);
        pane.title = title(&pane.name(), modified);
    }

    /// The side whose editor has the focus: undo and redo act on it.
    fn focused(&self, window: &Window, cx: &App) -> Option<Side> {
        SIDES.into_iter().find(|&side| {
            self.pane(side).editor.read(cx).focus_handle(cx).contains_focused(window, cx)
        })
    }

    /// Open the search of the focused pane, else the left pane's.
    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.focused(window, cx).unwrap_or(Side::Left);
        let editor = match &self.unified {
            Some(pane) => pane.editor(),
            None => &self.pane(side).editor,
        };
        editor.update(cx, |state, cx| {
            state.focus(window, cx);
            state.open_search(false, cx);
        });
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.focused(window, cx) else {
            return;
        };
        self.send_edits(side, window, cx);
        let before = self.session.document().version();
        let edited = self.session.undo(side);
        self.follow(before, &edited, Caret::AtChange, window, cx);
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.focused(window, cx) else {
            return;
        };
        self.send_edits(side, window, cx);
        let before = self.session.document().version();
        let edited = self.session.redo(side);
        self.follow(before, &edited, Caret::AtChange, window, cx);
    }

    /// The region holding the unified pane's caret while it shows, else `side`'s, or the
    /// pinned one.
    fn current(&self, side: Side, cx: &App) -> RegionIx {
        if let Some(pane) = &self.unified
            && let Some(region) = pane.view().region_at(pane.caret_line(cx))
        {
            return region;
        }
        let caret = self.pane(side).editor.read(cx).cursor();
        held_region(self.session.document(), self.pinned, side, caret)
    }

    /// Move both carets to the start of the region `step` finds from the focused side's
    /// current one. While the regions lag the text, the step waits for a recompute, started
    /// at once unless one is already diffing.
    fn navigate(
        &mut self,
        step: fn(&DiffDocument, RegionIx) -> Option<RegionIx>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let navigation = Navigation { step, side: self.focused(window, cx).unwrap_or(Side::Left) };
        if self.session.document().regions_current() {
            self.step(navigation, window, cx);
            return;
        }
        self.wait_for_regions(Waiting::Step(navigation), window, cx);
    }

    /// Run `waiting` once the regions catch up with the text, recomputing them at once unless a
    /// recompute is already diffing.
    fn wait_for_regions(&mut self, waiting: Waiting, window: &mut Window, cx: &mut Context<Self>) {
        self.waiting.push(waiting);
        if !self.computing {
            self.start_recompute(None, window, cx);
        }
    }

    /// Whether a patch can hold a change. Regions that lag the text can get one.
    fn can_copy_patch(&self) -> bool {
        let doc = self.session.document();
        !doc.regions_current() || doc.regions().iter().any(|r| r.kind == Kind2::Changed)
    }

    /// Copy `target` as a patch from the focused pane, once the regions are current.
    fn ask_copy_patch(&mut self, target: PatchTarget, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.focused(window, cx).unwrap_or(Side::Left);
        if self.session.document().regions_current() {
            self.copy_patch(target, side, window, cx);
        } else {
            self.wait_for_regions(Waiting::CopyPatch(target, side), window, cx);
        }
    }

    /// Write `target`'s patch to the clipboard, built off the UI thread, its headers the names
    /// of [`DiffSettings::patch_names`], else the panes' titles without the modified marker. A
    /// patch with no change leaves the clipboard alone, as does a difference copy from a caret
    /// outside any difference.
    fn copy_patch(
        &mut self,
        target: PatchTarget,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = match target {
            PatchTarget::File => Scope::File,
            PatchTarget::Difference => Scope::Region(self.current(side, cx)),
        };
        let Some(patching) = self.session.document().patching(scope) else {
            return;
        };
        let [left, right] = SIDES.map(|side| {
            let name = self.patch_names[index(side)].as_deref();
            name.map_or_else(|| self.pane(side).origin.name(), Cow::Borrowed).into_owned()
        });
        cx.spawn_in(window, async move |_, cx| {
            let patch = cx
                .background_spawn(async move {
                    patching.run(DEFAULT_CONTEXT, Titles { left: &left, right: &right })
                })
                .await;
            if !patch.is_empty() {
                // Only a closed app fails the update, and then no clipboard is left to fill.
                let _ = cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(patch)));
            }
        })
        .detach();
    }

    /// Take `navigation`'s step over the installed regions and blink the region it reaches.
    /// A step that finds nothing stays on the current region, and blinks it if it is a
    /// difference, so a lone difference still shows.
    fn step(&mut self, navigation: Navigation, window: &mut Window, cx: &mut Context<Self>) {
        let Navigation { step, side } = navigation;
        let from = self.current(side, cx);
        let to = step(self.session.document(), from).or_else(|| {
            self.session
                .document()
                .regions()
                .get(from.get())
                .is_some_and(|region| region.kind == Kind2::Changed)
                .then_some(from)
        });
        if let Some(region) = to {
            self.show_change(region, side, window, cx);
        }
    }

    /// Go to `region` in the layout that shows, with the focus in `side`.
    fn show_change(
        &mut self,
        region: RegionIx,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.unified.is_some() {
            self.go_to_unified(region, window, cx);
        } else {
            self.go_to(region, side, window, cx);
            self.start_flash(region, cx);
        }
    }

    /// Move the unified pane's caret to the start of `region`, while the pane shows.
    fn go_to_unified(&self, region: RegionIx, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = &self.unified
            && let Some(line) = pane.view().first_line(region)
        {
            pane.go_to_line(line, window, cx);
        }
    }

    /// Move both carets to the start of `region` and make it current, with the focus in `side`.
    fn go_to(&mut self, region: RegionIx, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let at = region_bytes(self.session.document(), side, region).start;
        self.go_to_at(region, side, at, window, cx);
    }
    /// Goes to `region` as `go_to` does, with `side`'s caret at byte `at` inside it.
    fn go_to_at(
        &mut self,
        region: RegionIx,
        side: Side,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let other = region_bytes(self.session.document(), side.other(), region).start;
        // Read before the carets move, as each caret's own scroll moves its pane.
        self.set_reveal(region, true, cx);
        // Moving a caret focuses its editor, so `side` goes last and keeps the focus.
        for (to, at) in [(side.other(), other), (side, at)] {
            self.pane(to).editor.update(cx, |state, cx| {
                let position = state.text().offset_to_position(at);
                state.set_cursor_position(position, window, cx);
            });
        }
        self.pinned = Some(Pin { side, region, caret: at });
        self.held_top = None;
        cx.notify();
    }

    /// Go to the other end of the move whose end on `side` holds `line`, as a jump does, with
    /// the focus in the other pane. A line outside every move's end does nothing.
    fn go_to_other_end(
        &mut self,
        side: Side,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = move_target(self.session.document(), side, line) {
            self.go_to_at(target.region, side.other(), target.at, window, cx);
            self.start_flash(target.region, cx);
        }
    }

    /// Go to the other end of the move the focused pane's caret sits in.
    fn go_to_move_end(&mut self, _: &GoToMoveEnd, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.focused(window, cx) else {
            return;
        };
        let state = self.pane(side).editor.read(cx);
        let line = state.text().offset_to_point(state.cursor()).row;
        self.go_to_other_end(side, line, window, cx);
    }

    /// Blink a frame around `region` in each pane where it has lines (the editor drops an
    /// empty range): shown and hidden in turn, starting shown and ending hidden.
    fn start_flash(&mut self, region: RegionIx, cx: &mut Context<Self>) {
        Flash::start(self, region, |this| &mut this.flash, Self::paint_flash, cx);
    }

    /// Frame the blinking region in both panes, on the blink's shown steps.
    fn paint_flash(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .flash
            .lit()
            .filter(|region| region.get() < self.session.document().regions().len());
        let border = self.palette.tones(cx.theme().is_dark()).current();
        for side in SIDES {
            let frame = shown.map(|region| {
                blink::region_frame(region_bytes(self.session.document(), side, region), border)
            });
            self.pane(side).flash.set(frame.into_iter().collect(), cx);
        }
        self.mark_current(cx);
        cx.notify();
    }

    /// Put the edge bar beside the current difference: in the unified pane while it shows,
    /// else in each pane where the difference has lines. The bar shows at rest and blinks
    /// with a jump's frame. While the regions lag the text the bar stays where it is, as the
    /// bands do, until the recompute lands.
    /// In embedded chrome, tell the host of a changed region now in hand, once.
    fn pick(&mut self, side: Side, region: Option<RegionIx>, cx: &mut Context<Self>) {
        if self.chrome != Chrome::Embedded || region == self.host.picked {
            return;
        }
        self.host.picked = region;
        if let Some(r) =
            region.and_then(|region| self.session.document().regions().get(region.get()))
        {
            let lines = [r.lines(Side::Left), r.lines(Side::Right)];
            cx.emit(ChangePicked { side, lines });
        }
    }

    /// A click on the filler rows above `line` of `side` puts their changed region in hand.
    fn pick_filler(&mut self, side: Side, line: usize, cx: &mut Context<Self>) {
        let doc = self.session.document();
        let region = self.pane(side).fillers.iter().find_map(|filler| {
            let changed =
                doc.regions().get(filler.region.get()).is_some_and(|r| r.kind == Kind2::Changed);
            (filler.spacer.line == line && changed).then_some(filler.region)
        });
        if region.is_some() {
            // A second click on the same gap puts it in hand again.
            self.host.picked = None;
            self.pick(side, region, cx);
        }
    }

    fn mark_current(&mut self, cx: &mut Context<Self>) {
        if !self.session.document().regions_current() {
            return;
        }
        let colour = self.palette.tones(cx.theme().is_dark()).current();
        if let Some(pane) = &mut self.unified {
            pane.mark_current(self.session.document(), colour, cx);
            return;
        }
        let region = self.current(self.active, cx);
        let doc = self.session.document();
        let changed = doc.regions().get(region.get()).is_some_and(|r| r.kind == Kind2::Changed);
        let caret = (self.active, self.pane(self.active).editor.read(cx).cursor());
        if self.host.picked_at != Some(caret) {
            self.host.picked_at = Some(caret);
            self.pick(self.active, changed.then_some(region), cx);
        }
        let doc = self.session.document();
        let shown = changed && (!self.flash.running() || self.flash.lit().is_some());
        let framed = self.flash.lit() == Some(region);
        let muted = cx.theme().muted_foreground;
        for side in SIDES {
            let bytes = shown.then(|| region_bytes(doc, side, region));
            // The frame goes round the filler rows only where the region has no lines.
            let empty = bytes.as_ref().is_some_and(Range::is_empty);
            let pane = &mut self.panes[index(side)];
            pane.edge.show(bytes, colour, cx);
            let mark = shown
                .then_some(FillerMark { region, colour, framed: framed && empty })
                .filter(|_| pane.fillers.iter().any(|f| f.region == region));
            if mark != pane.filler_mark {
                pane.filler_mark = mark;
                let notes = filler_notes(pane, muted);
                pane.editor.update(cx, |state, cx| state.set_spacer_notes(notes, cx));
            }
        }
    }

    /// Blink the match `side`'s search stepped to, if it stepped.
    fn follow_search_step(&mut self, side: Side, cx: &mut Context<Self>) {
        let pane = &mut self.panes[index(side)];
        let update = pane.steps.observe(pane.editor.read(cx));
        if let Some(line) = update.unfold {
            self.open_folds_at(side, line, cx);
        }
        if let Some(bytes) = update.reached {
            let target = (side, bytes.start, bytes.end);
            Flash::start(self, target, |this| &mut this.found, Self::paint_found, cx);
        }
    }

    /// Fill the blinking match, on the blink's shown steps.
    fn paint_found(&mut self, cx: &mut Context<Self>) {
        let lit = self.found.lit();
        let colour = self.palette.tones(cx.theme().is_dark()).current();
        for side in SIDES {
            let fill = lit
                .filter(|&(at, ..)| at == side)
                .map(|(_, start, end)| blink::match_flash(start..end, colour));
            self.pane(side).found.set(fill.into_iter().collect(), cx);
        }
        cx.notify();
    }

    /// The byte ranges `side`'s pane fills now after a search step.
    #[must_use]
    pub fn find_flashes(&self, side: Side, cx: &App) -> Vec<Range<usize>> {
        self.pane(side).found.get_ranges(cx)
    }

    /// The byte ranges beside which `side`'s pane draws the edge bar.
    #[must_use]
    pub fn edge_bars(&self, side: Side, cx: &App) -> Vec<Range<usize>> {
        self.pane(side).edge.ranges(cx)
    }

    /// `side`'s spacer notes that carry the edge bar: their line, rows and whether the jump's
    /// frame goes round them.
    #[must_use]
    pub fn filler_bars(&self, side: Side, cx: &App) -> Vec<(usize, usize, bool)> {
        self.editor(side)
            .read(cx)
            .spacer_notes()
            .iter()
            .filter(|note| note.edge().is_some())
            .map(|note| (note.line(), note.rows(), note.border().is_some()))
            .collect()
    }

    /// The byte ranges beside which the unified pane draws the edge bar; none while it is
    /// hidden.
    #[must_use]
    pub fn unified_edge_bars(&self, cx: &App) -> Vec<Range<usize>> {
        self.unified.as_ref().map_or_default(|pane| pane.edge_ranges(cx))
    }

    /// Whether a frame is blinking after a jump.
    #[must_use]
    pub fn flashing(&self) -> bool {
        self.flash.running()
    }

    /// Whether `side`'s file holding `text`, in the pane's encoding, would be the window's
    /// own save: one written, or one being written.
    #[must_use]
    pub fn is_own_write(&self, side: Side, text: &str) -> bool {
        self.session.is_own_write(side, text)
    }

    /// The byte ranges `side`'s pane frames now.
    #[must_use]
    pub fn flash_frames(&self, side: Side, cx: &App) -> Vec<Range<usize>> {
        self.pane(side).flash.get_ranges(cx)
    }

    /// Write each side with unsaved edits to its own path, as it stands now, off the UI
    /// thread and once the save before has landed, then snapshot the jj working copy when
    /// the run owns one. On a failure, an alert says why and the side keeps its marker; a
    /// failed snapshot leaves the file written and a banner says why. With `AfterSave::Exit`
    /// the window exits once the last save running lands with every side saved.
    fn save(&mut self, after: AfterSave, window: &mut Window, cx: &mut Context<Self>) {
        if after == AfterSave::Exit && (self.hand_back(window, cx) || self.raise_merge(cx)) {
            return;
        }
        for side in SIDES {
            self.send_edits(side, window, cx);
        }
        let job = self.session.start_save();
        if after == AfterSave::Exit {
            // A save is running now, so the request waits for it: it never exits here.
            self.session.request_exit();
        }
        let before = self.saving.take();
        let writing = self.finish.begin_write();
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Some(before) = before {
                before.done().await;
            }
            let saved = cx
                .background_spawn(async move {
                    writing.run(
                        || job.run(),
                        |saved| saved.errors().map(|error| describe(error)).collect(),
                    )
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                saved.show(|saved| this.saved(saved, after, window, cx));
            }));
        });
        self.saving = Some(WriteTask::new(task, cx));
    }

    /// Take the outcome of a save's snapshot: none when it took none. jj snapshots the file
    /// on its next command, so a failure only says why.
    fn snapshotted(&mut self, snapshot: Option<Result<(), VcsError>>) {
        match snapshot {
            None => {}
            Some(Ok(())) => self.cards.end(Lasting::Snapshot),
            Some(Err(error)) => {
                tracing::warn!(%error, "jj did not snapshot the save; its next command will");
                let detail = crate::error_text::describe(&error);
                self.cards.stay(Lasting::Snapshot, strings::snapshot_failed(&detail));
            }
        }
    }

    /// Take the results of a save's writes: one question for the sides that failed, or the
    /// question of a change on disk where the file changed. The side keeps its marker, as
    /// does a side edited while its write ran. The window exits when an exit
    /// was asked for and this save leaves nothing unsaved ([`SaveReport::exit`]).
    fn saved(
        &mut self,
        saved: DiffSaved,
        after: AfterSave,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SaveReport { failed, snapshot, exit } = self.session.saved(saved);
        self.snapshotted(snapshot);
        for side in SIDES {
            self.refresh_title(side);
        }
        let mut reasons = Vec::new();
        for (side, error) in &failed {
            if matches!(error, SessionError::ChangedOnDisk { .. }) {
                // The save can come before the watcher tells of the change, or without it.
                self.disk_changed(*side, window, cx);
            } else {
                reasons.push(describe(error));
            }
        }
        if !reasons.is_empty() {
            self.ask_save_again(&reasons.join("\n"), after, window, cx);
        }
        cx.notify();
        if exit {
            self.finish_run(cx);
        }
    }

    /// Say why a save failed, and offer to save again, going on as `after` says.
    fn ask_save_again(
        &self,
        reason: &str,
        after: AfterSave,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let buttons = [prompt::try_again(), prompt::keep_editing()].map(prompt::button);
        let answer = alert::ask(&prompt::cannot_save(), reason, buttons.into(), window, cx);
        let finish = self.finish.clone();
        finish.problem_shown(reason);
        let reason = reason.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            finish.problem_answered(&reason);
            if answer == Some(GO_AHEAD) {
                ignore_closed_view(
                    this.update_in(cx, |this, window, cx| this.save(after, window, cx)),
                );
            }
        })
        .detach();
    }

    /// Finish with 0 once the saves running have landed: a save asked for before the close
    /// still reaches its file. A save that fails keeps the window open, and its alert says
    /// why.
    fn exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(saving) = self.saving.take() else {
            self.finish_run(cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            saving.done().await;
            ignore_closed_view(this.update(cx, |this, cx| {
                if !this.session.save_failed() {
                    this.finish_run(cx);
                }
            }));
        })
        .detach();
    }

    /// Close the window, asking first when a side has unsaved edits. The window exits with 0.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hand_back(window, cx) || self.raise_merge(cx) {
            return;
        }
        for side in SIDES {
            self.send_edits(side, window, cx);
        }
        if !self.session.any_modified() {
            if self.session.request_exit() {
                self.finish_run(cx);
            }
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &prompt::save_changes(),
            None,
            &[prompt::save(), prompt::discard(), prompt::keep_editing()].map(prompt::button),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else {
                return;
            };
            ignore_closed_view(this.update_in(cx, |this, window, cx| match CLOSING.get(answer) {
                Some(Closing::Save) => this.save(AfterSave::Exit, window, cx),
                Some(Closing::Discard) => this.exit(window, cx),
                Some(Closing::KeepEditing) | None => {}
            }));
        })
        .detach();
    }

    /// `side`'s file changed on disk (spec §6.1). A pane without edits reloads it; a pane
    /// with edits asks first. A file that reads as the pane's own text changes nothing; one
    /// that cannot be read keeps the pane and shows a banner until a read succeeds. The file
    /// is read off the UI thread.
    pub fn disk_changed(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.pane(side);
        if pane.asking {
            return;
        }
        // A reload the user asked for stays one.
        let then = match pane.reading {
            Some((OnRead::Reload, _)) => OnRead::Reload,
            _ => OnRead::Ask,
        };
        self.read_disk(side, then, window, cx);
    }

    /// Read `side`'s file on a background thread, then act on it. A new read replaces the
    /// one running, whose result then goes unused. A revision has no file to read.
    fn read_disk(&mut self, side: Side, then: OnRead, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.pane(side).origin.path().map(Path::to_path_buf) else {
            return;
        };
        let before = self.session.document().snapshot(side);
        let limit = self.limit;
        let task = cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let text = merge_session::read_text(&path, limit);
                    let map = text
                        .as_ref()
                        .ok()
                        .filter(|text| before != text.content())
                        .map(|text| LineMap::from_rope(&before, text));
                    DiskRead { text, map }
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.disk_read(side, read, then, window, cx);
            }));
        });
        self.pane_mut(side).reading = Some((then, task));
    }

    fn disk_read(
        &mut self,
        side: Side,
        read: DiskRead,
        then: OnRead,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane_mut(side).reading = None;
        let text = match self.session.disk_text(side, read.text) {
            Ok(news) => {
                self.cards.end(Lasting::Read(side));
                cx.notify();
                news
            }
            Err(error) => {
                tracing::warn!(%error, "cannot read a changed file; the pane keeps its text");
                let detail = crate::error_text::describe(&error);
                let origin = &self.pane(side).origin;
                let name = origin
                    .path()
                    .and_then(Path::file_name)
                    .map_or_else(|| origin.name(), |name| name.to_string_lossy());
                self.cards.stay(Lasting::Read(side), strings::read_failed(&name, &detail));
                cx.notify();
                return;
            }
        };
        let Some(text) = text else {
            return;
        };
        let pane = self.pane(side);
        if then == OnRead::Reload || !self.session.modified(side) {
            self.reload_from(side, &text, read.map.as_ref(), window, cx);
            return;
        }
        if self.session.knows(side, &text) {
            return;
        }
        let question = prompt::changed_on_disk(&pane.origin.name());
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some(&prompt::changed_detail()),
            &on_disk_change().map(prompt::button),
            cx,
        );
        self.pane_mut(side).asking = true;
        cx.spawn_in(window, async move |this, cx| {
            let reload = answer.await.ok().and_then(|answer| on_disk_change().get(answer).cloned())
                == Some(prompt::reload());
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.pane_mut(side).asking = false;
                // The file may have changed again while the prompt was open.
                if reload {
                    this.read_disk(side, OnRead::Reload, window, cx);
                } else {
                    this.session.keep_mine(side, &text);
                }
            }));
        })
        .detach();
    }

    /// Replace `side` with `text`, read from disk. The caret and the view's top move with
    /// their lines, through `map` from the pane's text to `text`.
    fn reload_from(
        &mut self,
        side: Side,
        text: &Text,
        map: Option<&LineMap>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.editor(side).read(cx).cursor();
        let top = self.top_anchor(side, cx);
        let before = self.session.document().snapshot(side);
        self.session.reloaded(side, text);
        self.pinned = None;
        self.waiting.clear();
        let caret = map.map_or(caret, |map| {
            map.offset(before.slice(..), self.session.document().text(side), caret)
        });
        self.reload(side, caret, window, cx);
        if text.encoding() == Encoding::Windows1252 {
            self.read_bytewise(side.other(), window, cx);
        }
        self.held_top = top.map(|anchor| HeldTop {
            side,
            anchor: map.map_or(anchor, |map| anchor.on(map.line(anchor.line))),
            due: true,
            last: false,
        });
        self.refresh_title(side);
        self.schedule_recompute(window, cx);
        self.refresh_bands(side, cx);
        tracing::info!(path = %self.pane(side).origin.name(), "reloaded");
    }

    /// Read `side`'s pane, if UTF-8 without a byte order mark, one character per byte beside
    /// the other side's Windows-1252 text (spec §4.1). Its edits and the caret's place in the
    /// bytes stay; its undo history goes, as a reload's does.
    fn read_bytewise(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.encoding(side) != Encoding::Utf8 {
            return;
        }
        let utf8 = self.session.document().text(side).to_string();
        let caret = windows_1252_offset(&utf8, self.editor(side).read(cx).cursor().min(utf8.len()));
        if !self.session.read_bytewise(side, utf8) {
            return;
        }
        self.reload(side, caret, window, cx);
        self.refresh_bands(side, cx);
    }

    /// Show `errors`, the config file's bad lines, in the settings banner; no errors close it.
    pub fn set_settings_errors(&mut self, errors: &[String], cx: &mut Context<Self>) {
        self.settings_errors = settings_banner::text(errors);
        cx.notify();
    }

    /// The settings banner's text, if it shows.
    #[must_use]
    pub fn settings_banner(&self) -> Option<&SharedString> {
        self.settings_errors.as_ref()
    }

    /// Give both panes the scroll top of the one that moved since the last sync (spec §5).
    /// Spacer rows make the panes the same height, so the same top shows the same rows. Runs
    /// in prepaint on every frame, so it sees every source of scrolling: wheel, scrollbar and
    /// caret.
    fn sync_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.level_wrapped(window, cx);
        self.sync_sideways(cx);
        let top = |side: Side| -self.pane(side).editor.read(cx).scroll_offset().y;
        let tops = [top(Side::Left), top(Side::Right)];
        let moved =
            |side: Side| (tops[index(side)] - self.synced[index(side)]).abs() > SCROLL_EPSILON;
        let Some(from) = SIDES.into_iter().find(|&side| moved(side)) else {
            return;
        };
        let target = tops[index(from)];
        self.synced = [target; 2];
        // The copy buttons follow the rows.
        cx.notify();
        self.scroll_pane(from.other(), ScrollTarget::top(target));
    }

    /// Give both panes the left offset of the one that moved since the last sync. A pane
    /// whose lines end short of that offset stops at its end, and does not pull the other
    /// back.
    fn sync_sideways(&mut self, cx: &mut Context<Self>) {
        let left = |side: Side| -self.panes[index(side)].editor.read(cx).scroll_offset().x;
        let follow = self.sideways_sync.step(
            f32::from(left(Side::Left)),
            f32::from(left(Side::Right)),
            |left| left,
            |left| left,
        );
        let (side, target) = match follow {
            Some(Follow::Result(target)) => (Side::Right, target),
            Some(Follow::Rows(target)) => (Side::Left, target),
            None => return,
        };
        self.scroll_pane(side, ScrollTarget::left(px(target)));
    }

    /// Set part of the offset `side`'s pane takes when it next lays out: the left before
    /// it lays out, the right after the sync (`render_panes`).
    fn scroll_pane(&mut self, side: Side, target: ScrollTarget) {
        self.targets[index(side)].set(target);
    }

    /// Give `side`'s pane its target, both axes in one call.
    fn apply_target(&mut self, side: Side, cx: &mut Context<Self>) {
        let target = std::mem::take(&mut self.targets[index(side)]);
        if target.is_empty() {
            return;
        }
        self.pane(side).editor.update(cx, |state, cx| {
            let offset = target.over(state.scroll_offset());
            state.set_scroll_offset(offset, cx);
        });
    }

    /// Scroll both panes to the region `go_to` set aside, as
    /// [`merge_view::scroll::reveal_top`] places it. Runs before the left pane lays out, with the height of its last
    /// layout; before the first layout it waits a frame. The lines of a long text wrap over
    /// more than one frame and move the region, so the panes follow it until all have their rows.
    fn apply_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A recompute since `go_to` may have dropped the region.
        let regions = self.session.document().regions().len();
        let Some(reveal) = self.reveal.take().filter(|r| r.region.get() < regions) else {
            return;
        };
        let region = reveal.region;
        let state = self.pane(Side::Left).editor.read(cx);
        let Some(line_h) = state.line_height() else {
            self.reveal = Some(reveal);
            window.refresh();
            return;
        };
        let view = state.input_bounds().size.height;
        let top = merge_view::scroll::reveal_top(
            self.region_display_rows(region, cx),
            f32::from(line_h),
            f32::from(view),
            reveal.top,
        );
        // Carets at the start of a line take the panes back to the left edge, as the carets'
        // own scroll would.
        let left = reveal.to_left_edge.then_some(Pixels::ZERO);
        for side in SIDES {
            self.scroll_pane(side, ScrollTarget { left, top: Some(px(top)) });
        }
        if reveal.to_left_edge {
            self.sideways_sync.place(0.0, 0.0);
        }
        if self.is_wrapping(cx) {
            self.reveal = Some(Reveal { placed: true, ..reveal });
            window.refresh();
        }
    }

    /// Whether some line still waits for its wrap, or the spacers for the rows of the lines.
    fn is_wrapping(&self, cx: &App) -> bool {
        self.wrap.wraps()
            && (self.wrap_fit != Some(self.wrap_fit(cx))
                || self
                    .editors()
                    .into_iter()
                    .any(|editor| editor.read(cx).display_map().has_stale_lines()))
    }

    /// The user moves the panes, so they stop to follow a region that they show.
    fn stop_reveal(&mut self) {
        self.reveal = self.reveal.filter(|reveal| !reveal.placed);
    }

    /// Stop a reveal at a wheel or a press over the panes, before they get the event.
    fn render_reveal_stop(cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let stop = move |at: Point<Pixels>, phase: DispatchPhase, cx: &mut App| {
                    if phase.capture() && bounds.contains(&at) {
                        ignore_closed_view(this.update(cx, |this, _| this.stop_reveal()));
                    }
                };
                window.on_mouse_event({
                    let stop = stop.clone();
                    move |event: &ScrollEvent, phase, _, cx| stop(event.position, phase, cx)
                });
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    stop(event.position, phase, cx);
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// Where `side`'s view starts, by line; `None` before its first layout.
    fn top_anchor(&self, side: Side, cx: &App) -> Option<TopAnchor> {
        let state = self.editor(side).read(cx);
        let row_h = f32::from(state.line_height()?);
        let map = state.display_map();
        Some(TopAnchor::at(
            f32::from(self.shared_top(cx)),
            row_h,
            |row| map.display_row_to_buffer_line(row),
            |line| map.buffer_line_to_display_row(line),
        ))
    }

    /// Scroll both panes to the view top a reload keeps, when it is due. Runs before the left
    /// pane lays out, as [`Self::apply_reveal`] does.
    fn apply_held_top(&mut self, cx: &mut Context<Self>) {
        let Some(held) = self.held_top.filter(|held| held.due) else {
            return;
        };
        let state = self.editor(held.side).read(cx);
        let Some(row_h) = state.line_height() else {
            return;
        };
        let map = state.display_map();
        let top = held.anchor.top(f32::from(row_h), |line| map.buffer_line_to_display_row(line));
        self.held_top = (!held.last).then_some(HeldTop { due: false, ..held });
        for side in SIDES {
            self.scroll_pane(side, ScrollTarget::top(px(top)));
        }
    }

    /// The scroll top both panes share: the right's when it moved since the last sync, as
    /// the left takes it only in the next frame.
    fn shared_top(&self, cx: &App) -> Pixels {
        let top = |side: Side| -self.pane(side).editor.read(cx).scroll_offset().y;
        let right = top(Side::Right);
        if (right - self.synced[index(Side::Right)]).abs() > SCROLL_EPSILON {
            right
        } else {
            top(Side::Left)
        }
    }

    /// Replace region `region`'s lines in `to` with the other side's (spec §4.6).
    fn copy(&mut self, region: RegionIx, to: Side, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.session.document().version();
        match self.session.copy_region(region, to) {
            Ok(edited) => self.follow(before, &edited, Caret::AtChange, window, cx),
            Err(error) => tracing::error!(%error, %region, ?to, "the core refused a copy"),
        }
    }

    /// Note where the left pane's rows start against the gutter at `bounds`, which lays out
    /// after the left pane.
    fn place_gutter(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let rows_top = self.pane(Side::Left).editor.read(cx).input_bounds().top();
        let offset = rows_top - bounds.top();
        if (offset - self.gutter_offset).abs() > SCROLL_EPSILON {
            self.gutter_offset = offset;
            cx.notify();
        }
    }

    /// The display rows `region` spans in either pane: from the row where it starts, as many
    /// as its taller side takes. Rows above it count fold rows and leave out folded lines.
    fn region_display_rows(&self, region: RegionIx, cx: &App) -> Range<usize> {
        let region = &self.session.document().regions()[region.get()];
        let rows = self.line_rows(cx);
        let start = self.region_row(region, cx);
        start
            ..start
                + rows(Side::Left, region.left.clone()).max(rows(Side::Right, region.right.clone()))
    }

    /// The display row where `region` starts. The side with more lines has no spacers of
    /// its own in the region, so its first line is the region's first row on both sides.
    fn region_row(&self, region: &Region2, cx: &App) -> usize {
        let side = if region.left.len() >= region.right.len() { Side::Left } else { Side::Right };
        let map = self.pane(side).editor.read(cx).display_map();
        let last = map.buffer_line_count().saturating_sub(1);
        map.buffer_line_to_display_row(region.lines(side).start.min(last))
    }

    /// The column between the panes, with copy buttons on each changed region's first row.
    /// Regions that lag the text have none: their numbers may not survive the recompute.
    fn render_gutter(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (border, hover, heading) =
            (theme.border, theme.secondary_hover, pick_list::shade(theme));
        let first_row = self.gutter_offset - self.shared_top(cx);
        let line_height = self.typography.line_height();
        let height = window.viewport_size().height;
        let writable = SIDES.map(|side| !self.pane(side).read_only);
        let rows: Vec<_> = if self.session.document().regions_current() {
            // Regions start on rising rows: find the first in view, then stop below it.
            let regions = self.session.document().regions();
            let top = |r: &Region2| first_row + line_height * self.region_row(r, cx);
            let first = regions.partition_point(|r| top(r) + line_height <= Pixels::ZERO);
            regions[first..]
                .iter()
                .zip(first..)
                .map(|(r, region)| (r, RegionIx::new(region), top(r)))
                .take_while(|&(_, _, top)| top < height)
                .filter(|(r, _, _)| r.kind == Kind2::Changed)
                .map(|(_, region, top)| (region, top))
                .collect()
        } else {
            Vec::new()
        };
        let button = |region: RegionIx, to: Side, cx: &mut Context<Self>| {
            let (glyph, label) = match to {
                Side::Right => (strings::COPY_TO_RIGHT, strings::copy_to_right_label()),
                Side::Left => (strings::COPY_TO_LEFT, strings::copy_to_left_label()),
            };
            div().w(COPY_BUTTON_WIDTH).h_full().flex_none().when(writable[index(to)], |d| {
                d.child(
                    div()
                        .id(copy_id(region, to))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(label)
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(glyph)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.copy(region, to, window, cx);
                        })),
                )
            })
        };
        let buttons: Vec<_> = rows
            .into_iter()
            .map(|(region, top)| {
                h_flex()
                    .absolute()
                    .top(top)
                    .left_0()
                    .h(line_height)
                    .child(button(region, Side::Right, cx))
                    .child(button(region, Side::Left, cx))
            })
            .collect();
        let this = cx.entity().downgrade();
        let is_read_only = writable == [false; 2];
        div()
            .id(DIFF_GUTTER_ID)
            .test_support()
            .relative()
            .w(if is_read_only {
                READ_ONLY_GUTTER_WIDTH.into()
            } else {
                AbsoluteLength::from(GUTTER_WIDTH)
            })
            .h_full()
            .flex_none()
            .overflow_hidden()
            .border_l_1()
            .when(!is_read_only, gpui_kit::Styled::border_r_1)
            .border_color(border)
            // The headings read as one bar across the panes.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(heading_height(self.typography.size, cx))
                    .bg(heading),
            )
            .child(
                canvas(
                    move |bounds, _, cx| {
                        ignore_closed_view(
                            this.update(cx, |this, cx| this.place_gutter(bounds, cx)),
                        );
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(buttons)
    }

    /// The overview ruler beside the right pane, with the pane's vertical scrollbar thumb.
    fn render_ruler(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shown = self.ruler_strip();
        let (this, scrolled) = (cx.entity().downgrade(), cx.entity().downgrade());
        ruler::strip(
            DIFF_RULER_ID,
            shown,
            self.ruler_drag.clone(),
            // The strip's paint closure outlives this borrow of the window.
            self.palette.tones(cx.theme().is_dark()).clone(),
            cx.theme().foreground,
            move |click, window, cx| {
                ignore_closed_view(this.update(cx, |this, cx| this.ruler_click(click, window, cx)));
            },
            move |top, _, cx| {
                ignore_closed_view(scrolled.update(cx, |this, cx| {
                    this.scroll_pane(Side::Right, ScrollTarget::top(px(top)));
                    cx.notify();
                }));
            },
        )
    }

    /// What the ruler shows: the right pane's changes, with the lines of its tinted line marks
    /// in their colours.
    fn ruler_strip(&self) -> ruler::Strip {
        let doc = self.session.document();
        let runs: Vec<Range<usize>> =
            self.ruler_tints.iter().map(|(lines, _)| lines.clone()).collect();
        ruler::Strip {
            marks: merge_view::ruler::tinted(
                merge_view::ruler::diff_marks(doc, Side::Right),
                &runs,
            )
            .into(),
            total: merge_view::ruler::diff_total(doc, Side::Right),
            tints: self.ruler_tints.iter().map(|(_, colour)| *colour).collect(),
            feed: self.ruler_feed.clone(),
        }
    }

    /// Go to the region a ruler mark stands for, or scroll the right pane to the line clicked.
    fn ruler_click(&mut self, click: ruler::Click, window: &mut Window, cx: &mut Context<Self>) {
        match click {
            ruler::Click::Region(region) => {
                self.go_to(region, Side::Right, window, cx);
                self.start_flash(region, cx);
            }
            ruler::Click::Line(line) => {
                if let Some(top) = ruler::line_top(self.editor(Side::Right).read(cx), line) {
                    self.scroll_pane(Side::Right, ScrollTarget::top(top));
                    cx.notify();
                }
            }
        }
    }

    /// The pills over each end of a move whose first line shows in `side`'s pane (spec §5):
    /// on that line's row, against the pane's right edge. Each names the other end's line and
    /// goes there on a click. While the regions lag the text there are none.
    fn render_move_pills(&self, side: Side, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let state = self.pane(side).editor.read(cx);
        let Some(line_height) = state.line_height() else {
            return Vec::new();
        };
        let bounds = state.input_bounds();
        let scroll = state.scroll_offset().y;
        let map = state.display_map();
        let shown: Vec<_> = move_ends(self.session.document(), side)
            .into_iter()
            .filter_map(|end| {
                let row = map.buffer_line_to_display_row(end.lines.start);
                let top = bounds.top() + scroll + line_height * row;
                (top >= bounds.top() && top + line_height <= bounds.bottom()).then_some((end, top))
            })
            .collect();
        let text_size = self.typography.size * crate::window::CHIP_TEXT_SCALE;
        shown
            .into_iter()
            .map(|(end, top)| {
                let (line, other_line) = (end.lines.start, end.other_lines.start);
                let pill = move_pill(
                    move_pill_id(side, end.from),
                    strings::move_pill(side, other_line),
                    strings::move_pill_label(side, other_line),
                    line_height,
                    text_size,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.go_to_other_end(side, line, window, cx);
                }));
                gpui_kit::anchored()
                    .anchor(gpui_kit::Anchor::TopRight)
                    .position(point(bounds.right() - scale::pixels(MOVE_PILL_INSET, cx), top))
                    .child(pill)
                    .into_any_element()
            })
            .collect()
    }

    fn render_pane(&self, side: Side, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pills = self.render_move_pills(side, cx);
        let theme = cx.theme();
        let pane = self.pane(side);
        let look = HeadingLook {
            text_size: self.typography.size,
            divided: false,
            accent: self.palette.tones(theme.is_dark()).mark(tone(side)),
        };
        let text = self.heading_text(side);
        let menu = self
            .host
            .pane_menu
            .as_ref()
            .filter(|(at, _)| *at == side)
            .map(|(_, menu)| Rc::clone(menu));
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(h_flex().flex_none().w_full().child(pane_heading(
                look,
                index(side),
                None,
                None,
                text,
                None,
                cx,
            )))
            .child(
                div()
                    .id(pane_id(side))
                    .test_support()
                    .key_context(PANE_CONTEXT)
                    .flex_1()
                    .min_h_0()
                    .child(
                        // The element sets the state's read-only flag each frame.
                        Editor::new(&pane.editor)
                            .aria_label(strings::diff_pane_label(
                                side == Side::Left,
                                &pane.origin.name(),
                            ))
                            .readonly(pane.read_only)
                            .font_family(self.typography.editor_font(cx.theme()))
                            .text_size(self.typography.size)
                            .line_height(gpui_kit::relative(self.typography.spacing))
                            .gutter_style(crate::gutter_style())
                            .bordered(false)
                            .h(gpui_kit::relative(1.))
                            .when_some(menu, |editor, menu| {
                                editor
                                    .context_menu(move |items, window, cx| menu(items, window, cx))
                            }),
                    )
                    .children(pills),
            )
    }
}

/// Watch the files of `panes`, from the run's working directory.
fn watch_panes(
    panes: &[Pane; 2],
    settings: &DiffSettings,
    window: &mut Window,
    cx: &mut Context<DiffWindow>,
) -> Watch {
    // Without a working directory, a relative path stays relative.
    let cwd = settings.cwd.as_deref().unwrap_or(Path::new(""));
    watch(&panes.each_ref().map(|p| p.origin.path()), cwd, window, cx)
}

/// Watch both sides' files; a change reaches [`DiffWindow::disk_changed`].
fn watch(
    paths: &[Option<&Path>],
    cwd: &Path,
    window: &mut Window,
    cx: &mut Context<DiffWindow>,
) -> Watch {
    let changed = |this: &mut DiffWindow, at: usize, window: &mut Window, cx: &mut Context<_>| {
        if let Some(&side) = SIDES.get(at) {
            this.disk_changed(side, window, cx);
        }
    };
    let health = |this: &mut DiffWindow, reason, cx: &mut Context<_>| {
        this.cards.set(Lasting::Watch, reason);
        cx.notify();
    };
    crate::file_watch::watch(paths, cwd, changed, health, window, cx)
}

fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

impl Pane {
    /// This pane of `side`, with the heading that `settings` give it.
    fn headed(self, side: Side, settings: &DiffSettings) -> Self {
        match (side, &settings.right_heading) {
            (Side::Right, Some(heading)) => {
                Self { title: title(heading, false), heading: Some(heading.clone()), ..self }
            }
            _ => self,
        }
    }

    /// The name in the heading.
    fn name(&self) -> Cow<'_, str> {
        self.heading.as_deref().map_or_else(|| self.origin.name(), Cow::Borrowed)
    }
}

fn title(name: &str, modified: bool) -> SharedString {
    let name = escaped(name).into_owned();
    if modified { format!("{name}{}", strings::MODIFIED).into() } else { name.into() }
}

/// How a new pane's editor looks.
struct Look<'a> {
    presentation: editor_sync::Presentation,
    /// When the panes' bars show.
    scrollbars: ScrollbarMode,
    /// The right pane's scroll, which its ruler is the vertical bar of.
    ruler_feed: &'a scrollbars::Feed,
    tones: &'a Tones,
    /// The chunked highlighter of both panes; none without a language.
    highlighter: Option<InputHighlighterFactory>,
    /// Whether the gutter holds the host's marks before the line numbers, in place of the
    /// mark column after them.
    host_marks: bool,
    /// Which lookalike characters the panes frame; none while the setting is off.
    lookalikes: Option<lookalikes::Marking>,
}

/// The pane's spacer notes: each fold row's count of hidden lines in `colour`, and the edge
/// bar beside the current difference's filler rows, framed while its jump's frame shows.
/// Blank notes hold the rows above them.
fn filler_notes(pane: &Pane, colour: Hsla) -> Vec<SpacerNote> {
    let current = pane.filler_mark.map(|mark| mark.region);
    let marked: Vec<_> = pane.gaps.iter().map(|gap| gap.line).collect();
    fold::filler_runs(&pane.fillers, &pane.fold_rows, current, &marked)
        .into_iter()
        .map(|run| {
            let note = SpacerNote::new(run.line, "", colour).with_rows(run.rows);
            let note = match pane.gaps.iter().find(|gap| gap.line == run.line) {
                Some(gap) => {
                    let note = note.with_gutter_mark(gap.mark.clone());
                    match gap.fill {
                        Some(fill) => note.with_fill(fill),
                        None => note,
                    }
                }
                None => note,
            };
            match (run.note, pane.filler_mark) {
                (FillerNote::Fold { hidden }, _) => {
                    SpacerNote::new(run.line, strings::unchanged_lines(hidden), colour)
                }
                (FillerNote::Current, Some(FillerMark { colour, framed, .. })) => {
                    let note = note.with_edge(colour);
                    if framed { note.with_border(colour) } else { note }
                }
                (FillerNote::Current | FillerNote::Blank, _) => note,
            }
        })
        .collect()
}

fn new_pane(
    doc: &DiffDocument,
    side: Side,
    file: DiffFile,
    look: &Look,
    window: &mut Window,
    cx: &mut Context<DiffWindow>,
) -> Pane {
    let recorded = Recorded::default();
    let decorations = decorations(diff::bands(doc, side), look.tones, &[]);
    let first_painted = painted(&decorations);
    // The editor needs its own copy of the starting text.
    let text = doc.text(side).to_string();
    let editor = cx.new(|cx| {
        let mut state = look.presentation.editor(text, &recorded, window, cx);
        // Replace edits the right side only (spec §5, Two-way mode).
        // A host's panes have its marks before the line numbers, and no column after them:
        // the band and pill of a move show it there (STYLE.md § Gutter order).
        state = state
            .replaceable(side == Side::Right)
            .outer_gutter_marks(look.host_marks)
            .gutter_marks(!look.host_marks);
        let ruler = (side == Side::Right).then(|| look.ruler_feed.clone());
        scrollbars::install(&mut state, look.scrollbars, ruler);
        if let Some(factory) = &look.highlighter {
            state.set_highlighter_factory(Rc::clone(factory), cx);
        }
        let rows: Vec<_> = spacers(doc, side).collect();
        crate::spacer_rows::provide(&mut state, &rows, cx);
        state
    });
    // Collections paint in the order they are made: a search fill lies over the marks.
    let (bands, line_marks, marks, flash, found, edge) = editor.update(cx, |state, cx| {
        (
            state.create_range_decorations_collection(decorations, cx),
            state.create_range_decorations_collection(Vec::new(), cx),
            state.create_range_decorations_collection(Vec::new(), cx),
            state.create_range_decorations_collection(Vec::new(), cx),
            state.create_range_decorations_collection(Vec::new(), cx),
            state.create_range_decorations_collection(Vec::new(), cx),
        )
    });
    let lookalikes = EditorFrames::new(&editor, look.lookalikes, look.tones.lookalike(), cx);
    Pane {
        title: title(&file.origin.name(), false),
        origin: file.origin,
        heading: None,
        editor,
        recorded,
        bands,
        line_marks,
        tints: Vec::new(),
        gaps: Vec::new(),
        painted: first_painted,
        marks,
        flash,
        found,
        lookalikes,
        edge: EdgeBar::new(edge),
        fillers: Vec::new(),
        fold_rows: Vec::new(),
        filler_mark: None,
        steps: SearchSteps::default(),
        read_only: file.read_only,
        asking: false,
        reading: None,
        annotated: None,
    }
}

/// The language of `files`: from their paths or the window's `title`, else from a script's
/// first line.
fn language_of(files: [&DiffFile; 2], title: Option<&str>) -> Option<Language> {
    let names = files.into_iter().filter_map(|file| file.origin.path());
    Language::of_run(names, None, title)
        .or_else(|| Language::of_scripts(files.map(|file| file.text.content())))
}

/// Each pane's annotation carried onto its current text, `texts`, left then right. Changed
/// lines take [`Carried::changed`].
fn carried(origins: &[Option<Carried>; 2], texts: [&Text; 2]) -> [Option<Annotation>; 2] {
    std::array::from_fn(|n| {
        origins[n].as_ref().map(|from| {
            let kept = carry(&from.annotation, &from.text, texts[n]);
            match &from.changed {
                Some(origin) => kept.filled(texts[n].line_count(), origin),
                None => kept,
            }
        })
    })
}

/// A full-line band over each of `side`'s changed regions, with each end of a move in the
/// move tone and the move mark.
fn decorations(
    bands: Vec<diff::Band>,
    tones: &Tones,
    tints: &[(Range<usize>, Hsla)],
) -> Vec<RangeDecoration> {
    bands
        .into_iter()
        .flat_map(|band| {
            let moved = band.other_end.is_some();
            tinted_pieces(&band.bytes, tints).into_iter().enumerate().map(move |(ix, bytes)| {
                let colour = tint_at(tints, bytes.start)
                    .map_or_else(|| tones.band(band.tone), |tint| tones.translucent(tint));
                let decoration = RangeDecoration::new(bytes)
                    .with_style(RangeDecorationStyle::FullLine)
                    .with_color(colour);
                if moved && ix == 0 {
                    decoration.with_gutter_mark(
                        GutterMark::new(MOVE_MARK.label, tones.mark(MOVE_MARK.tone)).clickable(),
                    )
                } else {
                    decoration
                }
            })
        })
        .collect()
}

/// `band`, a run of whole lines, cut where a tint starts or ends inside it. A tint runs from
/// the start of its first line to the end of its last, so it ends one newline before the
/// next line.
fn tinted_pieces(band: &Range<usize>, tints: &[(Range<usize>, Hsla)]) -> Vec<Range<usize>> {
    let mut points: Vec<usize> = tints
        .iter()
        .flat_map(|(bytes, _)| [bytes.start, bytes.end + 1])
        .filter(|cut| band.start < *cut && *cut < band.end)
        .chain([band.start, band.end])
        .collect();
    points.sort_unstable();
    points.dedup();
    points.windows(2).map(|pair| pair[0]..pair[1]).collect()
}

/// The gutter mark of `mark`, before the line numbers, where a control stands (STYLE.md
/// § Gutter order). Its lines always have a band, which shows them, so the mark draws no
/// strip and its label takes the whole mark column. A badge has the pale band of its colour,
/// as the commit column shows it, under a label in `text`.
fn gutter_mark(mark: &LineMark, tones: &Tones, text: Hsla) -> GutterMark {
    let (colour, label) = (mark.colour, mark.label.clone());
    if mark.badge {
        GutterMark::new(label, tones.translucent(colour)).with_badge(text)
    } else {
        GutterMark::new(label, colour)
    }
    .without_strip()
    .outer()
}

/// The bytes and colours of `bands`.
fn painted(bands: &[RangeDecoration]) -> Vec<(Range<usize>, Hsla)> {
    bands.iter().filter_map(|band| Some((band.range().clone(), band.color()?))).collect()
}

/// The colour of the tint that holds `byte`, if any.
fn tint_at(tints: &[(Range<usize>, Hsla)], byte: usize) -> Option<Hsla> {
    tints.iter().find(|(bytes, _)| bytes.contains(&byte)).map(|(_, colour)| *colour)
}

impl DiffWindow {
    /// Bind the View menu's commands on `root`. Without origins there is nothing to blame,
    /// so the Blame key does nothing.
    fn on_view_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.when(self.origin_column.origins().loaded(), |root| {
            root.on_action(cx.listener(Self::toggle_origin_column))
        })
        .on_action(cx.listener(Self::toggle_syntax))
        .on_action(cx.listener(Self::toggle_soft_wrap))
        .on_action(cx.listener(Self::toggle_whitespace))
        .on_action(cx.listener(Self::toggle_collapse_unchanged))
        .on_action(cx.listener(Self::toggle_unified))
    }

    /// Bind the Go menu's commands on `root`.
    fn on_go_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &NextDifference, window, cx| {
            this.navigate(next_change, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PreviousDifference, window, cx| {
            this.navigate(previous_change, window, cx);
        }))
        .on_action(cx.listener(Self::go_to_move_end))
    }
}

impl DiffWindow {
    /// The two panes, the gutter between them and the ruler.
    fn render_panes(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .capture_key_down(cx.listener(|this, _, _, _| this.stop_reveal()))
            .child(Self::render_reveal_stop(cx))
            .child({
                // Before the left pane lays out.
                let this = cx.entity().downgrade();
                canvas(
                    move |_, window, cx| {
                        ignore_closed_view(this.update(cx, |this, cx| {
                            this.apply_held_top(cx);
                            this.apply_reveal(window, cx);
                            this.apply_target(Side::Left, cx);
                        }));
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_0()
            })
            .child(self.render_pane(Side::Left, cx))
            .child({
                // Between the panes: after the left's prepaint, and before the
                // right's, which applies a scroll offset set here.
                let this = cx.entity().downgrade();
                canvas(
                    move |_, window, cx| {
                        ignore_closed_view(this.update(cx, |this, cx| {
                            this.sync_scroll(window, cx);
                            this.apply_target(Side::Right, cx);
                            // The left laid out this frame already, and its paint
                            // drops an offset set now: it takes its target next frame.
                            if !this.targets[index(Side::Left)].is_empty() {
                                window.refresh();
                            }
                        }));
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_0()
            })
            .child(self.render_gutter(window, cx))
            .child(self.render_pane(Side::Right, cx))
            .child(self.render_ruler(cx))
    }

    /// The unified pane across the window (spec §5): read-only, its keys the panes' keys.
    fn render_unified(
        &self,
        pane: &UnifiedPane,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = |side| self.pane(side).origin.name().into_owned();
        div()
            .id(UNIFIED_PANE_ID)
            .test_support()
            .key_context(PANE_CONTEXT)
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                Editor::new(pane.editor())
                    .aria_label(strings::unified_pane_label(&name(Side::Left), &name(Side::Right)))
                    .readonly(true)
                    .font_family(self.typography.editor_font(cx.theme()))
                    .text_size(self.typography.size)
                    .line_height(gpui_kit::relative(self.typography.spacing))
                    .gutter_style(crate::gutter_style())
                    .bordered(false)
                    .h(gpui_kit::relative(1.)),
            )
    }
}

impl EventEmitter<ChangePicked> for DiffWindow {}

impl EventEmitter<MarkClicked> for DiffWindow {}

impl Render for DiffWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.chrome == Chrome::Embedded {
            // The host owns the keys: Next Difference and the rest reach it from the panes.
            return v_flex()
                .size_full()
                .font_family(cx.theme().font_family.clone())
                .text_size(self.typography.size)
                .child(self.render_panes(window, cx))
                .into_any_element();
        }
        let ticks = self.view_ticks();
        self.menu_bar.show(ticks, window, cx);
        self.drive_measure(window, cx);
        let theme = cx.theme();
        let ui_font = theme.font_family.clone();
        let status = status_bar::bar(STATUS_ID, self.status.clone(), theme)
            .child(status_bar::item(STATUS_TEXT_ID, self.status.clone()))
            .children(notice::status_items(|this: &mut Self| &mut this.cards, &self.cards, cx));
        let content = v_flex().id("diff-content").flex_1().min_h_0().w_full();
        let content = content.child(match &self.unified {
            Some(pane) => self.render_unified(pane, cx).into_any_element(),
            None => self.render_panes(window, cx).into_any_element(),
        });
        let content =
            notice::over(content, |this: &mut Self| &mut this.cards, &self.cards, window, cx);
        Self::on_go_actions(self.on_view_actions(v_flex(), cx), cx)
            .size_full()
            .child(self.fit.probe(Pixels::ZERO))
            .key_context(DIFF_CONTEXT)
            .on_action(cx.listener(Self::find))
            .when(self.can_copy_patch(), |root| {
                root.on_action(cx.listener(|this, _: &CopyAsPatch, window, cx| {
                    this.ask_copy_patch(PatchTarget::File, window, cx);
                }))
                .on_action(cx.listener(
                    |this, _: &CopyDifferenceAsPatch, window, cx| {
                        this.ask_copy_patch(PatchTarget::Difference, window, cx);
                    },
                ))
            })
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(
                cx.listener(|this, _: &Save, window, cx| this.save(AfterSave::Stay, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SaveAndExit, window, cx| {
                this.save(AfterSave::Exit, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close(window, cx)))
            .font_family(ui_font)
            .text_size(self.typography.size)
            .child(crate::menu_bar::render(
                self.menu_bar.bar(),
                toolbar::bar(
                    strings::diff_toolbar(),
                    &DIFF_GROUPS,
                    DIFF_CONTEXT,
                    cx.theme(),
                    Labels::All,
                    self.typography.toolbar_size,
                    &toolbar::views_on(ticks).collect::<Vec<_>>(),
                ),
                cx.theme().is_dark(),
                window.is_fullscreen(),
                pick_list::shade(cx.theme()),
            ))
            .children(render_banner(self.settings_errors.as_ref(), |v| &mut v.settings_errors, cx))
            .children(self.banner.clone().map(|text| alert::warning_banner(BANNER_ID, text, cx)))
            .children(self.render_markers(cx))
            .child(content)
            .child(status)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::hsla;
    use merge_config::settings::{Colours, DEFAULT_COLOURS, Themed};

    use super::{LineMark, gutter_mark};
    use crate::tones::Palette;

    #[test]
    fn a_numbered_badge_takes_the_pale_band_of_its_commit_and_the_text_colour() {
        // STYLE.md § File list beside the panes: the badge has the commit's colour at
        // the band opacity.
        let palette = Palette::new(&Colours { band_opacity: Themed::both(0.4), ..DEFAULT_COLOURS });
        let tones = palette.tones(false);
        let (commit, text) = (hsla(0.6, 0.7, 0.5, 1.), hsla(0., 0., 0.1, 1.));
        let mark =
            |badge| LineMark { lines: 0..1, label: "1".into(), colour: commit, tint: true, badge };
        let badged = gutter_mark(&mark(true), tones, text);
        assert_eq!(badged.color(), hsla(0.6, 0.7, 0.5, 0.4));
        assert_eq!(badged.badge(), Some(text));
        // A mark without a badge keeps the opaque colour for its label.
        let plain = gutter_mark(&mark(false), tones, text);
        assert_eq!((plain.color(), plain.badge()), (commit, None));
    }

    #[test]
    fn a_change_on_disk_offers_keep_mine_first() {
        assert_eq!(super::on_disk_change(), ["Keep Mine", "Reload"]);
    }
}
