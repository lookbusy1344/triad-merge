//! The merge window (DESIGN.md §A6.2): the toolbar, the inputs' aligned rows, the editable result
//! with its go-to-line field, and the status bar.
//!
//! The core is the source of truth. The editor makes the user's edits first; the window sends
//! them to the core and applies the core's corrections. Picks, undo and redo come from the
//! core as patches, which the window applies to the editor with recording muted.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use crate::scale::{self, at_base};
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::base::input::CharMark;
use gpui_kit::base::input::{self, GutterMark, GutterMarkColumn, SpacerNote};
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::input::{
    Editor, EditorState, Escape, InputEvent, InputState, RangeDecoration,
    RangeDecorationCollection, RangeDecorationStyle, RopeExt as _,
};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, ClickEvent, Context, DispatchPhase, Div,
    ElementId, Entity, FocusHandle, Focusable as _, FontWeight, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Render, Rgba, Role, SharedString, Size, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledText, Subscription, Task,
    TestSupportExt as _, Toggled, Window, WindowOptions, canvas, div, point,
    prelude::FluentBuilder as _, px, uniform_list,
};
use merge_config::settings::{Collapsing, Colours, DEFAULT_COLOURS, Scrollbars};
use merge_content::ByteLimit;
use merge_core::diff::DiffOptions;
use merge_core::document::{
    self, Applied, Command, EditBatch, LabelCountError, MergeDocument, MergeOptions, OutputEnding,
    PickScope, Purpose, Resolution, TextPatch,
};
use merge_core::index::{ByteOffset, Line, RegionIx};
use merge_core::inherited::Inherited;
use merge_core::journal::Journal;
use merge_core::journal::RestoreError;
use merge_core::lookalike;
use merge_core::merge3::{Inputs, Kind, LEFT, RIGHT, Source};
use merge_core::suggest::{self, EditSuggestion};
use merge_core::text::Text;
use merge_core::unusual::Unusual;
use merge_session::MergeRules;
use merge_session::ending::{Closing, SaveFailed, Undone, UnresolvedSave};
use merge_session::origin::{self, find_merge};
use merge_session::recovery::FoundJournal;
use merge_session::repository::Handoff;
use merge_session::resolve::Destination;
use merge_syntax::language::Language;
use merge_view::cancelled::Cancelled;
use merge_view::chunks::Limits;
use merge_view::diff::MOVE_TONE;
use merge_view::heights::Heights;
use merge_view::highlight::{CellSpans, Highlights};
use merge_view::line_pick::{self, LineTarget};
use merge_view::long_lines::Part;
use merge_view::lookalikes::Marking;
use merge_view::marks::{self, InputLook, Tone};
use merge_view::merge_fold::{self, MergeFold, MergeOpened};
use merge_view::moves::{self, MoveEnd};
use merge_view::nav::{self, Pin, Sides, Target};
use merge_view::origin::WORKING_COPY_MARK;
use merge_view::placeholder;
use merge_view::rows::{self, Column, PaneError, PaneSet, RowIx, RowMap};
use merge_view::ruler::RulerMark;
use merge_view::runs::{self, Matched};
use merge_view::scroll::ResultRows;
use merge_view::search::line_bytes;
use merge_view::spacer::{FOLD_ROWS, LineSpacer, RegionSpacer};
use merge_view::status::{FileNames, Status};
use merge_view::tabs::{self, Drawing, Mark};
use merge_view::{scroll, status};
use vcs::{IdKind, RepoKind, VcsError};

use crate::ExitCode;
use crate::alert;
use crate::blink::{self, EdgeBar, Flash, SearchSteps};
use crate::choice::{self, Choice, MenuChoice};
use crate::closing::WriteTask;
use crate::conflict_view::StandIn;
use crate::contrast::{over, readable};
use crate::diff_window::DiffWindow;
use crate::editor_sync::{self, Caret};
use crate::id_chip::{CopyIds, Named, ShortId, copyable, id_chip};
use crate::input_find::{self};
use crate::input_select::{
    self, AUTOSCROLL_MAX_ROWS, AUTOSCROLL_TICK, CellHit, INPUT_PANES_CONTEXT, InputSelect,
};
use crate::lookalike_frames::{self, EditorFrames};
use crate::measure::{self, Measure, Measurement, Mode};
use crate::move_pill::{MOVE_PILL_INSET, label_pill, move_pill};
use crate::notice::{self, Cards};
use crate::origin_column::{
    ColumnSize, CopyTitle, HeadingText, OriginColumn, RevisionChip, RowOrigin, Stem, Visibility,
    origin_chip, origin_run,
};
use crate::output_watch::OutputWatch;
use crate::pane_scroll::PaneScroll;
use crate::pick_list::{self, marked};
use crate::recorder::Recorded;
use crate::recovery::{JournalTasks, Journaled as _};
use crate::ruler;
use crate::scrollbars;
use crate::settings_banner::{self, render as render_banner};
use crate::sideways;
use crate::status_bar;
use crate::strings::prompt;
use crate::syntax::{self, Colouring, InputSyntax};
use crate::tones::{Palette, Tones};
use crate::toolbar::{self, Badge, BadgeForm, Labels, PICKS, Tool, Toolbar};
use crate::wrap::Wrap;
use crate::{
    Cancel, CarryMovedEdit, ClearChoice, DropDuplicate, Finish, GoToLine, GoToMoveEnd, LINE_HEIGHT,
    NextConflict, NextDifference, PickSelectedLines, PreviousConflict, PreviousDifference, Redo,
    TakeBase, TakeLeft, TakeLeftAllUnresolved, TakeLeftThenRight, TakeRight,
    TakeRightAllUnresolved, TakeRightThenLeft, TakeSortedUnion, TakeWholeLeft, TakeWholeRight,
    ToggleBase, ToggleBasePane, ToggleExecutable, ToggleLeft, ToggleRight, ToggleSyntax,
    Typography, Undo, go_to_line, ignore_closed_view, strings,
};
use merge_session::session::{PreviewJob, Refused, SaveTarget, Session};

mod inputs;
mod journal;
mod measuring;
mod origins;
mod output;
mod page;
mod save;
mod scrolling;
mod search;

use page::Page;
pub use page::page_version_id;
pub(crate) use page::{Arrive, PageContent, PageFrame};

/// One row of the side panes at the default text size: an editor line, so the rows and the
/// result stay level. [`Typography::line_height`] gives it for other sizes.
pub const ROW_HEIGHT: Pixels = LINE_HEIGHT;
/// The inherited pill's fill: the inherited colour at this opacity, under text in the
/// window's background colour.
const INHERITED_PILL_FILL: f32 = 0.85;
/// The space between two pills on one row, as on a base row holding both sides' moves of one block.
const MOVE_PILL_GAP: Rems = at_base(4.);
/// The space between a top pane's conflict mark strip and its text: the editors' gutter
/// margin (`LINE_NUMBER_RIGHT_MARGIN` in `vendor/gpui-base`).
pub(crate) const LINE_NUMBER_GAP: Rems = at_base(6.);
/// The weight of a picked line's number in the top panes; others take the regular weight.
const PICKED_WEIGHT: FontWeight = FontWeight::BOLD;
const PICK_WIDTH: Rems = at_base(18.);
/// The width of the current region's bar before a top pane's pick target, as wide as the
/// result's (`EDGE_STRIP_WIDTH` in `vendor/gpui-base`).
const PICK_INSET: Rems = at_base(3.);
/// Space between a top pane's left edge and the current region's bar, as the result's editor
/// insets its content, and so its bar, from its pane.
const BAR_INSET: Rems = at_base(6.);
/// Space inside a pick target before its glyph, so the glyph stands clear of the current
/// region's bar (`docs/STYLE.md` § Top panes).
const PICK_GLYPH_GAP: Rems = at_base(2.);
/// The conflict mark after each input pane's line numbers: a label, then a strip in its
/// colour, as the result's gutter marks (`GUTTER_MARK_LABEL_WIDTH` and
/// `GUTTER_MARK_STRIP_WIDTH` in `vendor/gpui-base`).
const INPUT_MARK_WIDTH: Rems = at_base(12.);
const INPUT_MARK_STRIP_WIDTH: Rems = at_base(3.);
/// The line number slot of a filler row whose side deleted base lines there.
const DELETED_ROW_MARK: &str = "−";
/// What a pick target shows when its source is in the region's pick, when an unresolved
/// conflict shows its source undecided or a selection keeps part of a change, and otherwise.
pub(crate) const KEPT_WHOLE: &str = "●";
pub(crate) const KEPT_IN_PART: &str = "◐";
pub(crate) const NOT_KEPT: &str = "○";
const PANE_DIVIDER: Pixels = px(1.);
/// The space before a fold row's text, past the pick target and the line numbers: 4 px grid.
const FOLD_ROW_INDENT: Rems = at_base(48.);
/// Pane headings, relative to the text size.
const HEADING_TEXT_SCALE: f32 = 0.9;
/// A heading's role chip, relative to the text size.
pub(crate) const CHIP_TEXT_SCALE: f32 = 0.75;
const CHIP_ALPHA: f32 = 0.18;
const CHIP_RADIUS: Rems = at_base(3.);
const HEADING_PADDING: Rems = at_base(3.);
/// The space at the sides of a pane heading, as in the header of a list (STYLE.md § Pane headings).
pub(crate) const HEADING_SIDE: Rems = crate::tool_window::SIDE;
/// The least height of a pane heading: an 18 px button, `HEADING_PADDING` above and below it, and
/// `ACCENT_HEIGHT` (STYLE.md § Pane headings).
pub(crate) const HEADING_HEIGHT: Rems = at_base(26.);
/// The line height of heading text, relative to its size: the default of GPUI.
const HEADING_LINE: f32 = 1.618;
/// How much faster the role and the title of a pane heading shrink than the controls of its
/// search. Thus the controls lose width only after the title has none.
const TITLE_SHRINK: f32 = 1000.;
/// The button that collapses a pane to its strip.
pub(crate) const COLLAPSE_ICON: IconName = IconName::FoldHorizontal;
/// The grey box around the leading IDs and the summary of a title, in the text colour over the heading.
/// It joins them, apart from the collapse button.
const TITLE_BOX_ALPHA: f32 = 0.07;
/// The fill of the collapse button, in the tone of the pane, on hover and while pressed. At rest
/// it is the 20 % of `ButtonCustomVariant`.
const COLLAPSE_HOVER_ALPHA: f32 = 0.35;
const COLLAPSE_ACTIVE_ALPHA: f32 = 0.5;
const STRIP_NUMBER_PADDING: Rems = at_base(2.);
/// The strip of a collapsed pane (STYLE.md § Top panes).
const STRIP_WIDTH: Rems = at_base(24.);
/// The least width of a strip, as a share of the width that each column has when all are equal.
/// Below 1, so the strips never fill the window.
const MIN_STRIP_SHARE: f32 = 0.5;
/// The least width that the strips leave to each open pane: that of a heading with the whole
/// collapse button.
const MIN_PANE_BESIDE_STRIPS: Rems = at_base(40.);
/// The most top panes that open without a click of the user (STYLE.md § Top panes).
const MAX_OPEN_PANES: usize = 5;
/// The least width of a top pane that opens without a click of the user: its gutter, some text,
/// and a heading with a title, the collapse button and the controls of a search.
const MIN_OPEN_PANE: Rems = at_base(200.);
/// The bar in the pane's tone under each heading.
const ACCENT_HEIGHT: Rems = at_base(2.);
/// How long the journal waits after a command before it is written (spec §6.2).
pub const JOURNAL_DEBOUNCE: Duration = Duration::from_millis(500);
/// How long the result's origin column waits after a command before it is labelled again
/// (spec §7.3).
pub const ORIGIN_DEBOUNCE: Duration = Duration::from_millis(100);
/// The index of the answer that goes ahead in every confirmation.
pub(crate) const GO_AHEAD: usize = 0;
/// Quit, the second answer to the question about a changed OUTPUT.
const OUTPUT_QUIT: usize = 1;

/// A close question's button label.
pub(crate) fn closing_label(answer: Closing) -> SharedString {
    match answer {
        Closing::SaveAndExit => prompt::save_and_exit(),
        Closing::Discard => prompt::discard(),
        Closing::KeepEditing => prompt::keep_editing(),
    }
}

/// The title of the alert after a save that left `undone` undone.
fn undone_title(undone: Undone) -> SharedString {
    match undone {
        Undone::Write => prompt::cannot_write(),
        Undone::Record(_) => prompt::cannot_record(),
    }
}

/// A failed save's alert's button label.
fn failed_label(answer: SaveFailed) -> SharedString {
    match answer {
        SaveFailed::TryAgain => prompt::try_again(),
        SaveFailed::SaveCopyAs => prompt::save_copy_as(),
        SaveFailed::KeepEditing => prompt::keep_editing(),
        SaveFailed::Quit => prompt::quit(),
    }
}

/// Scroll tops closer than this are equal, so a synced pane does not echo back.
pub(crate) const SCROLL_EPSILON: Pixels = px(scroll::TOP_EPSILON);
/// Soft wrap lays out every line before the first frame, so it is offered only for inputs of
/// up to this many lines (spec §5).
pub const SOFT_WRAP_MAX_LINES: usize = 10_000;
/// The opacity of the marks on characters that differ, in the top panes and the diff panes.
pub(crate) const INTRALINE_ALPHA: f32 = 0.35;

/// The longest line, its ending included, whose cell has all of its text in its name. Each
/// frame copies the names.
const NAMED_LINE_BYTES: usize = 16 * 1024;
/// The key contexts of the bindings in [`crate::init`].
pub(crate) const WINDOW_CONTEXT: &str = "TriadMergeWindow";
pub(crate) const RESULT_CONTEXT: &str = "TriadMergeResult";

pub use crate::go_to_line::{GO_TO_LINE_FIELD_ID, GO_TO_LINE_HELP_ID, GO_TO_LINE_ID};
pub use crate::input_find::{input_match_count_id, input_match_next_id, input_match_previous_id};

/// Element ids, also used by tests.
pub const RESULT_ID: &str = "result";
/// The banner after another program changed OUTPUT (spec §6.3).
pub const OUTPUT_BANNER_ID: &str = "output-banner";
pub const NOTICE_BANNER_ID: &str = "notice-banner";
/// The button in the notice banner that opens the diff a merge window stands in for (spec
/// §7.5.4).
pub const SHOW_DIFF_ID: &str = "show-diff";
/// The overview ruler beside the result.
pub const RULER_ID: &str = "ruler";
pub const ROWS_ID: &str = "rows";
pub const INPUT_LINES_ID: &str = "input-lines";
pub const STATUS_ID: &str = "status";
/// The status bar's main text.
pub const STATUS_TEXT_ID: &str = "status-text";
pub const TOOLBAR_ID: &str = "toolbar";
/// The toolbar's count of unresolved conflicts.
pub const CONFLICT_BADGE_ID: &str = "conflict-badge";
/// The status bar's warning that the saved output mixes line endings.
pub const MIXED_ENDINGS_ID: &str = "mixed-endings";
/// The status bar's warning that the session keeps no recovery journal.
pub const JOURNAL_OFF_ID: &str = "journal-off";
/// The status bar's note after Save or Save Copy As.
pub const SAVE_NOTE_ID: &str = "save-note";

/// The pick target of `pane` on `row`, the first row of a region that differs.
#[must_use]
pub fn pick_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("pick-{pane}-{row}").into())
}

/// The current region's bar at the left of `pane`'s cell on `row`, display row `sub` of it.
#[must_use]
pub fn edge_bar_id(pane: usize, row: RowIx, sub: usize) -> ElementId {
    ElementId::Name(format!("edge-bar-{pane}-{row}-{sub}").into())
}

/// The glyph of the pick target of `pane` on `row`.
#[must_use]
pub fn pick_glyph_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("pick-glyph-{pane}-{row}").into())
}

/// The line target of `pane` on `row`: its line number, in a region that differs.
#[must_use]
pub fn line_pick_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("line-pick-{pane}-{row}").into())
}

/// The cell of `pane` on `row`.
#[must_use]
pub fn cell_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("cell-{pane}-{row}").into())
}

/// The pill in top pane `pane` over the first row of inherited conflict `region` (spec §5).
#[must_use]
pub fn inherited_pane_pill_id(pane: usize, region: RegionIx) -> ElementId {
    ElementId::Name(format!("inherited-pill-{pane}-{}", region.get()).into())
}

/// The pill in the result over the first line of inherited conflict `region` (spec §5).
#[must_use]
pub fn inherited_pill_id(region: RegionIx) -> ElementId {
    ElementId::Name(format!("inherited-pill-{}", region.get()).into())
}

/// The pill on `row` of `pane` over one end of a moved block, naming a line of `other`
/// (spec §5). A base row may hold one end of each side's move, so `other` tells them
/// apart.
#[must_use]
pub fn move_pill_id(pane: usize, row: RowIx, other: Source) -> ElementId {
    let other = source_key(other);
    ElementId::Name(format!("move-{pane}-{row}-{other}").into())
}

/// The fold row that stands in for the hidden rows from `row` on (spec §5).
#[must_use]
pub fn fold_row_id(row: RowIx) -> ElementId {
    ElementId::Name(format!("fold-{row}").into())
}

/// The text of `pane`'s cell on `row`, which clips and scrolls sideways.
#[must_use]
pub fn cell_text_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("cell-text-{pane}-{row}").into())
}

/// The current region's frame over `pane`'s cell on `row`, display row `sub` of it.
#[must_use]
pub fn cell_frame_id(pane: usize, row: RowIx, sub: usize) -> ElementId {
    ElementId::Name(format!("cell-frame-{pane}-{row}-{sub}").into())
}

/// The frames around the lookalike characters of display row `sub` of `pane`'s cell on `row`.
#[must_use]
pub fn lookalike_frames_id(pane: usize, row: RowIx, sub: usize) -> ElementId {
    ElementId::Name(format!("lookalike-frames-{pane}-{row}-{sub}").into())
}

/// The text of display row `sub` of `pane`'s cell on `row` while it holds lookalike characters:
/// it shows their tooltips.
#[must_use]
pub fn lookalike_text_id(pane: usize, row: RowIx, sub: usize) -> ElementId {
    ElementId::Name(format!("lookalike-text-{pane}-{row}-{sub}").into())
}

/// Display row `sub` of `pane`'s cell on `row` while it wraps, after its first.
#[must_use]
pub fn cell_part_id(pane: usize, row: RowIx, sub: usize) -> ElementId {
    ElementId::Name(format!("cell-{pane}-{row}-{sub}").into())
}

/// The text on display row `sub` of `pane`'s cell on `row`, after its first.
#[must_use]
pub fn cell_text_part_id(pane: usize, row: RowIx, sub: usize) -> ElementId {
    ElementId::Name(format!("cell-text-{pane}-{row}-{sub}").into())
}

/// `source` in the ID of an element.
fn source_key(source: Source) -> String {
    match source {
        Source::Side(i) => format!("side{i}"),
        Source::Base(i) => format!("base{i}"),
    }
}

/// The button that collapses the pane of `source` in a merge with more than two sides.
#[must_use]
pub fn collapse_id(source: Source) -> ElementId {
    ElementId::Name(format!("collapse-{}", source_key(source)).into())
}

/// The heading of the strip of the collapsed `source`: a button that opens it.
#[must_use]
pub fn strip_heading_id(source: Source) -> ElementId {
    ElementId::Name(format!("strip-heading-{}", source_key(source)).into())
}

/// The number of `source` in the heading of its strip.
#[must_use]
pub fn strip_number_id(source: Source) -> ElementId {
    ElementId::Name(format!("strip-number-{}", source_key(source)).into())
}

/// The strip of `source` on the list's display row `display`.
#[must_use]
pub fn strip_cell_id(source: Source, display: usize) -> ElementId {
    ElementId::Name(format!("strip-{}-{display}", source_key(source)).into())
}

/// The mark of a conflict on `row` in the strip of `source`.
#[must_use]
pub fn strip_mark_id(source: Source, row: RowIx) -> ElementId {
    ElementId::Name(format!("strip-mark-{}-{row}", source_key(source)).into())
}

/// The letter of the conflict mark on `row` of top pane `pane`.
#[must_use]
pub fn input_mark_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("input-mark-{pane}-{row}").into())
}

/// The strip of `source` on the fold row at `row`.
fn strip_fold_id(source: Source, row: RowIx) -> ElementId {
    ElementId::Name(format!("strip-fold-{}-{row}", source_key(source)).into())
}

/// The box around the leading IDs and the summary, in `pane`'s heading.
#[must_use]
pub fn title_box_id(pane: usize) -> ElementId {
    ElementId::NamedInteger("title-box".into(), pane as u64)
}

/// The chips of the number and of the commit of a copy, in `pane`'s heading.
#[must_use]
pub fn copy_chip_ids(pane: usize) -> [ElementId; 2] {
    ["copy-number", "copy-commit"].map(|name| ElementId::NamedInteger(name.into(), pane as u64))
}

/// The revision chip of `pane`'s heading, which holds the hover card.
#[must_use]
pub fn revision_chip_id(pane: usize) -> ElementId {
    ElementId::Name(format!("revision-{pane}").into())
}

/// The `@` before the revision chip of `pane`'s heading, when the pane shows jj's `@`.
#[must_use]
pub fn working_copy_mark_id(pane: usize) -> ElementId {
    ElementId::Name(format!("working-copy-mark-{pane}").into())
}

/// The part on display row `sub` of `row` of the line that joins a run of `pane`'s origin
/// column.
#[must_use]
pub fn origin_line_id(pane: usize, row: RowIx, sub: usize) -> ElementId {
    ElementId::Name(format!("origin-line-{pane}-{row}-{sub}").into())
}

/// The origin column cell of `pane` on `row`, which holds the hover card.
#[must_use]
pub fn origin_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("origin-{pane}-{row}").into())
}

/// The chip in the origin column cell of `pane` on `row`.
#[must_use]
pub fn origin_chip_id(pane: usize, row: RowIx) -> ElementId {
    ElementId::Name(format!("origin-chip-{pane}-{row}").into())
}

/// Whether the editors colour their text by its language's syntax (spec §6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Highlighted,
    Plain,
}

/// The `syntax-highlighting` setting: `true` is [`Syntax::Highlighted`].
impl From<bool> for Syntax {
    fn from(on: bool) -> Self {
        if on { Self::Highlighted } else { Self::Plain }
    }
}

impl PickState {
    fn of(doc: &MergeDocument, region: RegionIx, source: Source) -> Self {
        let unresolved = *doc.resolution(region) == Resolution::Unresolved;
        if doc.is_kept_in_part(region) {
            Self::Part
        } else if doc.is_picked(region, source) {
            Self::On
        } else if unresolved && matches!(source, Source::Side(_)) {
            Self::Shown
        } else {
            Self::Off
        }
    }
}

/// Where a merge run's line origins come from (spec §7.3): its output, title and working
/// directory, as [`merge_session::origin::find_merge`] takes them, and the run's repository.
#[derive(Debug, Clone)]
pub struct OriginLookup {
    pub output: PathBuf,
    pub title: Option<String>,
    pub cwd: PathBuf,
    /// The commit of each side of the file `output`, where the conflict tells them. Without
    /// them, the lookup finds the commits that the operation of the VCS merges.
    pub sides: Option<Vec<Option<vcs::CommitId>>>,
    /// The repository the command line opened; an empty slot finds it from the paths.
    pub repo: Handoff,
}

impl OriginLookup {
    /// The sources of the merge of `inputs`, named by `labels`, in the run's repository.
    fn find(&self, inputs: &Inputs, labels: &document::Labels) -> Result<origin::Found, VcsError> {
        let (repo, output) = (self.repo.take(), self.cwd.join(&self.output));
        match &self.sides {
            Some(sides) => origin::find_sides(repo, &output, sides, inputs),
            None => find_merge(repo, &output, self.title.as_deref(), inputs, labels),
        }
    }
}

/// Choices for one window that do not change the merge.
#[derive(Debug, Clone)]
pub struct WindowSettings {
    /// The window title; [`strings::APP_NAME`] without one.
    pub title: Option<String>,
    /// The result opens with soft wrap, for inputs of up to [`SOFT_WRAP_MAX_LINES`] lines.
    pub soft_wrap: bool,
    /// Whether every pane opens with its whitespace shown (spec §5).
    pub whitespace: Visibility,
    /// Whether every pane frames its lookalike characters (spec §5).
    pub lookalikes: Visibility,
    /// Whether the diff window opens with its unchanged regions collapsed (spec §5).
    pub collapsing: Collapsing,
    /// How the diff window lays out the two sides (spec §5).
    pub diff_layout: merge_config::settings::DiffLayout,
    /// Where Save & Exit saves (spec §6.2), with the VCS conflict each save is recorded in
    /// (spec §7.4).
    pub destination: Option<Destination>,
    /// Where the recovery journal goes; none without one.
    pub journal_dir: Option<PathBuf>,
    /// The commands of `--commands`, checked against the document, which the window applies
    /// when it opens, each one step of Undo and of the journal (spec §6.1).
    pub proposed: Vec<Command>,
    /// The path that names the journal from one run to the next (spec §6.2); `output` without
    /// one.
    pub journal_name: Option<PathBuf>,
    pub typography: Typography,
    /// The size the window opens at; no larger than its display.
    pub window_size: Size<Pixels>,
    /// The rows and the result share a scroll position (spec §5).
    pub scroll_sync: bool,
    /// When the panes show their scrollbars (spec §6.4).
    pub scrollbars: Scrollbars,
    /// A three-way merge opens with the base pane showing.
    pub base_pane: bool,
    /// Whether the window opens with the origin column (spec §6.4).
    pub origin_column: Visibility,
    /// The ID that names a jj revision in the headings and the origin column (spec §6.4).
    pub revision_id: IdKind,
    /// The windows' appearance (spec §6.4).
    pub theme: merge_config::settings::Theme,
    /// The tones' colours (spec §6.4).
    pub colours: Colours,
    /// What Save & Exit does while conflicts are unresolved (spec §6.4).
    pub unresolved_save: UnresolvedSave,
    /// The line endings Save writes (spec §6.4).
    pub line_ending: OutputEnding,
    /// The result colours its text by the language its file names name (spec §6.4).
    pub syntax: Syntax,
    /// The most bytes a file the window's run reads may hold (spec §4.1).
    pub limit: ByteLimit,
    /// Where the inputs' line origins come from; none for a merge no VCS started.
    pub origins: Option<OriginLookup>,
    /// What the open dialog aligns the merge it starts with.
    pub options: MergeOptions,
    /// What settles the merge a diff window's Resolve opens.
    pub rules: MergeRules,
    /// What the open dialog compares the diff it starts with (spec §6.4).
    pub diff_options: DiffOptions,
    /// Drive the window and report its frames (DESIGN.md §A6.7).
    pub measure: Option<Measure>,
    /// The inputs' file names, which title the panes of inputs without a label.
    pub file_names: FileNames,
    /// The copies of a divergent change that the sides show.
    pub copies: Vec<CopyIds>,
    /// The repository the merge runs in, which the status bar names; none outside one.
    pub repo: Option<RepoKind>,
    /// The run's working directory; none when the process has none.
    pub cwd: Option<PathBuf>,
    /// Whether the window watches `output` for changes another program makes (spec §6.3).
    pub watch_output: Watching,
    /// A warning the window shows above its panes while it is open, such as the stack
    /// window's word that a path's conflict arises in another commit.
    pub notice: Option<SharedString>,
    /// Whether the window changes the merge (spec §7.5.4).
    pub editing: Editing,
    /// The diff this window opened in place of, which Show as diff opens; the window then
    /// ends as that diff would (spec §7.5.4).
    pub stands_for: Option<Box<StandIn>>,
    /// The conflicts each parent commit holds at the merged path (spec §7.5.1): the window
    /// draws the conflicts they share with the merge in the inherited tone.
    pub parents: Vec<Inputs>,
}

/// Whether a merge window watches OUTPUT for changes another program makes (spec §6.3).
/// Tests leave it off and call [`MergeWindow::output_disk_changed`] in its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Watching {
    #[default]
    Off,
    On,
}

impl Watching {
    pub(crate) fn is_on(self) -> bool {
        self == Self::On
    }
}

/// Whether a merge window changes the merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Editing {
    #[default]
    Allowed,
    /// The window shows the merge and changes nothing: no pick, edit, undo or save, no
    /// journal, and Close ends it at once (spec §7.5.4).
    ReadOnly,
}

impl WindowSettings {
    /// The file Save & Exit writes; none for a jj commit's conflict.
    #[must_use]
    pub fn output(&self) -> Option<&Path> {
        self.destination.as_ref().and_then(Destination::file)
    }

    /// The path that names the result: the output, or a jj commit's conflicted path.
    #[must_use]
    pub fn result_name(&self) -> Option<&Path> {
        self.destination.as_ref().map(Destination::name)
    }
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            title: None,
            soft_wrap: false,
            whitespace: Visibility::Hidden,
            lookalikes: Visibility::Shown,
            collapsing: Collapsing::default(),
            diff_layout: merge_config::settings::DiffLayout::SideBySide,
            destination: None,
            journal_dir: None,
            proposed: Vec::new(),
            journal_name: None,
            typography: Typography::default(),
            window_size: crate::window_size(merge_config::settings::DEFAULT_WINDOW_SIZE),
            scroll_sync: true,
            scrollbars: Scrollbars::Always,
            base_pane: false,
            origin_column: Visibility::Hidden,
            revision_id: IdKind::default(),
            theme: merge_config::settings::Theme::System,
            colours: DEFAULT_COLOURS,
            unresolved_save: UnresolvedSave::Confirm,
            line_ending: OutputEnding::Keep,
            syntax: Syntax::Highlighted,
            limit: ByteLimit::DEFAULT,
            origins: None,
            options: MergeOptions::default(),
            rules: MergeRules::default(),
            diff_options: merge_config::settings::Settings::default().two_way(),
            measure: None,
            file_names: FileNames::default(),
            copies: Vec::new(),
            repo: None,
            cwd: None,
            watch_output: Watching::Off,
            notice: None,
            editing: Editing::Allowed,
            stands_for: None,
            parents: Vec::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error(transparent)]
    Panes(#[from] PaneError),
    #[error("cannot open the window: {0}")]
    Window(#[from] anyhow::Error),
    /// The window that asked for this one closed first.
    #[error("the window that opens this one is closed")]
    ParentClosed,
}

/// A window the platform is opening: it gives the window and its view once open.
pub type Opening<V> = Task<Result<(AnyWindowHandle, Entity<V>), OpenError>>;

/// Open a window whose end goes to `finish`, which owns the window from its creation.
pub(crate) fn open_window<V: Render>(
    options: WindowOptions,
    finish: &Finish,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Opening<V> {
    if finish.is_over() {
        return Task::ready(Err(OpenError::ParentClosed));
    }
    let (finish, opening) = (finish.clone(), finish.begin_open());
    let task = open_unowned_window(options, cx, move |window, cx| {
        finish.own(window.window_handle(), cx);
        build(window, cx)
    });
    cx.spawn(async move |_| {
        let opened = task.await;
        drop(opening);
        opened
    })
}

/// Apply the look of a window whose end goes to `finish`. After that end no window opens, so this
/// gives the error of [`open_window`] and changes nothing.
pub(crate) fn apply_look(
    theme: merge_config::settings::Theme,
    colours: &Colours,
    text: Pixels,
    finish: &Finish,
    cx: &mut App,
) -> Result<(), OpenError> {
    if finish.is_over() {
        return Err(OpenError::ParentClosed);
    }
    crate::apply_theme(theme, colours, text, cx);
    Ok(())
}

/// Open a window that has no end, through gpui-kit.
pub(crate) fn open_unowned_window<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Opening<V> {
    let task = gpui_kit::open_window(options, cx, build);
    cx.spawn(async move |_| Ok(task.await?))
}

/// `opening`, then `opened` on its view once the window is open.
pub(crate) fn then_update<V: 'static>(
    opening: Opening<V>,
    cx: &mut App,
    opened: impl FnOnce(&Entity<V>, &mut App) + 'static,
) -> Opening<V> {
    cx.spawn(async move |cx| {
        let (window, view) = opening.await?;
        cx.update(|cx| opened(&view, cx));
        Ok((window, view))
    })
}

/// Why the session cannot switch to a rebuilt document.
#[derive(Debug, thiserror::Error)]
pub(crate) enum RebuildError {
    #[error(transparent)]
    Restore(#[from] RestoreError),
    #[error(transparent)]
    Labels(#[from] LabelCountError),
    #[error(transparent)]
    Panes(#[from] PaneError),
    #[error(transparent)]
    Markers(#[from] merge_session::MarkerLimitError),
}

impl RebuildError {
    /// The error in the run's language. Label and pane counts mark a bug, and stay English.
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Restore(error) => crate::error_text::describe(error),
            Self::Markers(error) => crate::error_text::describe(error),
            Self::Labels(_) | Self::Panes(_) => self.to_string(),
        }
    }
}

/// Log the refusal of `what`: expected while a save runs, a defect otherwise.
fn log_refused(refused: &Refused, what: &str) {
    match refused {
        Refused::Saving => tracing::debug!(what, "refused while a save runs"),
        Refused::Ended => tracing::debug!(what, "refused after the session ended"),
        Refused::ReadOnly => tracing::debug!(what, "refused: the merge is read-only"),
        Refused::Core(error) => tracing::error!(%error, what, "the core refused"),
    }
}

/// `doc` with the rows of `panes`.
fn with_rows(doc: MergeDocument, panes: PaneSet) -> Result<(MergeDocument, RowMap), RebuildError> {
    let rows = RowMap::new(&doc, panes)?;
    Ok((doc, rows))
}

pub struct MergeWindow {
    menu_bar: crate::menu_bar::WindowMenu,
    /// Keeps the window at `window_size` across a frame triad draws.
    fit: crate::decorations::Fit,
    /// The document, its journal and its save: the source of truth.
    session: Session,
    palette: Palette,
    panes: PaneSet,
    rows: RowMap,
    /// The ends of each side's moved blocks in `rows`, found again when the rows change.
    move_ends: Vec<MoveEnd>,
    /// The width of each strip in this frame.
    strip_width: Pixels,
    highlights: Highlights,
    /// The inputs' syntax spans, as their parses land.
    syntax: InputSyntax,
    /// Which lookalike characters the top panes mark (spec §5); none while the setting is off.
    lookalikes: Option<Marking>,
    colouring: Colouring,
    /// The inputs' parse has started; it runs once, when the colours first show.
    parsing: bool,
    headings: Vec<Heading>,
    /// The result pane's heading, from the output's file name.
    result_heading: Heading,
    file_names: FileNames,
    copies: Vec<CopyIds>,
    /// The tasks that write the session's journal.
    journal: JournalTasks,
    /// The journal of a restore that came during a save, for when the save ends.
    restore_due: Option<Journal>,
    /// The search for a crashed session's journal that ended during a save, for when the save
    /// ends.
    found_due: Option<FoundJournal>,
    result: Entity<EditorState>,
    regions: RangeDecorationCollection,
    /// The bar at the result's left edge beside the highlighted region.
    edge: EdgeBar,
    /// The frame a jump blinks around the highlighted region in the result.
    frame: RangeDecorationCollection,
    /// The current region and its bytes in the result, unless it is unchanged.
    highlighted: Option<(RegionIx, Range<usize>)>,
    /// The highlight's blink after a jump.
    flash: Flash<()>,
    /// The fill a step through the result's search blinks over the match it reached.
    found_flash: RangeDecorationCollection,
    /// The frames around the result's lookalike characters (spec §5).
    result_frames: EditorFrames,
    /// The steps the result's search takes.
    result_steps: SearchSteps,
    /// The blink of the match a search step reached.
    found: Flash<Found>,
    recorded: Recorded,
    status: SharedString,
    repo: Option<RepoKind>,
    /// The core's counts behind the status line and the conflict badge.
    counts: Status,
    /// The overview ruler's marks (`docs/DESIGN.md` §E4).
    ruler: Rc<[RulerMark]>,
    /// The result's scroll, for the ruler's thumb.
    ruler_feed: scrollbars::Feed,
    ruler_drag: ruler::Dragging,
    /// When the rows' bar shows (spec §6.4).
    scrollbar_mode: ScrollbarMode,
    /// The number of the conflict holding the caret, and the sides it keeps in a merge of
    /// more than two, for the conflict badge.
    conflict_number: Option<usize>,
    conflict_sides: Option<Sides>,
    /// The panes' scroll, soft wrap, scroll sync and the region `go_to` brings into view.
    scroll: PaneScroll,
    /// The region of each result placeholder, in order, for scroll sync's result rows.
    placeholders: Vec<RegionIx>,
    /// The result's spacer notes, each with its region, before the current region's marks.
    result_notes: Vec<(RegionIx, SpacerNote)>,
    typography: Typography,
    /// Whether every pane shows its whitespace (spec §5).
    whitespace: Visibility,
    /// Measures the inputs' columns off the UI thread; replacing it cancels it, so only the
    /// latest measurement lands.
    column_measure: Task<()>,
    /// The config file's bad lines, which the settings banner shows.
    settings_errors: Option<SharedString>,
    /// The most bytes one input may hold, which a restored merge's markers keep to too.
    limit: ByteLimit,
    /// The opener's warning, which a banner shows while the window is open.
    notice: Option<SharedString>,
    /// The window's title while this view shows.
    window_title: SharedString,
    /// Where the end of the window goes.
    finish: Finish,
    /// The diff this window stands in for, and its view once Show as diff built it.
    stands_for: Option<Box<StandIn>>,
    diff_view: Option<Entity<DiffWindow>>,
    /// The comparison that Show as diff waits for.
    comparing: Option<Task<()>>,
    /// The conflicts a parent commit holds too, drawn in the inherited tone.
    inherited: Inherited,
    /// The sides that jj cancels in the conflicts, which show as sides that did not change.
    cancelled: Cancelled,
    /// What the last Save or Save Copy As wrote, until the merge next changes.
    save_note: Option<SharedString>,
    cards: Cards,
    /// The latest copy being written. Each copy waits for the one before, and the window
    /// exits only once the last has landed.
    copying: Option<WriteTask>,
    /// A save's write and record, running off the UI thread while the session is saving.
    save_task: Option<WriteTask>,
    go_to_line: go_to_line::Field,
    /// The input panes' matches of the result search's query.
    input_find: input_find::Found,
    /// The top panes' focus and selection.
    input_select: InputSelect,
    /// The steps that scroll the top panes while a selection drag holds the pointer past
    /// their edge.
    autoscroll: Option<Task<()>>,
    /// The line last picked by a press on its number, where a shift-press runs from.
    line_anchor: Option<LineTarget>,
    pinned: Option<Pin>,
    measurement: Measurement,
    /// The inputs' line origins and their column.
    origin_column: OriginColumn,
    /// Labels the result's origin column off the UI thread; replacing it cancels it.
    result_labels: Option<Task<()>>,
    /// The collapsed unchanged regions.
    collapse: Collapse,
    /// Whether another program changed OUTPUT; none without an output.
    output_watch: Option<OutputWatch>,
    /// The question about a changed OUTPUT is open: the merge takes no commands.
    asking_output: bool,
    /// What makes the window a page beside a list of files; none in a window of its own.
    page: Option<Page>,
    _subscriptions: Vec<Subscription>,
}

/// The merge window's collapsed unchanged regions (spec §5).
struct Collapse {
    on: bool,
    /// The lines a collapsed region keeps at each end that faces another region.
    context: usize,
    opened: MergeOpened,
    /// The folds the panes show.
    folds: Vec<MergeFold>,
}

impl Collapse {
    fn new(collapsing: Collapsing) -> Self {
        Self {
            on: collapsing.on,
            context: collapsing.context_lines,
            opened: MergeOpened::default(),
            folds: Vec::new(),
        }
    }

    /// The folds of `doc` over `rows` while collapsed; none otherwise.
    fn folds(&self, doc: &MergeDocument, rows: &RowMap) -> Vec<MergeFold> {
        if self.on { merge_fold::folds(doc, rows, self.context, &self.opened) } else { Vec::new() }
    }
}

/// The panes a merge shows at first: left and right, or every side of a wider merge.
#[must_use]
pub fn default_panes(doc: &MergeDocument) -> PaneSet {
    let inputs = doc.inputs();
    if inputs.is_three_way() { PaneSet::LeftRight } else { PaneSet::sides(inputs.sides().len()) }
}

/// How many of `columns` top panes open in a window `width` wide, while the others are strips.
/// `rem` is the rem of the window.
fn open_panes(width: Pixels, columns: usize, rem: Pixels) -> usize {
    let (pane, strip) = (MIN_OPEN_PANE.to_pixels(rem), STRIP_WIDTH.to_pixels(rem));
    (1..=MAX_OPEN_PANES)
        .rev()
        .find(|&open| pane * open + strip * columns.saturating_sub(open) <= width)
        .unwrap_or(1)
}

/// The width of each of `strips` strips beside `open` panes in a window `width` wide. `rem` is
/// the rem of the window.
fn strip_width(width: Pixels, open: usize, strips: usize, rem: Pixels) -> Pixels {
    let count = |columns: usize| f32::from(u16::try_from(columns.max(1)).unwrap_or(u16::MAX));
    let least = width / count(open + strips) * MIN_STRIP_SHARE;
    let share = (width - MIN_PANE_BESIDE_STRIPS.to_pixels(rem) * open) / count(strips);
    share.max(least).min(STRIP_WIDTH.to_pixels(rem))
}

/// Whether `doc` chooses which changes of one file to keep. Each change then takes one of its
/// two versions, and its base is the left pane.
fn selecting(doc: &MergeDocument) -> bool {
    matches!(doc.options().purpose, Purpose::Selection { .. })
}

/// Open a merge window. The task fails with [`OpenError`] when the panes do not fit the merge
/// or the platform refuses a window. The end of the window goes to `finish`.
pub fn open(
    doc: MergeDocument,
    settings: WindowSettings,
    finish: Finish,
    cx: &mut App,
) -> Opening<MergeWindow> {
    let text = settings.typography.size;
    if let Err(over) = apply_look(settings.theme, &settings.colours, text, &finish, cx) {
        return Task::ready(Err(over));
    }
    let base = settings.base_pane && !selecting(&doc);
    let panes = default_panes(&doc).with_base(base, doc.inputs());
    let window_bounds = crate::window_bounds(settings.window_size, cx);
    let width = window_bounds.get_bounds().size.width;
    let panes = panes.at_most(open_panes(width, panes.shown().len(), cx.theme().font_size));
    let rows = match RowMap::new(&doc, panes) {
        Ok(rows) => rows,
        Err(error) => return Task::ready(Err(error.into())),
    };
    let options =
        WindowOptions { window_bounds: Some(window_bounds), ..crate::menu_bar::window_options(cx) };
    open_window(options, &finish.clone(), cx, move |window, cx| {
        let view = cx.new(|cx| MergeWindow::new(doc, panes, rows, &settings, finish, window, cx));
        show(&view, window, cx);
        view.update(cx, |this, cx| {
            for command in settings.proposed {
                this.propose(command, window, cx);
            }
        });
        // A measured run starts at the top, so runs compare with the ones in DESIGN.md §A6.7.
        if settings.measure.is_none() {
            view.update(cx, |this, cx| this.open_on_first_target(window, cx));
        }
        view
    })
}

/// Make `view` the one `window` shows: its title, its focus and its close.
pub(crate) fn show(view: &Entity<MergeWindow>, window: &mut Window, cx: &mut App) {
    window.set_window_title(&view.read(cx).window_title);
    // Keys reach the window only through a focused element.
    let result = view.read(cx).result.clone();
    result.update(cx, |state, cx| state.focus(window, cx));
    // Closing the window is Cancel, which decides whether and how the session ends.
    let this = view.downgrade();
    crate::closing::on_close(window, cx, move |window, cx| {
        ignore_closed_view(this.update(cx, |this, cx| this.cancel(window, cx)));
        false
    });
}

/// Where `settings` say Save & Exit writes, and how.
fn save_target(settings: &WindowSettings) -> SaveTarget {
    SaveTarget {
        destination: settings.destination.clone(),
        line_ending: settings.line_ending,
        unresolved_save: settings.unresolved_save,
    }
}

/// The language of `doc`'s merge: the one its file names give, else its inputs' first lines.
fn language(doc: &MergeDocument, settings: &WindowSettings) -> Option<Language> {
    let names = Language::of_run(
        settings.file_names.paths(),
        settings.result_name(),
        settings.title.as_deref(),
    );
    merge_session::language(names, doc.inputs())
}

/// The result editor on `doc`'s text, recording its edits in `recorded`. It colours a chunk
/// at a time (`editor_syntax`).
fn result_editor(
    doc: &MergeDocument,
    settings: &WindowSettings,
    wrap: Wrap,
    colouring: Colouring,
    recorded: &Recorded,
    window: &mut Window,
    cx: &mut Context<MergeWindow>,
) -> Entity<EditorState> {
    // The editor needs its own copy of the starting text.
    let text = doc.text();
    let presentation = editor_sync::Presentation {
        language: colouring.editor_language(),
        wrap: wrap.wraps(),
        whitespace: settings.whitespace.shown(),
        tabs: settings.typography.tab_size(),
    };
    let factory = colouring.editor_factory();
    cx.new(|cx| {
        let mut state = presentation.editor(text, recorded, window, cx);
        if let Some(factory) = factory {
            state.set_highlighter_factory(factory, cx);
        }
        state
    })
}

impl MergeWindow {
    /// How the top panes draw a line.
    fn drawing(&self) -> Drawing {
        drawing(&self.typography, self.whitespace.shown())
    }

    /// The colours of the window's theme.
    fn tones(&self, cx: &App) -> &Tones {
        self.palette.tones(cx.theme().is_dark())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one line per field of the window, which it builds whole"
    )]
    fn new(
        doc: MergeDocument,
        panes: PaneSet,
        rows: RowMap,
        settings: &WindowSettings,
        finish: Finish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let recorded = Recorded::default();
        let wrap = input_wrap(&doc, settings.soft_wrap);
        let palette = Palette::new(&settings.colours);
        let tones = palette.tones(cx.theme().is_dark());
        let inherited = Inherited::find(&doc, &settings.parents);
        let cancelled = Cancelled::find(&doc);
        let decorations = region_decorations(&doc, &inherited, tones);
        let colouring = Colouring::new(language(&doc, settings), settings.syntax);
        let result = result_editor(&doc, settings, wrap, colouring, &recorded, window, cx);
        // `show_folds` sets the spacers once the window stands.
        let (regions, [edge, frame, found_flash]) = result.update(cx, |state, cx| {
            let regions = state.create_range_decorations_collection(decorations, cx);
            let empty =
                std::array::from_fn(|_| state.create_range_decorations_collection(vec![], cx));
            (regions, empty)
        });
        let lookalikes =
            lookalike_frames::marking(settings.lookalikes.shown(), colouring.detected());
        let result_frames = EditorFrames::new(&result, lookalikes, tones.lookalike(), cx);
        let syntax =
            colouring.language().map_or_default(|language| Self::input_syntax(language, &doc));
        let go_to_line = go_to_line::Field::new(window, cx);
        let input_focus = cx.focus_handle();
        let cards = Cards::new(finish.clone(), result.read(cx).focus_handle(cx), cx);
        let subscriptions = Self::subscribe(&result, go_to_line.input(), &input_focus, window, cx);
        if let Some(lookup) = settings.origins.clone() {
            Self::load_origins(lookup, &doc, &finish, window, cx);
        }
        let column_measure = Self::measure_columns(
            &doc,
            drawing(&settings.typography, settings.whitespace.shown()),
            cx,
        );
        let (sides, bases) = (doc.inputs().sides().len(), doc.inputs().bases().len());
        let origin_column =
            OriginColumn::new(sides, bases, settings.origin_column, settings.revision_id);
        let counts = status::status(&doc, settings.line_ending);
        let ruler = merge_view::ruler::marks(&doc, &inherited).collect();
        let (scrollbar_mode, ruler_feed) = install_scrollbars(&result, settings.scrollbars, cx);
        let recovery = match settings.editing {
            Editing::Allowed => Self::journaling(&doc, settings, window, cx),
            Editing::ReadOnly => None,
        };
        let mut this = Self {
            // Before `doc` and `rows` move into the window.
            move_ends: moves::move_ends(&doc, &rows),
            strip_width: scale::pixels(STRIP_WIDTH, cx),
            menu_bar: crate::menu_bar::WindowMenu::new(cx),
            fit: crate::decorations::Fit::default(),
            status: strings::status(settings.repo, &counts).into(),
            repo: settings.repo,
            counts,
            ruler,
            ruler_feed,
            ruler_drag: ruler::Dragging::default(),
            scrollbar_mode,
            conflict_number: None,
            conflict_sides: None,
            highlights: Highlights::new(panes),
            syntax,
            lookalikes,
            colouring,
            parsing: colouring.language().is_some(),
            headings: headings(&doc, panes, &settings.file_names),
            result_heading: result_heading(&doc, settings),
            file_names: settings.file_names.clone(),
            copies: settings.copies.clone(),
            journal: JournalTasks::default(),
            restore_due: None,
            found_due: None,
            session: match settings.editing {
                Editing::Allowed => Session::new(doc, save_target(settings), recovery),
                Editing::ReadOnly => Session::read_only(doc, save_target(settings)),
            },
            panes,
            scroll: PaneScroll::new(rows.row_count(), wrap, settings.scroll_sync),
            collapse: Collapse::new(settings.collapsing),
            rows,
            result,
            regions,
            edge: EdgeBar::new(edge),
            frame,
            highlighted: None,
            flash: Flash::default(),
            found_flash,
            result_frames,
            result_steps: SearchSteps::default(),
            found: Flash::default(),
            recorded,
            placeholders: Vec::new(),
            result_notes: Vec::new(),
            typography: settings.typography.clone(),
            whitespace: settings.whitespace,
            column_measure,
            palette,
            settings_errors: None,
            limit: settings.limit,
            notice: settings.notice.clone(),
            window_title: crate::diff_window::window_title(settings.title.as_deref()),
            finish,
            stands_for: settings.stands_for.clone(),
            diff_view: None,
            comparing: None,
            inherited,
            cancelled,
            save_note: None,
            cards,
            copying: None,
            save_task: None,
            go_to_line,
            input_find: input_find::Found::default(),
            input_select: InputSelect::new(input_focus),
            autoscroll: None,
            line_anchor: None,
            pinned: None,
            measurement: Measurement::new(settings.measure),
            origin_column,
            result_labels: None,
            output_watch: None,
            asking_output: false,
            page: None,
            _subscriptions: subscriptions,
        };
        this.output_watch = Self::watch_output(settings, window, cx);
        this.stamp_output(window, cx);
        this.show_folds(cx);
        this
    }

    /// The frames of the top pane `pane`'s cell on row `row`, in bytes of the text it
    /// draws; none for a filler row.
    #[must_use]
    pub fn cell_frames(&self, pane: usize, row: RowIx) -> Option<Vec<Range<usize>>> {
        let cells = self.rows.get_row(self.session.document(), row)?;
        let line = (*cells.cells.get(pane)?)?;
        let source = *self.panes.sources().get(pane)?;
        let text = self.session.document().inputs().text(source).line(line);
        let lookalikes = line_lookalikes(self.lookalikes, text);
        let (_, _, frames) =
            runs::cell::<()>(text, &CellSpans::None, &[], &[], None, lookalikes, self.drawing());
        Some(frames)
    }

    /// The bytes of the result that its lookalike frames cover now.
    #[must_use]
    pub fn result_lookalike_frames(&self, cx: &App) -> Vec<Range<usize>> {
        self.result_frames.ranges(cx)
    }

    /// Measure the columns of each input's lines off the UI thread, for the top panes' sideways
    /// scroll and the parts they draw of long lines.
    fn measure_columns(doc: &MergeDocument, drawing: Drawing, cx: &mut Context<Self>) -> Task<()> {
        let inputs = doc.inputs();
        let sides = (0..inputs.sides().len()).map(Source::Side);
        let bases = (0..inputs.bases().len()).map(Source::Base);
        // Texts share their content, so the copies are O(1).
        let texts: Vec<_> =
            sides.chain(bases).map(|source| (source, inputs.text(source).clone())).collect();
        cx.spawn(async move |this, cx| {
            let columns =
                cx.background_spawn(async move { sideways::measure(&texts, drawing) }).await;
            ignore_closed_view(this.update(cx, |this, cx| {
                let font = gpui_kit::font(this.typography.editor_font(cx.theme()));
                let size = this.typography.size;
                this.scroll.sideways_mut().set_columns(columns, cx.text_system(), &font, size);
                cx.notify();
            }));
        })
    }

    /// The inputs' syntax under `language`, none cut or parsed yet: each chunk parses when
    /// its rows show (`docs/DESIGN.md` §F4).
    fn input_syntax(language: Language, doc: &MergeDocument) -> InputSyntax {
        let inputs = doc.inputs();
        let sides = (0..inputs.sides().len()).map(Source::Side);
        let bases = (0..inputs.bases().len()).map(Source::Base);
        let texts = sides.chain(bases).map(|source| (source, inputs.text(source)));
        InputSyntax::building(language, texts, merge_syntax::syntax::CHUNK_LINES, Limits::DEFAULT)
    }

    /// Build the grammar, cut the inputs into chunks and check the cuts, and parse the queued
    /// chunks, as many as each input has parses free, off the UI thread. A chunk's rows draw in colour when
    /// it lands.
    fn start_parses(&mut self, cx: &mut Context<Self>) {
        if let Some(language) = self.syntax.take_grammar() {
            cx.spawn(async move |this, cx| {
                let grammar = cx.background_spawn(async move { syntax::grammar(language) }).await;
                ignore_closed_view(this.update(cx, |this, cx| {
                    this.syntax.grammar_landed(grammar);
                    this.start_parses(cx);
                    cx.notify();
                }));
            })
            .detach();
        }
        for step in self.syntax.take_cut_steps() {
            cx.spawn(async move |this, cx| {
                let source = step.source;
                let landed = cx.background_spawn(async move { step.run() }).await;
                ignore_closed_view(this.update(cx, |this, cx| {
                    this.syntax.cut_landed(source, landed);
                    this.start_parses(cx);
                    cx.notify();
                }));
            })
            .detach();
        }
        while let Some(parse) = self.syntax.next_parse() {
            cx.spawn(async move |this, cx| {
                let (source, chunk) = (parse.source, parse.chunk);
                let spans = cx.background_spawn(async move { parse.run() }).await;
                ignore_closed_view(this.update(cx, |this, cx| {
                    this.syntax.landed(source, chunk, Some(spans));
                    this.chunk_landed(source, chunk);
                    this.start_parses(cx);
                    cx.notify();
                }));
            })
            .detach();
        }
    }

    /// Note that chunk `chunk` of `source` has landed; a run measuring syntax reports when.
    fn chunk_landed(&mut self, source: Source, chunk: merge_view::chunks::ChunkId) {
        let pending = self.syntax.pending();
        let Some(run) = self.measurement.running_mut().filter(|run| run.mode() == Mode::Syntax)
        else {
            return;
        };
        let took = run.started().elapsed();
        let what = format!("parsed {source:?} {chunk:?}");
        eprintln!("{}: {}", strings::MEASURE, measure::span(&what, took));
        if pending == 0 {
            eprintln!("{}: {}", strings::MEASURE, measure::span(measure::PARSED, took));
            run.note_parsed(took);
        }
    }

    /// `pane`'s heading as drawn: its title, without a leading ID its chip shows, and the
    /// revision chip; none for a pane the window lacks.
    #[must_use]
    pub fn heading_text(&self, pane: usize) -> Option<HeadingText> {
        let source = *self.panes.sources().get(pane)?;
        let title = &self.headings.get(pane)?.title;
        if let Some(ids) = self.copy_of(source)
            && let Some((before, after)) = ids.split(title)
        {
            let copy = CopyTitle { before: before.to_owned().into(), ids: ids.clone() };
            return Some(HeadingText {
                title: after.to_owned().into(),
                chip: None,
                chip_leads: false,
                copy: Some(copy),
            });
        }
        Some(self.origin_column.heading(source, title))
    }

    /// The copy of a divergent change that `source` shows.
    fn copy_of(&self, source: Source) -> Option<&CopyIds> {
        let Source::Side(side) = source else { return None };
        let number = self.session.document().labels().copy_number(side)?;
        self.copies.iter().find(|copy| copy.offset == number)
    }

    /// The byte ranges of the result's region bands, as the editor holds them after moving them
    /// with each edit.
    #[must_use]
    pub fn result_band_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.regions.get_ranges(cx)
    }

    /// The result's region bands, as the editor holds them after moving them with each edit.
    #[must_use]
    pub fn result_bands(&self, cx: &App) -> Vec<RangeDecoration> {
        self.regions.get_decorations(cx)
    }

    /// The result's region bands as the core gives them now.
    #[must_use]
    pub fn core_result_bands(&self, cx: &App) -> Vec<RangeDecoration> {
        let tones = self.palette.tones(cx.theme().is_dark());
        region_decorations(self.session.document(), &self.inherited, tones)
    }

    #[must_use]
    pub fn document(&self) -> &MergeDocument {
        self.session.document()
    }

    /// Where Save & Exit writes.
    #[must_use]
    pub fn output(&self) -> Option<&Path> {
        self.session.output()
    }

    /// A dry run of Save & Exit into the jj commit the merge came from, as it stands; none
    /// for a merge whose saves go to no commit (spec §7.5.1).
    #[must_use]
    pub fn preview_job(&self) -> Option<PreviewJob> {
        self.session.preview()
    }

    #[must_use]
    pub fn result_editor(&self) -> &Entity<EditorState> {
        &self.result
    }

    #[must_use]
    pub fn status_text(&self) -> &SharedString {
        &self.status
    }

    /// How `region` shows in the top pane of `source`.
    fn look(&self, region: RegionIx, source: Source) -> InputLook {
        let kind = self.session.document().region(region).kind;
        marks::input_look(kind, source, region, &self.inherited, &self.cancelled)
    }

    /// How `region` shows in each top pane, in pane order.
    fn looks(&self, region: RegionIx) -> Vec<InputLook> {
        self.panes.sources().into_iter().map(|source| self.look(region, source)).collect()
    }

    /// The band and the gutter mark of top pane `pane` on row `row`; none past the last pane
    /// or row.
    #[must_use]
    pub fn input_look(&self, pane: usize, row: RowIx) -> Option<InputLook> {
        let region = self.rows.get_row(self.session.document(), row)?.region;
        Some(self.look(region, *self.panes.sources().get(pane)?))
    }

    /// The text and highlights top pane `pane` draws on row `row`; none for a cell without
    /// a line.
    pub fn cell_highlights(
        &mut self,
        pane: usize,
        row: RowIx,
        cx: &App,
    ) -> Option<(SharedString, CellHighlights)> {
        let cells = self.rows.get_row(self.session.document(), row)?;
        let line = (*cells.cells.get(pane)?)?;
        let source = *self.panes.sources().get(pane)?;
        let tone = self.look(cells.region, source).tone;
        let changed = changed_colour(self.tones(cx), tone);
        let text = self.session.document().inputs().text(source);
        let part = Part::whole(text.line(line));
        let theme = &cx.theme().highlight_theme;
        let syntax = self.colouring.line(&self.syntax, source, line, &part.bytes, theme);
        let bytes = line_bytes(text, line);
        let matched: Vec<_> = self.input_find.in_line(pane, bytes, &part.bytes).collect();
        let fills = self.match_fills(pane, cx);
        let drawing = self.drawing();
        let spans = self.highlights.row(self.session.document(), &self.rows, row).get(pane)?;
        let selected = self.input_select.in_line(self.session.document(), source, line);
        let paint = CellPaint {
            fills,
            selected: cx.theme().selection,
            unusual: UnusualPaint::of(cx),
            drawing,
        };
        let overlays = Overlays { matched: &matched, selected, lookalikes: [] };
        let (text, highlights, _) =
            line_highlights(text.line(line), &part, spans, &syntax, overlays, changed, &paint);
        Some((text, highlights))
    }

    /// The panes' titles, in pane order.
    pub fn pane_titles(&self) -> impl Iterator<Item = &SharedString> {
        self.headings.iter().map(|heading| &heading.title)
    }

    /// The result heading's role chip, in capitals: none for a heading without one.
    #[must_use]
    pub fn result_role(&self) -> Option<&SharedString> {
        self.result_heading.role.as_ref()
    }

    /// The role chip of `pane`'s heading, in capitals: none for a pane the window lacks or
    /// a heading without a chip.
    #[must_use]
    pub fn heading_role(&self, pane: usize) -> Option<&SharedString> {
        self.headings.get(pane)?.role.as_ref()
    }

    /// The result pane's title.
    #[must_use]
    pub fn result_title(&self) -> &SharedString {
        &self.result_heading.title
    }

    /// Whether the go-to-line field shows.
    #[must_use]
    pub fn go_to_line_open(&self) -> bool {
        self.go_to_line.is_open()
    }

    /// The result editor's edits, caret and search, and the go-to-line field's Enter.
    fn subscribe(
        result: &Entity<EditorState>,
        go_to_line: &Entity<InputState>,
        input_focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            // The top panes' selection ends when they lose the focus.
            cx.on_focus_out(input_focus, window, |this, _, _, cx| {
                tracing::debug!("top panes lost the focus; their selection ends");
                this.input_select.clear();
                cx.notify();
            }),
            cx.subscribe_in(
                result,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.send_edits(window, cx),
                    InputEvent::SpacerClick { line } => {
                        let fold =
                            merge_fold::fold_above_line(&this.collapse.folds, *line).cloned();
                        if let Some(fold) = fold {
                            this.open_fold(&fold, cx);
                        }
                    }
                    InputEvent::GutterMarkClick { line, column: GutterMarkColumn::Inner } => {
                        this.pick_block_at(Line::new(*line), window, cx);
                    }
                    _ => {}
                },
            ),
            // The caret moves without a `Change` event, so the badge follows every update.
            cx.observe(result, |this, _, cx| {
                this.follow_caret(cx);
                this.follow_search(cx);
            }),
            cx.subscribe_in(go_to_line, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.confirm_go_to_line(window, cx);
                }
            }),
            cx.observe_window_activation(window, |this, _, cx| {
                // Another window may have changed the menu bar meanwhile.
                this.menu_bar.forget();
                cx.notify();
            }),
        ]
    }

    /// The View menu items this window ticks.
    fn view_ticks(&self) -> crate::ViewTicks {
        crate::ViewTicks {
            base_pane: self.panes.shows_base(),
            origin_column: self.origin_column.shown(),
            origins_loaded: self.origin_column.origins().loaded(),
            syntax: self.colouring.shown(),
            soft_wrap: self.scroll.wrap().wraps(),
            whitespace: self.whitespace.shown(),
            collapse_unchanged: self.collapse.on,
            scroll_sync: self.scroll.syncing(),
            unified: false,
            // A path kept or dropped whole has no bit to choose by itself.
            executable: self
                .session
                .document()
                .executable()
                .and_then(|_| self.session.document().file_kept()),
            files: self.page.is_some(),
        }
    }

    /// Whether the highlight is blinking after a jump.
    #[must_use]
    pub fn flashing(&self) -> bool {
        self.flash.running()
    }

    /// Whether the current region's bars show now: there is a highlighted region, and no
    /// blink hides them.
    #[must_use]
    pub fn bar_shown(&self) -> bool {
        self.highlighted.is_some() && (!self.flash.running() || self.frame_shown())
    }

    /// Whether the current region's frame shows now: on a jump's blink's shown steps.
    #[must_use]
    pub fn frame_shown(&self) -> bool {
        self.highlighted.is_some() && self.flash.lit().is_some()
    }

    /// The byte ranges beside which the result draws the current region's bar.
    #[must_use]
    pub fn result_edge_bars(&self, cx: &App) -> Vec<Range<usize>> {
        self.edge.ranges(cx)
    }

    /// The byte ranges the result frames now.
    #[must_use]
    pub fn result_frames(&self, cx: &App) -> Vec<Range<usize>> {
        self.frame.get_ranges(cx)
    }

    /// The highlighted region and its bytes in the result: the current region, unless it
    /// is unchanged.
    #[must_use]
    pub fn highlighted(&self) -> Option<(RegionIx, Range<usize>)> {
        self.highlighted.clone()
    }

    #[must_use]
    pub fn panes(&self) -> PaneSet {
        self.panes
    }

    /// The region picks act on: the pinned one, or the one holding the caret.
    #[must_use]
    pub fn current_region(&self, cx: &App) -> RegionIx {
        let caret = ByteOffset::new(self.result.read(cx).cursor());
        nav::held_region(self.session.document(), self.pinned, caret)
    }

    fn is_highlighted(&self, region: RegionIx) -> bool {
        self.highlighted.as_ref().is_some_and(|&(r, _)| r == region)
    }

    /// Highlight the region holding the caret and number its conflict, and redraw when
    /// either changes. While edits wait for the core, its regions lag the caret;
    /// [`Self::refresh`] runs once they land.
    fn follow_caret(&mut self, cx: &mut Context<Self>) {
        if self.recorded.pending() {
            return;
        }
        let region = self.current_region(cx);
        let number = nav::conflict_number(self.session.document(), region);
        let sides = nav::conflict_sides(self.session.document(), region);
        let highlighted = (self.session.document().region(region).kind != Kind::Unchanged)
            .then(|| (region, self.session.document().region_bytes(region)));
        if highlighted != self.highlighted {
            self.highlighted = highlighted;
            self.paint_highlight(cx);
        }
        if (number, sides) != (self.conflict_number, self.conflict_sides) {
            (self.conflict_number, self.conflict_sides) = (number, sides);
            cx.notify();
        }
    }

    /// Mark the highlighted region's left edge in the result unless the blink hides it, and
    /// frame it on the blink's shown steps.
    fn paint_highlight(&mut self, cx: &mut Context<Self>) {
        let colour = self.tones(cx).current();
        let bytes = |shown: bool| {
            self.highlighted.as_ref().filter(|_| shown).map(|(_, bytes)| bytes.clone())
        };
        let (bar, frame) = (bytes(self.bar_shown()), bytes(self.frame_shown()));
        self.edge.show(bar, colour, cx);
        let frame = frame.map(|bytes| blink::region_frame(bytes, colour));
        self.frame.set(frame.into_iter().collect(), cx);
        let notes = self.marked_result_notes(cx);
        self.result.update(cx, |state, cx| state.set_spacer_notes(notes, cx));
        cx.notify();
    }

    /// The result's spacer notes with the current region's placeholders marked: the edge bar
    /// beside each while the bars show, and the frame round it while the frame shows when the
    /// region has no lines, since the placeholder then stands in for them.
    fn marked_result_notes(&self, cx: &App) -> Vec<SpacerNote> {
        let current = self.highlighted.as_ref().filter(|_| self.bar_shown());
        let framed = self.frame_shown();
        let colour = self.tones(cx).current();
        self.result_notes
            .iter()
            .map(|(region, note)| match current {
                Some((at, bytes)) if at == region => {
                    let note = note.clone().with_edge(colour);
                    if framed && bytes.is_empty() { note.with_border(colour) } else { note }
                }
                _ => note.clone(),
            })
            .collect()
    }

    /// Blink the frame and bars: shown and hidden in turn, starting shown, then the bars
    /// alone.
    fn start_flash(&mut self, cx: &mut Context<Self>) {
        Flash::start(self, (), |this| &mut this.flash, Self::paint_highlight, cx);
    }

    /// Blink the match a search step reached: shown and hidden in turn, starting shown and
    /// ending hidden. An input pane's current match takes the frame's colour while it shows;
    /// in the result, a fill in that colour shows under the search's own.
    fn start_found(&mut self, found: Found, cx: &mut Context<Self>) {
        Flash::start(self, found, |this| &mut this.found, Self::paint_found, cx);
    }

    fn paint_found(&mut self, cx: &mut Context<Self>) {
        let fill = match self.found.lit() {
            Some(Found::Result(start, end)) => {
                Some(blink::match_flash(start..end, self.tones(cx).current()))
            }
            Some(Found::Input(_)) | None => None,
        };
        self.found_flash.set(fill.into_iter().collect(), cx);
        cx.notify();
    }

    /// The fills of top pane `pane`'s matches: its current match takes the frame's colour
    /// while its blink shows.
    fn match_fills(&self, pane: usize, cx: &App) -> MatchFills {
        let fills = MatchFills::of(cx.theme().selection);
        if self.found.lit() == Some(Found::Input(pane)) {
            MatchFills { current: self.tones(cx).current(), ..fills }
        } else {
            fills
        }
    }

    /// The byte ranges the result fills now after a search step.
    #[must_use]
    pub fn find_flashes(&self, cx: &App) -> Vec<Range<usize>> {
        self.found_flash.get_ranges(cx)
    }

    /// Send the user's edits to the core, one batch per action. Each keystroke normally
    /// arrives alone. When several wait, the later ones are in the editor's offsets, which
    /// the core's corrections to the earlier ones would shift, so they go as one patch.
    fn send_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let doc = self.session.document();
        let core = doc.text_slice();
        let Some(batch) = editor_sync::take_batch(&self.result, &self.recorded, &core, cx) else {
            return;
        };
        self.pinned = None;
        match self.apply(Command::Edit(batch), cx) {
            Ok(applied) => {
                self.apply_patches(&applied.patches, Caret::Follow, window, cx);
                self.follow(&applied);
                self.refresh(cx);
            }
            Err(error) => {
                log_refused(&error, "an edit; reloading the result");
                self.reload_result(window, cx);
            }
        }
    }

    /// Run a command that is not an edit, after any edits still waiting.
    fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking_output {
            tracing::info!("a command while the question about the output is open; ignored");
            return;
        }
        self.send_edits(window, cx);
        match self.apply(command, cx) {
            Ok(applied) => {
                self.apply_patches(&applied.patches, Caret::AtChange, window, cx);
                self.follow(&applied);
                self.refresh(cx);
            }
            Err(error) => log_refused(&error, "a command"),
        }
    }

    /// Run a command of `--commands`. The core takes an edit as one that the result editor
    /// has made, so the editor then loads the text of the core.
    fn propose(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let edit = matches!(command, Command::Edit(_));
        self.run(command, window, cx);
        if edit {
            self.reload_result(window, cx);
        }
    }

    fn apply_patches(
        &self,
        patches: &[TextPatch],
        caret: Caret,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        editor_sync::apply_patches(&self.result, &self.recorded, patches, caret, window, cx);
    }

    /// Apply `command` to the session, which journals it, and write the journal once
    /// commands pause.
    fn apply(&mut self, command: Command, cx: &mut Context<Self>) -> Result<Applied, Refused> {
        let applied = self.session.apply(command)?;
        self.schedule_journal(cx);
        Ok(applied)
    }

    /// Show `errors`, the config file's bad lines, in the settings banner; no errors close it.
    pub fn set_settings_errors(&mut self, errors: &[String], cx: &mut Context<Self>) {
        self.settings_errors = settings_banner::text(errors);
        cx.notify();
    }

    /// The conflicts a parent commit holds too.
    #[must_use]
    pub fn inherited(&self) -> &Inherited {
        &self.inherited
    }

    /// The opener's warning, which a banner shows while the window is open.
    #[must_use]
    pub fn notice(&self) -> Option<&SharedString> {
        self.notice.as_ref()
    }

    /// The settings banner's text, if it shows.
    #[must_use]
    pub fn settings_banner(&self) -> Option<&SharedString> {
        self.settings_errors.as_ref()
    }

    fn follow(&mut self, applied: &Applied) {
        self.rows.update(self.session.document(), applied);
        self.highlights.update(applied);
        if applied.regions_changed {
            self.move_ends = moves::move_ends(self.session.document(), &self.rows);
            self.scroll.rows_changed(self.rows.row_count());
        }
    }
    fn reload_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.session.document().text();
        let caret = self.result.read(cx).cursor();
        editor_sync::reload(&self.result, &self.recorded, text, caret, window, cx);
        self.refresh(cx);
    }

    /// Redraw the region bands, marks and status from the core.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.save_note = None;
        self.result_frames.refresh(cx);
        // The editor stores only the span that differs from the bands its edits moved.
        self.regions.reconcile(self.core_result_bands(cx), cx);
        self.show_folds(cx);
        self.refresh_result_labels(Some(ORIGIN_DEBOUNCE), cx);
        self.counts = status::status(self.session.document(), self.session.line_ending());
        self.ruler = merge_view::ruler::marks(self.session.document(), &self.inherited).collect();
        self.follow_caret(cx);
        self.status = if self.is_whole() {
            strings::whole_status(self.repo, &self.counts)
        } else {
            strings::status(self.repo, &self.counts)
        }
        .into();
        cx.notify();
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.pinned = None;
        self.run(Command::Undo, window, cx);
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.pinned = None;
        self.run(Command::Redo, window, cx);
    }

    /// Toggle `source` in `region`'s pick, or clear the pick with `None`. In a selection, take
    /// `source` alone: a change is dropped or kept. The region stays current.
    fn pick(
        &mut self,
        region: RegionIx,
        source: Option<Source>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Source::Side(side)) = source
            && self.pick_whole(side, window, cx)
        {
            return;
        }
        let command = match source {
            Some(source) if selecting(self.session.document()) => {
                Command::Pick { region, sources: vec![source] }
            }
            Some(source) => Command::Toggle { region, source },
            None => Command::Clear { region },
        };
        self.run(command, window, cx);
        self.go_to(region, window, cx);
    }

    /// Toggle the line `target` names, or with `extend` the run from the line last pressed
    /// (spec §4.4). In a selection the run takes that line's state (spec §6.1). The region
    /// becomes current.
    fn pick_line(
        &mut self,
        target: LineTarget,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = self.line_anchor.replace(target.clone()).filter(|_| extend);
        let region = target.region;
        self.run(line_pick::press(self.session.document(), anchor.as_ref(), target), window, cx);
        self.go_to(region, window, cx);
    }

    /// Pick Selected Lines: toggle the lines the top panes' selection touches, in the region
    /// of its first line. Without a selection, or outside a region that differs, nothing. The
    /// focus and the selection stay in the top panes, so the key again turns the lines off.
    fn pick_selected_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selection) = self.input_select.selection() else {
            return;
        };
        if let Some(LineTarget { region, source, lines }) =
            line_pick::selected_lines(self.session.document(), selection)
        {
            self.run(Command::ToggleLines { region, source, lines }, window, cx);
        }
    }

    fn pick_current(
        &mut self,
        source: Option<Source>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_edits(window, cx);
        let region = self.current_region(cx);
        self.pick(region, source, window, cx);
    }

    /// Pick the source of the unresolved conflict block holding result `line`, as a click on
    /// its `!` asks (spec §5, Gutters). A line outside an unresolved conflict does nothing.
    fn pick_block_at(&mut self, line: Line, window: &mut Window, cx: &mut Context<Self>) {
        self.send_edits(window, cx);
        let Some((region, source)) = marks::unresolved_block_at(self.session.document(), line)
        else {
            return;
        };
        let sources = vec![source];
        self.run(Command::Pick { region, sources }, window, cx);
        self.go_to(region, window, cx);
    }

    /// Set the current region's pick to `choice`. The region stays current.
    fn take(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if let &[Source::Side(side)] = choice.sources()
            && self.pick_whole(side, window, cx)
        {
            return;
        }
        self.send_edits(window, cx);
        let region = self.current_region(cx);
        let sources = choice.sources().to_vec();
        self.run(Command::Pick { region, sources }, window, cx);
        self.go_to(region, window, cx);
    }

    /// Pick `source` in every region `scope` names, as one undo step (spec §4.4). The caret
    /// stays where it is.
    fn take_all(
        &mut self,
        scope: PickScope,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_edits(window, cx);
        let sources = vec![source];
        self.run(Command::PickAll { scope, sources }, window, cx);
    }

    /// Keep the change to a selection's executable bit, or drop it when it is kept.
    fn toggle_executable(
        &mut self,
        _: &ToggleExecutable,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(kept) = self.session.document().file_kept() {
            let side = if kept { LEFT } else { RIGHT };
            self.run(Command::PickFile { source: Source::Side(side) }, window, cx);
        }
    }

    /// Take the current region's suggestion `wanted` as an edit, when the region offers it
    /// (spec §4.4). The regions it changes become `Edited` in one undo step, as if the user had
    /// typed the text.
    fn take_suggestion(
        &mut self,
        wanted: EditSuggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_edits(window, cx);
        let region = self.current_region(cx);
        if let Some(batch) = suggest::edit(self.session.document(), region, wanted) {
            self.edit_regions(batch, region, window, cx);
        }
    }

    /// Apply `batch` to the result as one edit, then return to `region`.
    fn edit_regions(
        &mut self,
        batch: EditBatch,
        region: RegionIx,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(refused) = self.session.accepts() {
            log_refused(&refused, "a suggested edit");
            return;
        }
        if self.asking_output {
            tracing::info!("a suggested edit while the question about the output is open; ignored");
            return;
        }
        // The editor takes the text first, as when the user types; the core then records it.
        self.apply_patches(&batch.0, Caret::AtChange, window, cx);
        self.pinned = None;
        match self.apply(Command::Edit(batch), cx) {
            Ok(applied) => {
                self.apply_patches(&applied.patches, Caret::Follow, window, cx);
                self.follow(&applied);
                self.refresh(cx);
            }
            Err(error) => {
                log_refused(&error, "a suggested edit; reloading the result");
                self.reload_result(window, cx);
            }
        }
        self.go_to(region, window, cx);
    }

    /// Bind the commands that change the merge or save it: side and merge picks (unless
    /// `selecting`), the executable bit (with `executable`), undo, redo, and outside a page,
    /// whose host saves every file at once, the saves.
    fn on_change_actions(
        &self,
        root: Div,
        selecting: bool,
        executable: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        Self::on_side_actions(root, cx)
            .when(!selecting, |root| Self::on_merge_actions(root, cx))
            .when(executable, |root| root.on_action(cx.listener(Self::toggle_executable)))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .when(self.page.is_none(), |root| {
                root.on_action(cx.listener(Self::save))
                    .on_action(cx.listener(Self::save_and_exit))
                    .on_action(cx.listener(Self::save_copy_as))
            })
    }

    /// Bind the Merge menu's commands that choose one side on `root`.
    fn on_side_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &PickSelectedLines, window, cx| {
            this.pick_selected_lines(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleLeft, window, cx| {
            this.pick_current(Some(Source::Side(LEFT)), window, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleRight, window, cx| {
            this.pick_current(Some(Source::Side(RIGHT)), window, cx);
        }))
        .on_action(
            cx.listener(|this, _: &TakeLeft, window, cx| this.take(Choice::Left, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &TakeRight, window, cx| this.take(Choice::Right, window, cx)),
        )
        .on_action(cx.listener(|this, _: &TakeWholeLeft, window, cx| {
            this.take_all(PickScope::All, Source::Side(LEFT), window, cx);
        }))
        .on_action(cx.listener(|this, _: &TakeWholeRight, window, cx| {
            this.take_all(PickScope::All, Source::Side(RIGHT), window, cx);
        }))
    }

    /// Bind on `root` the commands only a merge has: those of a base, of both sides together
    /// and of conflicts. A selection leaves them unbound, so macOS greys their menu items.
    fn on_merge_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleBase, window, cx| {
            this.pick_current(Some(Source::Base(0)), window, cx);
        }))
        .on_action(
            cx.listener(|this, _: &ClearChoice, window, cx| this.pick_current(None, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &TakeBase, window, cx| this.take(Choice::Base, window, cx)),
        )
        .on_action(cx.listener(|this, _: &TakeLeftThenRight, window, cx| {
            this.take(Choice::LeftThenRight, window, cx);
        }))
        .on_action(cx.listener(|this, _: &TakeRightThenLeft, window, cx| {
            this.take(Choice::RightThenLeft, window, cx);
        }))
        .on_action(cx.listener(|this, _: &TakeLeftAllUnresolved, window, cx| {
            this.take_all(PickScope::Unresolved, Source::Side(LEFT), window, cx);
        }))
        .on_action(cx.listener(|this, _: &TakeRightAllUnresolved, window, cx| {
            this.take_all(PickScope::Unresolved, Source::Side(RIGHT), window, cx);
        }))
        .on_action(cx.listener(Self::toggle_base_pane))
        .on_action(cx.listener(|this, _: &TakeSortedUnion, window, cx| {
            this.take_suggestion(EditSuggestion::SortedUnion, window, cx);
        }))
        .on_action(cx.listener(|this, _: &CarryMovedEdit, window, cx| {
            this.take_suggestion(EditSuggestion::CarryEdit, window, cx);
        }))
        .on_action(cx.listener(|this, _: &DropDuplicate, window, cx| {
            this.take_suggestion(EditSuggestion::DropDuplicate, window, cx);
        }))
    }

    /// The right-click menu's choices for the current region.
    fn menu_choices(&self, cx: &App) -> Vec<MenuChoice> {
        if self.session.is_read_only() {
            return Vec::new();
        }
        let (doc, region) = (self.session.document(), self.current_region(cx));
        let resolution = doc.resolution(region);
        let current = Choice::of(resolution);
        if selecting(doc) {
            return choice::selection_choices(current, *resolution == Resolution::Auto).to_vec();
        }
        choice::menu_choices(current, &choice::suggested_actions(doc, region))
    }

    /// Put the caret at the start of `region` and bring its rows into view.
    fn go_to(&mut self, region: RegionIx, window: &mut Window, cx: &mut Context<Self>) {
        let region = region.min(RegionIx::new(self.session.document().regions().len() - 1));
        let caret = self.session.document().region_start(region);
        let result_top = -f32::from(self.result.read(cx).scroll_offset().y);
        self.result.update(cx, |state, cx| {
            let position = state.text().offset_to_position(caret.get());
            state.set_cursor_position(position, window, cx);
        });
        self.pinned = Some(Pin { region, caret });
        self.scroll.reveal(region, result_top);
        cx.notify();
    }

    /// Put the caret on the first unresolved conflict, else the first difference, so the
    /// choice keys act at once (spec §6.3). With neither it stays at the start.
    fn open_on_first_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = nav::first(self.session.document(), Target::Unresolved)
            .or_else(|| nav::first(self.session.document(), Target::Difference));
        if let Some(region) = first {
            self.go_to(region, window, cx);
        }
    }

    /// Go to the other end of a move, in `region`, at a line of `other`. An end at a base
    /// line shows the base pane first, so the end has rows to land on.
    fn go_to_move_end(
        &mut self,
        other: Source,
        region: RegionIx,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(other, Source::Base(_)) && self.panes == PaneSet::LeftRight {
            self.show_panes(PaneSet::LeftBaseRight, cx);
        }
        self.jump(region, window, cx);
    }

    /// Go to `region` as Next and Previous do, with their blink.
    fn jump(&mut self, region: RegionIx, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(region, window, cx);
        self.start_flash(cx);
    }

    fn navigate(
        &mut self,
        step: fn(&MergeDocument, RegionIx, Target) -> Option<RegionIx>,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_edits(window, cx);
        if let Some(region) = step(self.session.document(), self.current_region(cx), target) {
            self.jump(region, window, cx);
        } else if self.page.is_some() {
            // The host goes on to the next file. In a window of its own the chord must not
            // reach the editor, which moves the caret with it.
            cx.propagate();
        }
    }

    /// Open the go-to-line field, empty.
    fn open_go_to_line(&mut self, _: &GoToLine, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to_line.open(window, cx);
        cx.notify();
    }

    fn close_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to_line.close();
        self.result.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Move to the line the field names, or leave the field open when it names none.
    fn confirm_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send_edits(window, cx);
        let Some(line) = self.go_to_line.line(self.session.document().line_count(), cx) else {
            return;
        };
        self.close_go_to_line(window, cx);
        self.open_fold_over_line(line, cx);
        let at = self.session.document().byte_of_line(Line::new(line)).get();
        self.pinned = None;
        self.result.update(cx, |state, cx| {
            let position = state.text().offset_to_position(at);
            state.set_cursor_position(position, window, cx);
        });
        if let Some(row) = scroll::row_of_line(&self.rows, self.session.document(), Line::new(line))
        {
            self.scroll.centre(row);
        }
    }

    /// The result editor, with its overview ruler at the right.
    fn render_result(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let go_to_line = self.go_to_line.is_open().then(|| {
            let close =
                cx.listener(|this, _: &Escape, window, cx| this.close_go_to_line(window, cx));
            let caret = self.result.read(cx).cursor();
            let current = self.session.document().line_of_byte(ByteOffset::new(caret)).get();
            self.go_to_line.render(self.session.document().line_count(), current, close, cx)
        });
        let this = cx.entity().downgrade();
        h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .id(RESULT_ID)
                    .test_support()
                    .key_context(RESULT_CONTEXT)
                    .relative()
                    .flex_1()
                    .h_full()
                    .child(
                        // The element sets the state's read-only flag each frame.
                        Editor::new(&self.result)
                            .aria_label(strings::result_title())
                            .readonly(
                                self.session.is_read_only()
                                    || self.session.saving()
                                    || self.asking_output,
                            )
                            .context_menu(move |menu, _, cx| {
                                let items = this
                                    .upgrade()
                                    .map_or_default(|view| view.read(cx).menu_choices(cx));
                                choice_menu(menu, &items)
                            })
                            .font_family(self.typography.editor_font(cx.theme()))
                            .text_size(self.typography.size)
                            .line_height(gpui_kit::relative(self.typography.spacing))
                            .gutter_style(crate::gutter_style())
                            .bordered(false)
                            .h(gpui_kit::relative(1.)),
                    )
                    .children(self.render_inherited_pills(cx))
                    .children(go_to_line),
            )
            .child(self.render_ruler(cx))
    }

    /// A pill reading `inherited` at the right of the first line of each unresolved inherited
    /// conflict the result shows (spec §5).
    fn render_inherited_pills(&self, cx: &App) -> Vec<AnyElement> {
        let state = self.result.read(cx);
        let Some(line_height) = state.line_height() else {
            return Vec::new();
        };
        let (bounds, scroll, map) =
            (state.input_bounds(), state.scroll_offset().y, state.display_map());
        let doc = self.session.document();
        doc.region_ixs()
            .filter(|&r| self.inherited.contains(r) && *doc.resolution(r) == Resolution::Unresolved)
            .filter_map(|region| {
                let lines = doc.region_lines(region);
                (lines.start < lines.end).then_some((region, lines.start.get()))
            })
            .filter_map(|(region, line)| {
                let top =
                    bounds.top() + scroll + line_height * map.buffer_line_to_display_row(line);
                (top >= bounds.top() && top + line_height <= bounds.bottom())
                    .then_some((region, top))
            })
            .map(|(region, top)| {
                gpui_kit::anchored()
                    .anchor(gpui_kit::Anchor::TopRight)
                    .position(point(bounds.right() - scale::pixels(MOVE_PILL_INSET, cx), top))
                    .child(self.inherited_pill(inherited_pill_id(region), cx))
                    .into_any_element()
            })
            .collect()
    }

    /// The overview ruler beside the result, with the result's vertical scrollbar thumb.
    fn render_ruler(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shown = ruler::Strip {
            marks: Rc::clone(&self.ruler),
            total: merge_view::ruler::total(self.session.document()),
            tints: Rc::default(),
            feed: self.ruler_feed.clone(),
        };
        let (this, result) = (cx.entity().downgrade(), self.result.downgrade());
        ruler::strip(
            RULER_ID,
            shown,
            self.ruler_drag.clone(),
            // The strip's paint closure outlives this borrow of the window.
            self.tones(cx).clone(),
            cx.theme().foreground,
            move |click, window, cx| {
                ignore_closed_view(this.update(cx, |this, cx| this.ruler_click(click, window, cx)));
            },
            move |top, _, cx| {
                ignore_closed_view(result.update(cx, |state, cx| {
                    let offset = state.scroll_offset();
                    state.set_scroll_offset(point(offset.x, px(-top)), cx);
                }));
            },
        )
    }

    /// Go to the region a ruler mark stands for, or scroll the result to the line clicked.
    fn ruler_click(&mut self, click: ruler::Click, window: &mut Window, cx: &mut Context<Self>) {
        self.send_edits(window, cx);
        match click {
            ruler::Click::Region(region) => {
                self.go_to(region, window, cx);
                self.start_flash(cx);
            }
            ruler::Click::Line(line) => self.result.update(cx, |state, cx| {
                if let Some(top) = ruler::line_top(state, line) {
                    state.set_scroll_offset(point(state.scroll_offset().x, -top), cx);
                }
            }),
        }
    }

    /// What the conflict badge can show: the sides a conflict keeps only in a merge of more
    /// than two.
    fn badge(&self) -> Badge {
        if self.session.document().inputs().is_three_way() { Badge::Counts } else { Badge::Sides }
    }

    /// The toolbar the window shows: its controls follow what the session can do.
    fn toolbar(&self, executable: Option<bool>) -> Toolbar {
        match (self.session.is_read_only(), selecting(self.session.document()), executable) {
            (true, _, _) => Toolbar::ReadOnly(self.badge()),
            (false, false, _) => Toolbar::Merge(self.badge()),
            (false, true, None) => Toolbar::Selection,
            (false, true, Some(_)) => Toolbar::Executable,
        }
    }

    /// The toolbar, with labels when `window` is wide enough for them. The pick buttons of
    /// the sources the current region takes show pressed, and the views `ticks` turns on.
    fn render_toolbar(
        &self,
        ticks: crate::ViewTicks,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let tones = self.tones(cx);
        let kind = self.toolbar(ticks.executable);
        let text_size = self.typography.toolbar_size;
        let width = window.viewport_size().width;
        let form =
            BadgeForm::for_width(width, toolbar::full_badge_min_width(kind, text_size, window));
        let text =
            strings::conflict_badge(&self.counts, self.conflict_number, self.conflict_sides, form);
        let badge = text.map(|text| {
            let text = SharedString::from(text);
            div()
                .id(CONFLICT_BADGE_ID)
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .px_2()
                .rounded_md()
                .bg(tones.conflict_badge(self.counts.unresolved == 0))
                .text_size(self.typography.toolbar_size)
                .child(text)
        });
        let (doc, region) = (self.session.document(), self.current_region(cx));
        let picked = |source| match (self.is_whole(), source) {
            (true, Source::Side(side)) => doc.file_kept() == Some(side == RIGHT),
            _ => doc.is_picked(region, source),
        };
        let pressed: Vec<Tool> = PICKS
            .into_iter()
            .filter(|tool| tool.source().is_some_and(picked))
            .chain(toolbar::views_on(ticks))
            .collect();
        // One group at the right end: the badge and the write buttons, a group apart.
        let end = h_flex().ml_auto().gap_4().children(badge).when(kind.writes(), |end| {
            end.child(toolbar::write_buttons(WINDOW_CONTEXT, text_size, cx))
        });
        toolbar::bar(
            strings::toolbar(),
            toolbar::fitting_groups(kind, width, text_size, window),
            WINDOW_CONTEXT,
            cx.theme(),
            Labels::for_width(width, toolbar::label_steps(kind, text_size, window)),
            text_size,
            &pressed,
        )
        .child(end)
    }

    /// The input panes' headings, and the result's.
    /// The panes' headings, each input heading with its search controls from `controls`.
    fn render_headings(
        &self,
        controls: Vec<Option<AnyElement>>,
        cx: &Context<Self>,
    ) -> (impl IntoElement + use<>, impl IntoElement + use<>) {
        let heading = |pane, divided, collapse, h: &Heading, text, controls| {
            let accent = self.tones(cx).mark(h.tone);
            let look = HeadingLook { text_size: self.typography.size, divided, accent };
            pane_heading(look, pane, collapse, h.role.clone(), text, controls, cx)
        };
        let panes = self.headings.iter().zip(controls).enumerate().map(|(pane, (h, controls))| {
            let text = self.heading_text(pane).unwrap_or_else(|| HeadingText::plain(&h.title));
            let collapse = self.collapse_button(pane, h, cx);
            heading(pane, self.panes.divided(pane), collapse, h, text, controls).into_any_element()
        });
        let headings = self.with_strips(panes, |source| self.strip_heading(source, cx));
        let inputs = h_flex().items_stretch().w_full().children(headings);
        let r = &self.result_heading;
        let result =
            h_flex().w_full().child(heading(0, false, None, r, HeadingText::plain(&r.title), None));
        (inputs, result)
    }

    /// Turn the syntax colours off or on (spec §6.4). The inputs parse the first time they
    /// show; the result editor parses the chunks it draws.
    fn toggle_syntax(&mut self, _: &ToggleSyntax, _: &mut Window, cx: &mut Context<Self>) {
        self.colouring.toggle();
        let language = self.colouring.editor_language();
        self.result.update(cx, |state, cx| state.set_highlighter(language, cx));
        if let Some(language) = self.colouring.language()
            && !self.parsing
        {
            self.parsing = true;
            self.syntax = Self::input_syntax(language, self.session.document());
        }
        cx.notify();
    }

    /// Show or hide the base (spec §5). The first base opens in a pane, and the others
    /// that do not fit show as strips (spec §7.4).
    fn toggle_base_pane(
        &mut self,
        _: &ToggleBasePane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inputs = self.session.document().inputs();
        let panes = self.panes.with_base(!self.panes.shows_base(), inputs);
        let open = open_panes(window.viewport_size().width, panes.shown().len(), window.rem_size());
        self.show_panes(panes.with_bases_at_most(open), cx);
    }

    /// Collapse the pane of `source` to a strip, or open it again (spec §5).
    fn toggle_column(&mut self, source: Source, cx: &mut Context<Self>) {
        if let Some(panes) = self.panes.toggled(source) {
            self.show_panes(panes, cx);
        }
    }

    /// `panes`, one element for each top pane in order, with the strip that `strip` gives for
    /// each collapsed input in its place.
    fn with_strips(
        &self,
        panes: impl IntoIterator<Item = AnyElement>,
        strip: impl Fn(Source) -> AnyElement,
    ) -> Vec<AnyElement> {
        let mut panes = panes.into_iter();
        self.panes
            .columns()
            .into_iter()
            .filter_map(|column| match column {
                Column::Pane(_) => panes.next(),
                Column::Strip(source) => Some(strip(source)),
            })
            .collect()
    }

    /// The box of a strip, or of a part of it. A click opens the input again.
    fn strip(&self, id: ElementId, source: Source, cx: &Context<Self>) -> Stateful<Div> {
        let divided = self.panes.columns().first() != Some(&Column::Strip(source));
        div()
            .id(id)
            .flex_none()
            .w(self.strip_width)
            .h_full()
            .overflow_hidden()
            .when(divided, |d| d.border_l(PANE_DIVIDER).border_color(cx.theme().border))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_column(source, cx);
            }))
    }

    /// The heading of the strip of `source`: its number, over the bar in its tone.
    fn strip_heading(&self, source: Source, cx: &Context<Self>) -> AnyElement {
        let label = strings::expand_pane(&self.shown_title(source));
        let accent = self.tones(cx).mark(marks::pane_tone(source));
        let copy = self.copy_of(source);
        let name =
            copy.map_or_else(|| self.strip_label(source).into(), |copy| copy.number.text.clone());
        let number = match copy {
            Some(copy) => id_chip(&copy.number, Named::Revision(IdKind::Change), cx),
            None => div()
                .px(STRIP_NUMBER_PADDING)
                .rounded(CHIP_RADIUS)
                .bg(accent.opacity(CHIP_ALPHA))
                .text_color(chip_text(accent, cx.theme().secondary))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name.clone()),
        };
        let number = number
            .id(strip_number_id(source))
            .test_support()
            .role(Role::Label)
            .aria_label(name)
            .text_size(self.typography.size * CHIP_TEXT_SCALE);
        let theme = cx.theme();
        self.strip(strip_heading_id(source), source, cx)
            .test_support()
            .role(Role::Button)
            .aria_label(label.clone())
            .tooltip(crate::tooltip::build(label))
            .flex()
            .flex_col()
            .bg(pick_list::shade(theme))
            .hover(|d| d.bg(theme.secondary))
            .font_family(theme.font_family.clone())
            .child(h_flex().flex_1().justify_center().py(HEADING_PADDING).child(number))
            .child(div().h(ACCENT_HEIGHT).w_full().bg(accent))
            .into_any_element()
    }

    /// What the strip of `source` shows: the number of a side, or the initial of a base with
    /// its number among the bases that show.
    fn strip_label(&self, source: Source) -> String {
        match source {
            Source::Side(side) => self.session.document().labels().side_number(side).to_string(),
            Source::Base(base) => {
                let number = self.panes.base_number(base).map(|number| number.to_string());
                format!("{}{}", strings::base_initial(), number.unwrap_or_default())
            }
        }
    }

    /// The title that the pane of `source` has while it is open.
    fn shown_title(&self, source: Source) -> SharedString {
        let doc = self.session.document();
        let open = self.panes.opened();
        let at = open.sources().iter().position(|&shown| shown == source);
        at.and_then(|at| headings(doc, open, &self.file_names).into_iter().nth(at))
            .map_or_else(SharedString::default, |heading| heading.title)
    }

    /// The strip of `source` on `display`, a row of `region`: the band and the mark that its
    /// pane has there.
    fn strip_cell(
        &self,
        display: DisplayRow,
        region: RegionIx,
        source: Source,
        cx: &Context<Self>,
    ) -> AnyElement {
        let tones = self.tones(cx);
        let InputLook { tone, mark } = self.look(region, source);
        let band = tone.map(|tone| {
            if self.inherited.contains(region) {
                tones.inherited_band(tone)
            } else {
                tones.band(tone)
            }
        });
        let first = display.sub == 0 && self.rows.first_row(region) == display.row;
        let mark = mark.filter(|_| first).map(|mark| {
            div()
                .id(strip_mark_id(source, display.row))
                .test_support()
                .text_color(tones.mark(mark.tone))
                .child(SharedString::new_static(mark.label))
        });
        self.strip(strip_cell_id(source, display.ix), source, cx)
            .test_support()
            .flex()
            .justify_center()
            .when_some(band, gpui_kit::Styled::bg)
            .children(mark)
            .into_any_element()
    }

    /// The button after the title of the heading `h` of pane `pane`, which collapses it.
    /// None where the pane cannot collapse.
    fn collapse_button(&self, pane: usize, h: &Heading, cx: &Context<Self>) -> Option<AnyElement> {
        let source = *self.panes.sources().get(pane)?;
        self.panes.collapses(source).then(|| {
            let accent = self.tones(cx).mark(h.tone);
            let look = ButtonCustomVariant::new(cx)
                .color(accent)
                .foreground(accent)
                .hover(accent.opacity(COLLAPSE_HOVER_ALPHA))
                .active(accent.opacity(COLLAPSE_ACTIVE_ALPHA));
            let label = strings::collapse_pane(&h.title);
            let button = Button::new(collapse_id(source))
                .custom(look)
                .with_size(scale::pixels(input_find::HEADING_BUTTON, cx))
                .icon(COLLAPSE_ICON)
                .accessibility_label(label.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.toggle_column(source, cx);
                }));
            crate::tooltip::wrap(collapse_id(source), button, crate::tooltip::build(label))
                .flex_none()
                .into_any_element()
        })
    }

    /// Lay the top panes out as `panes`.
    fn show_panes(&mut self, panes: PaneSet, cx: &mut Context<Self>) {
        let rows = match RowMap::new(self.session.document(), panes) {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(%error, "cannot show these panes");
                return;
            }
        };
        self.panes = panes;
        self.input_select.keep_shown(&panes.sources());
        self.input_find.show(&panes.sources());
        self.rows = rows;
        self.move_ends = moves::move_ends(self.session.document(), &self.rows);
        self.scroll.rows_changed(self.rows.row_count());
        self.highlights = Highlights::new(panes);
        self.headings = headings(self.session.document(), panes, &self.file_names);
        self.show_folds(cx);
        self.search_inputs_again(cx);
        cx.notify();
    }

    /// The part each top pane draws of its line of a row, `cells`, in a window `width` wide.
    fn row_parts(&self, cells: &[Option<usize>], width: Pixels) -> Vec<Option<Part>> {
        let inputs = self.session.document().inputs();
        cells
            .iter()
            .zip(self.panes.sources())
            .map(|(line, source)| {
                let line = (*line)?;
                let text = inputs.text(source).line(line);
                Some(if self.scroll.wrap().wraps() {
                    Part::whole(text)
                } else {
                    self.scroll.sideways().part(source, line, text, width)
                })
            })
            .collect()
    }

    /// The search matches each top pane shows in the part it draws, of `parts`, of its line of
    /// a row, `cells`.
    fn row_matches(
        &self,
        cells: &[Option<usize>],
        parts: &[Option<Part>],
    ) -> Vec<Vec<(Range<usize>, Matched)>> {
        let sources = self.panes.sources();
        let inputs = self.session.document().inputs();
        cells
            .iter()
            .zip(parts)
            .zip(sources)
            .enumerate()
            .map(|(pane, ((line, part), source))| {
                line.zip(part.as_ref()).map_or_else(Vec::new, |(line, part)| {
                    let bytes = line_bytes(inputs.text(source), line);
                    self.input_find.in_line(pane, bytes, &part.bytes).collect()
                })
            })
            .collect()
    }

    /// How each of `panes` top panes' cells paint, before a cell's own change mark.
    fn cell_paints(&self, panes: usize, cx: &App) -> Vec<CellPaint> {
        (0..panes)
            .map(|pane| CellPaint {
                fills: self.match_fills(pane, cx),
                selected: cx.theme().selection,
                unusual: UnusualPaint::of(cx),
                drawing: self.drawing(),
            })
            .collect()
    }

    /// The inputs' aligned rows. The list cannot take a role, so a table around it holds them.
    fn render_rows(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        v_flex()
            .id(INPUT_LINES_ID)
            .test_support()
            .role(Role::Table)
            .aria_label(strings::input_lines())
            .aria_row_count(self.rows.row_count())
            .aria_column_count(self.headings.len())
            .flex_1()
            .min_h_0()
            .relative()
            .track_focus(self.input_select.focus())
            .key_context(INPUT_PANES_CONTEXT)
            .on_action(cx.listener(Self::copy_input))
            .on_action(cx.listener(Self::select_all_input))
            .on_scroll(cx.listener(Self::wheel_sideways))
            .font_family(self.typography.editor_font(cx.theme()))
            .child({
                // One item per display row: an aligned row takes several while it wraps.
                let mut list = uniform_list(
                    ROWS_ID,
                    self.scroll.heights().rows(),
                    cx.processor(|this, range: Range<usize>, window, cx| {
                        this.want_syntax(range.clone());
                        let numbers = this.number_width(window, cx);
                        // No pane is wider than its window.
                        let width = window.viewport_size().width;
                        // The first text row on screen measures the panes' text widths.
                        let mut probe = true;
                        let shown = range
                            .filter_map(|ix| {
                                let (row, sub) = this.scroll.heights().at(ix)?;
                                let folded = merge_fold::fold_at_row(&this.collapse.folds, row);
                                if let Some(fold) = folded.cloned() {
                                    return Some(
                                        this.render_fold_row(&fold, cx).into_any_element(),
                                    );
                                }
                                let display = DisplayRow { ix, row: RowIx::new(row), sub };
                                let probed = std::mem::take(&mut probe);
                                Some(
                                    this.render_row(display, probed, (numbers, width), cx)
                                        .into_any_element(),
                                )
                            })
                            .collect::<Vec<_>>();
                        this.start_parses(cx);
                        shown
                    }),
                )
                .track_scroll(self.scroll.list())
                .flex_1();
                // A sideways wheel scrolls the text, not the list.
                list.style().restrict_scroll_to_axis = Some(true);
                list
            })
            .child(Scrollbar::vertical(self.scroll.list()).mode(self.scrollbar_mode))
            .when(self.input_select.dragging(), |d| d.child(Self::drag_listener(cx)))
    }

    /// While a selection drag holds the button: the pointer's moves and its release anywhere
    /// in the window, so a drag past the panes' edge scrolls them (spec §5).
    fn drag_listener(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let moved = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        ignore_closed_view(moved.update(cx, |this, cx| {
                            this.drag_past_edge(bounds, event, window, cx);
                        }));
                    }
                });
                let released = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        ignore_closed_view(released.update(cx, |this, cx| {
                            this.input_select.release();
                            cx.notify();
                        }));
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// A drag's move anywhere: past the panes' edge, start the steps that scroll them.
    fn drag_past_edge(
        &mut self,
        panes: gpui_kit::Bounds<Pixels>,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.input_select.release();
            cx.notify();
            return;
        }
        let most = self.typography.line_height() * AUTOSCROLL_MAX_ROWS;
        let step =
            input_select::autoscroll_step(event.position.y, panes.top(), panes.bottom(), most);
        self.input_select.set_edge(step);
        if self.input_select.edge().is_some() && self.autoscroll.is_none() {
            self.autoscroll = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(AUTOSCROLL_TICK).await;
                    match this.update(cx, Self::autoscroll_step) {
                        Ok(true) => {}
                        Ok(false) | Err(_) => break,
                    }
                }
                ignore_closed_view(this.update(cx, |this, _| this.autoscroll = None));
            }));
        }
    }

    /// One autoscroll step: scroll the panes toward the pointer and move the selection's end
    /// to the row at that edge. Whether the steps go on.
    fn autoscroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(step) = self.input_select.edge() else {
            return false;
        };
        let row_h = self.typography.line_height();
        let view = self.scroll.view_height();
        #[expect(clippy::cast_precision_loss, reason = "row counts stay far below 2^24")]
        let rows = row_h * self.scroll.heights().rows() as f32;
        let top = (self.scroll.top() + step).max(Pixels::ZERO).min((rows - view).max(Pixels::ZERO));
        self.scroll.set_top(f32::from(top));
        let down = step > Pixels::ZERO;
        let row = if down { self.bottom_row(top, view, row_h) } else { self.scroll.top_row(row_h) };
        let inputs = input_select::Inputs {
            doc: self.session.document(),
            rows: &self.rows,
            drawing: self.drawing(),
        };
        self.input_select.drag_to_row(inputs, row, down);
        cx.notify();
        true
    }

    /// The last aligned row whose display rows reach into a view `view` high from `top`.
    fn bottom_row(&self, top: Pixels, view: Pixels, row_h: Pixels) -> RowIx {
        let heights = self.scroll.heights();
        let last = heights.rows().saturating_sub(1);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a non-negative whole number of rows"
        )]
        let display = (((top + view) / row_h).ceil() as usize).saturating_sub(1).min(last);
        RowIx::new(heights.at(display).map_or(0, |(row, _)| row))
    }

    /// Display rows `display` show; the lines of their aligned rows parse their chunks while
    /// the colours are on. A fold row shows no lines.
    fn want_syntax(&mut self, display: Range<usize>) {
        if self.colouring.language().is_none() {
            return;
        }
        let heights = self.scroll.heights();
        let rows: Vec<usize> = display
            .filter_map(|ix| heights.at(ix))
            .filter(|&(row, sub)| {
                sub == 0 && merge_fold::fold_at_row(&self.collapse.folds, row).is_none()
            })
            .map(|(row, _)| row)
            .collect();
        for index in rows {
            let cells = self.rows.row(self.session.document(), RowIx::new(index)).cells;
            for (source, line) in self.panes.sources().into_iter().zip(cells) {
                if let Some(line) = line {
                    self.syntax.want(source, line);
                }
            }
        }
    }

    /// Which edges of the current region's frame display row `display` of `region` draws:
    /// the sides on every row, the top on the region's first, the bottom on its last.
    fn frame_edges(&self, display: DisplayRow, region: RegionIx) -> FrameEdges {
        let doc = self.session.document();
        let next = self.scroll.heights().at(display.ix + 1);
        FrameEdges {
            top: display.sub == 0 && self.rows.first_row(region) == display.row,
            bottom: next
                .is_none_or(|(row, _)| self.rows.row(doc, RowIx::new(row)).region != region),
        }
    }

    /// Display row `display`: an aligned row, or one of the rows it wraps to. The first row on
    /// screen, `probed`, measures each pane's text width. The line numbers take `numbers`, and
    /// the window is `width` wide.
    #[expect(
        clippy::too_many_lines,
        reason = "one cell per pane from many borrowed parts; the highlight cache's borrow \
                  keeps them in one function"
    )]
    fn render_row(
        &mut self,
        display: DisplayRow,
        probed: bool,
        (numbers, width): (Pixels, Pixels),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let DisplayRow { ix, row: index, sub } = display;
        let head = sub == 0;
        let row = self.rows.row(self.session.document(), index);
        let region = row.region;
        let current = self.is_highlighted(region) && self.bar_shown();
        let frame = (self.is_highlighted(region) && self.frame_shown())
            .then(|| self.frame_edges(display, region));
        let first = self.rows.first_row(region) == index;
        let pickable =
            head && first && self.session.document().region(region).kind != Kind::Unchanged;
        let read_only = self.session.is_read_only();
        // Before the spans, which borrow the highlight cache.
        let looks = self.looks(region);
        let mut origins = self.row_origins(&row.cells);
        let last = self.scroll.heights().at(ix + 1).is_none_or(|(next, _)| next != index.get());
        let stems = if origins.is_some() { self.row_stems(&row, last) } else { Vec::new() };
        let mut pills = self.row_pills(index, head, row.cells.len(), cx).into_iter();
        let mut parts = self.row_parts(&row.cells, width);
        let matches = self.row_matches(&row.cells, &parts);
        let paints = self.cell_paints(row.cells.len(), cx);
        let spans = self.highlights.row(self.session.document(), &self.rows, index);
        let theme = cx.theme();
        let tones = self.palette.tones(theme.is_dark());
        let strip = tones.current();
        let kind = self.session.document().region(region).kind;
        let inherited = self.inherited.contains(region);
        let conflict_tone = if inherited { Tone::Inherited } else { Tone::Conflict };
        let (filler, muted, border) = (theme.muted, theme.muted_foreground, theme.border);
        let background = theme.background;
        let doc = self.session.document();
        let inputs = doc.inputs();
        let selection =
            if head && kind != Kind::Unchanged { doc.line_selection(region) } else { Vec::new() };
        // The theme is borrowed from `cx`, which the pick targets take mutably.
        let highlight_theme = Arc::clone(&theme.highlight_theme);
        let frame_colour = tones.lookalike();
        let (origin_size, row_height) =
            (self.origin_column.size(self.typography.size, cx), self.typography.line_height());
        let lookalikes = self.lookalikes;
        let colouring = self.colouring;
        let sideways = self.scroll.sideways();
        let cells = self
            .panes
            .sources()
            .into_iter()
            .zip(looks)
            .zip(&row.cells)
            .zip(spans)
            .enumerate()
            .map(|(pane, (((source, look), line), spans))| {
                let part = parts[pane].take();
                let cell =
                    line.zip(part.as_ref()).map(|(n, part)| (n, inputs.text(source).line(n), part));
                let left = sideways.part_left(part.as_ref().map_or(0, |part| part.column));
                let deleted = rows::deleted_lines(self.session.document().region(region), source);
                let moved = self
                    .move_ends
                    .iter()
                    .any(|e| e.pane == pane && e.rows.contains(&index) && e.tinted());
                let InputLook { tone, mark } = look;
                // The strip runs down every row of a marked region; the label shows on its first.
                let input_mark =
                    mark.map(|mark| (pickable.then_some(mark.label), tones.mark(mark.tone)));
                let band =
                    moved.then(|| tones.band(MOVE_TONE)).or_else(|| {
                        tone.map(|tone| {
                            if inherited { tones.inherited_band(tone) } else { tones.band(tone) }
                        })
                    });
                let pill = pills.next().flatten();
                let changed = changed_colour(tones, tone);
                let syntax = cell.map_or_else(Vec::new, |(n, _, part)| {
                    colouring.line(&self.syntax, source, n, &part.bytes, &highlight_theme)
                });
                let title = &self.headings[pane].title;
                let target = pickable.then(|| {
                    let label = pick_label(self.session.document(), &self.inherited, title, region);
                    let target = PickTarget {
                        state: PickState::of(self.session.document(), region, source),
                        shown: tones.mark(conflict_tone),
                        pane,
                        row: index,
                        region,
                        source,
                        active: !read_only,
                    };
                    pick_target(target, label, cx)
                });
                let line_pick = line
                    .filter(|_| head && !read_only)
                    .and_then(|n| Some((n, line_pick::line_target(doc, source, n)?)))
                    .map(|(n, target)| {
                        let picked = line_pick::is_picked(&selection, source, target.lines.start);
                        let label = strings::line_pick_label(title, n + 1);
                        LinePick {
                            id: line_pick_id(pane, index),
                            picked: picked.then(|| {
                                text_on_row(tones.mark(marks::pane_tone(source)), band, background)
                            }),
                            label,
                            on_press: line_press(target, cx),
                        }
                    });
                let deleted_colour = deleted
                    .filter(|_| head)
                    .map(|_| text_on_row(tones.deleted(), band, background));
                let note = deleted.filter(|_| head && first).map(strings::deleted_label);
                let origin = origins.as_mut().map(|o| o.next().flatten());
                let text = cell.and_then(|(n, text, part)| {
                    let selected = self.input_select.in_line(doc, source, n);
                    let overlays = Overlays {
                        matched: &matches[pane],
                        selected,
                        lookalikes: part_lookalikes(lookalikes, text, part),
                    };
                    let (text, highlights, frames) = line_highlights(
                        text,
                        part,
                        spans,
                        &syntax,
                        overlays,
                        changed,
                        &paints[pane],
                    );
                    let segment = self.scroll.row_wrap().segment(index.get(), pane, sub, &text)?;
                    let frames = segment_frames(frames, &segment);
                    Some((segment.start, segment_text(text, highlights, segment), frames))
                });
                let segment_start = text.as_ref().map_or(0, |(start, _, _)| *start);
                let (text, frames) =
                    text.map_or((None, None), |(_, (text, highlights), frames)| {
                        let styled = StyledText::new(text.clone()).with_highlights(highlights);
                        let layout = styled.layout().clone();
                        let text = if frames.is_empty() {
                            styled.into_any_element()
                        } else {
                            let id = lookalike_text_id(pane, index, sub);
                            lookalike_frames::with_tooltips(id, text, styled, frames.clone())
                                .into_any_element()
                        };
                        let frames = (!frames.is_empty()).then(|| {
                            div()
                                .id(lookalike_frames_id(pane, index, sub))
                                .test_support()
                                .absolute()
                                .size_full()
                                .child(lookalike_frames::text_frames(
                                    layout.clone(),
                                    frames,
                                    frame_colour,
                                ))
                        });
                        (Some((text, layout)), frames)
                    });
                let hit = CellHit {
                    source,
                    row: index,
                    segment_start,
                    part: part.clone(),
                    layout: text.as_ref().map(|(_, layout)| layout.clone()),
                };
                let moved = hit.clone();
                let (cell_id, text_id) = display.ids(pane);
                div()
                    .id(cell_id)
                    .test_support()
                    .when(head, |d| {
                        let label = strings::cell_label(
                            title,
                            cell.map(|(n, text, part)| {
                                (n, named_text(text, part).trim_end_matches(['\n', '\r']))
                            }),
                            deleted,
                        );
                        d.role(Role::Cell).aria_column_index(pane).aria_label(label)
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.go_to(region, window, cx);
                        // Moving the caret focuses the result; the press focused the panes.
                        window.focus(this.input_select.focus(), cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.press_input(&hit, event, window, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                        this.drag_input(&moved, event, cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, _| this.input_select.release()),
                    )
                    .flex_1()
                    .h_full()
                    .flex()
                    .overflow_hidden()
                    .when(self.panes.divided(pane), |d| {
                        d.border_l(PANE_DIVIDER).border_color(border)
                    })
                    .when_some(band, gpui_kit::Styled::bg)
                    .when(cell.is_none() && deleted.is_none(), |d| d.bg(filler))
                    .relative()
                    .child(pick_slot(
                        target,
                        edge_bar_id(pane, index, sub),
                        current.then_some(strip),
                    ))
                    .child(line_number_cell(
                        numbers,
                        line.filter(|_| head),
                        deleted_colour,
                        muted,
                        line_pick,
                    ))
                    .when_some(origin, |d, origin| {
                        let origin = origin.filter(|_| head);
                        let stem = stems.get(pane).copied().flatten();
                        d.child(origin_column_cell(
                            pane,
                            display,
                            origin,
                            stem,
                            origin_size,
                            row_height,
                            cx,
                        ))
                    })
                    .child(input_mark_cell(input_mark_id(pane, index), input_mark))
                    .child(cell_text(
                        text_id,
                        text.map(|(text, _)| text),
                        frames,
                        deleted_colour.zip(note).map(|(colour, note)| deletion_note(colour, note)),
                        left,
                        probed.then(|| self.scroll.sideways().probe(pane)),
                        frame
                            .map(|edges| cell_frame(cell_frame_id(pane, index, sub), edges, strip)),
                    ))
                    .children(pill)
            })
            .map(IntoElement::into_any_element)
            .collect::<Vec<_>>();
        let cells = self.with_strips(cells, |source| self.strip_cell(display, region, source, cx));
        h_flex()
            .id(ix)
            .when(head, |d| d.role(Role::Row).aria_row_index(index.get()))
            .h(self.typography.line_height())
            .w_full()
            .children(cells)
    }
}

impl MergeWindow {
    /// Each of `panes` panes' pills on `row`, when it is a display row's first: one for each
    /// move end starting there, in [`moves::move_ends`]' order, then in a side's pane the
    /// inherited pill on the first row of an unresolved inherited conflict, in a run against
    /// the pane's right edge.
    fn row_pills(
        &self,
        row: RowIx,
        head: bool,
        panes: usize,
        cx: &mut Context<Self>,
    ) -> Vec<Option<AnyElement>> {
        let doc = self.session.document();
        let region = self.rows.row(doc, row).region;
        let inherited = head
            && self.rows.first_row(region) == row
            && self.inherited.contains(region)
            && *doc.resolution(region) == Resolution::Unresolved;
        let sources = self.panes.sources();
        (0..panes)
            .map(|pane| {
                let side = matches!(sources.get(pane), Some(Source::Side(_)));
                let inherited_pill = (inherited && side)
                    .then(|| self.inherited_pill(inherited_pane_pill_id(pane, region), cx));
                let pills: Vec<AnyElement> = self
                    .move_ends
                    .iter()
                    .filter(|e| head && e.pane == pane && e.rows.start == row)
                    .map(|end| self.move_pill(end, row, cx))
                    .chain(inherited_pill)
                    .collect();
                if pills.is_empty() {
                    return None;
                }
                Some(
                    div()
                        .absolute()
                        .top_0()
                        .right(MOVE_PILL_INSET)
                        .flex()
                        .gap(MOVE_PILL_GAP)
                        .children(pills)
                        .into_any_element(),
                )
            })
            .collect()
    }

    /// The pill reading `inherited` over an inherited conflict, one line tall (spec §5).
    fn inherited_pill(&self, id: ElementId, cx: &App) -> AnyElement {
        let tones = self.tones(cx);
        let colours =
            [tones.mark(Tone::Inherited).opacity(INHERITED_PILL_FILL), cx.theme().background];
        label_pill(
            id,
            strings::inherited_pill(),
            self.typography.line_height(),
            self.typography.size * CHIP_TEXT_SCALE,
            colours,
        )
        .into_any_element()
    }

    /// The pill on `row`, the first of move end `end`: an arrow toward the other end and the
    /// line it starts on. A press goes there and selects nothing in the pane.
    fn move_pill(&self, end: &MoveEnd, row: RowIx, cx: &mut Context<Self>) -> AnyElement {
        let up = end.other_is_above();
        let (other, to) = (end.other, end.other_region);
        let pill = move_pill(
            move_pill_id(end.pane, row, end.other),
            strings::merge_move_pill(end.other, end.other_line, up),
            strings::merge_move_pill_label(end.other, end.other_line),
            self.typography.line_height(),
            self.typography.size * CHIP_TEXT_SCALE,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.go_to_move_end(other, to, window, cx);
        }));
        pill.into_any_element()
    }

    /// The width of the top panes' line number column: the digits of the longest input's
    /// last line in the panes' font ([`number_column_width`]). Every input counts, the
    /// hidden base included, so every pane takes one width and a pane's toggle moves no text.
    fn number_width(&self, window: &Window, cx: &App) -> Pixels {
        let inputs = self.session.document().inputs();
        let longest =
            inputs.sides().iter().chain(inputs.bases()).map(Text::line_count).max().unwrap_or(0);
        let font = gpui_kit::font(self.typography.editor_font(cx.theme()));
        let advance = |digit: char, weight| {
            let text = SharedString::from(digit.to_string());
            let run = gpui_kit::TextRun {
                len: text.len(),
                font: gpui_kit::Font { weight, ..font.clone() },
                color: cx.theme().muted_foreground,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(text, self.typography.size, &[run], None).width
        };
        number_column_width(rows::number_digits(longest), advance)
    }

    /// The row that stands in for `fold`'s hidden rows in every top pane: the count of
    /// lines it hides. A click opens the region in every pane (spec §5).
    fn render_fold_row(
        &self,
        fold: &MergeFold,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (filler, muted, border) = (theme.muted, theme.muted_foreground, theme.border);
        let label: SharedString = strings::unchanged_lines(fold.len()).into();
        let row = RowIx::new(fold.rows.start);
        let opened = fold.clone();
        let panes = (0..self.headings.len()).map(|pane| {
            div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .pl(FOLD_ROW_INDENT)
                .overflow_hidden()
                .when(self.panes.divided(pane), |d| d.border_l(PANE_DIVIDER).border_color(border))
                .text_color(muted)
                .whitespace_nowrap()
                .child(label.clone())
                .into_any_element()
        });
        let cells = self.with_strips(panes, |source| {
            self.strip(strip_fold_id(source, row), source, cx).into_any_element()
        });
        h_flex()
            .id(fold_row_id(row))
            .test_support()
            .role(Role::Row)
            .aria_row_index(row.get())
            .aria_label(label.clone())
            .h(self.typography.line_height())
            .w_full()
            .bg(filler)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_fold(&opened, cx)))
            .children(cells)
    }
}

/// One of the list's display rows: display row `sub` of aligned row `row`.
#[derive(Clone, Copy)]
struct DisplayRow {
    /// Its place in the list.
    ix: usize,
    row: RowIx,
    sub: usize,
}

impl DisplayRow {
    /// The ids of `pane`'s cell and of its text on this display row.
    fn ids(self, pane: usize) -> (ElementId, ElementId) {
        let Self { row, sub, .. } = self;
        if sub == 0 {
            (cell_id(pane, row), cell_text_id(pane, row))
        } else {
            (cell_part_id(pane, row, sub), cell_text_part_id(pane, row, sub))
        }
    }
}

/// The display rows of each of the result's rows, as its editor lays them out under `wrap`.
/// Each fold's lines take one display row together: its spacer row.
fn result_heights(
    result: ResultRows,
    wrap: Wrap,
    state: &EditorState,
    folds: &[MergeFold],
) -> Heights {
    let heights = match wrap {
        Wrap::On => result.heights(|line| {
            state.display_map().buffer_line_to_display_row_range(line).map_or(0, |rows| rows.len())
        }),
        Wrap::Off | Wrap::TooLong => Heights::Uniform(result.count()),
    };
    let items: Vec<_> =
        folds.iter().map(|fold| result.rows_of_lines(fold.region, &fold.result)).collect();
    heights.fold(&items)
}

/// A press on a line number that picks its line.
type LinePress = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A line number that picks its line (spec §4.4): in a region that differs, a toggle drawn in
/// its pane's tone while its line is picked.
struct LinePick {
    id: ElementId,
    /// The number's colour while its line is picked.
    picked: Option<gpui_kit::Hsla>,
    label: String,
    on_press: LinePress,
}

/// What a press on `target`'s line number does: pick the line, or with shift the run from
/// the line last pressed.
fn line_press(target: LineTarget, cx: &mut Context<MergeWindow>) -> LinePress {
    Box::new(cx.listener(move |this, event: &ClickEvent, window, cx| {
        this.pick_line(target.clone(), event.modifiers().shift, window, cx);
    }))
}

/// The width of a column of `digits`-digit line numbers, given each digit's `advance` in a
/// weight: `digits` times the widest digit in the regular weight or [`PICKED_WEIGHT`], so
/// any number fits whether picked or not, in a proportional font too. Whole pixels.
fn number_column_width(digits: usize, advance: impl Fn(char, FontWeight) -> Pixels) -> Pixels {
    let widest = ('0'..='9')
        .flat_map(|digit| [FontWeight::NORMAL, PICKED_WEIGHT].map(|weight| advance(digit, weight)))
        .fold(Pixels::ZERO, Pixels::max);
    #[expect(clippy::cast_precision_loss, reason = "a line number has at most 20 digits")]
    let digits = digits as f32;
    (widest * digits).ceil()
}

/// A top pane's line number slot, `width` wide: the line's number, [`DELETED_ROW_MARK`] in
/// `deleted`'s colour on a filler row of a side that deleted base lines, or nothing on another
/// filler row, right-aligned. With `pick`, the number is a toggle that picks its line.
fn line_number_cell(
    width: Pixels,
    line: Option<usize>,
    deleted: Option<gpui_kit::Hsla>,
    muted: gpui_kit::Hsla,
    pick: Option<LinePick>,
) -> AnyElement {
    let cell = div()
        .w(width)
        .flex_none()
        .flex()
        .justify_end()
        .text_color(muted)
        .when_some(line, |d, n| d.child(SharedString::from((n + 1).to_string())))
        .when_some(deleted, |d, colour| d.text_color(colour).child(DELETED_ROW_MARK));
    let Some(LinePick { id, picked, label, on_press }) = pick else {
        return cell.into_any_element();
    };
    cell.id(id)
        .test_support()
        .role(Role::Button)
        .aria_toggled(if picked.is_some() { Toggled::True } else { Toggled::False })
        .aria_label(label)
        .cursor_pointer()
        .when_some(picked, |d, colour| d.text_color(colour).font_weight(PICKED_WEIGHT))
        // A press here picks a line; it starts no selection in the cell's text.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            on_press(event, window, cx);
        })
        .into_any_element()
}

/// A top pane's conflict mark slot, laid out as the result's gutter mark: the mark's letter
/// centred in its colour, then a strip in that colour, then [`LINE_NUMBER_GAP`] before the
/// text. Without a letter, on the rows after the first of a region, the strip alone.
fn input_mark_cell(
    id: ElementId,
    mark: Option<(Option<&'static str>, gpui_kit::Hsla)>,
) -> impl IntoElement {
    let colour = mark.map(|(_, colour)| colour);
    let label = mark.and_then(|(label, _)| label);
    h_flex()
        .h_full()
        .flex_none()
        .pr(LINE_NUMBER_GAP)
        .child(
            div()
                .w(INPUT_MARK_WIDTH)
                .flex()
                .justify_center()
                .when_some(colour, gpui_kit::Styled::text_color)
                .children(label.map(|label| {
                    div().id(id).test_support().child(SharedString::new_static(label))
                })),
        )
        .child(div().w(INPUT_MARK_STRIP_WIDTH).h_full().when_some(colour, gpui_kit::Styled::bg))
}

/// The note on the first filler row of a side that deleted base lines.
fn deletion_note(colour: gpui_kit::Hsla, note: String) -> impl IntoElement {
    div().whitespace_nowrap().italic().text_color(colour).child(note)
}

/// `pane`'s origin column on `display`: the chip of `origin` on the first line of a run, and
/// the line `stem` of the run. The rows a line wraps to have no `origin`.
fn origin_column_cell(
    pane: usize,
    display: DisplayRow,
    origin: Option<RowOrigin>,
    stem: Option<Stem>,
    size: ColumnSize,
    row_height: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let DisplayRow { row, sub, .. } = display;
    let column = div().w(size.width).h(row_height).flex_none().overflow_hidden();
    let (label, origin) = origin.map_or((None, None), |RowOrigin { label, slot, origin }| {
        let chip = label.map(|id| origin_chip(origin_chip_id(pane, row), &id, slot, cx));
        (chip, Some(origin))
    });
    let run = stem
        .map(|stem| origin_run(label, origin_line_id(pane, row, sub), stem, size, row_height, cx));
    match origin {
        Some(origin) => column
            .id(origin_id(pane, row))
            .children(run)
            .tooltip(origin.hover_card())
            .into_any_element(),
        None => column.children(run).into_any_element(),
    }
}

/// Whether a pick target's source is in its region's pick.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PickState {
    On,
    Off,
    /// An unresolved conflict shows the source in the result, undecided.
    Shown,
    /// The lines kept of a selection's change are neither side's whole.
    Part,
}

/// What a pick target stands for.
#[derive(Clone, Copy)]
struct PickTarget {
    state: PickState,
    /// The target's colour while an unresolved conflict shows its source.
    shown: Hsla,
    pane: usize,
    row: RowIx,
    region: RegionIx,
    source: Source,
    /// A click picks; false in a read-only merge, where the target only shows the pick.
    active: bool,
}

/// The fixed-width slot at a pane's left edge: a gap, a strip `bar` coloured on the
/// highlighted region's rows, then the pick target, if any.
fn pick_slot(
    target: Option<impl IntoElement>,
    bar: ElementId,
    strip: Option<gpui_kit::Hsla>,
) -> impl IntoElement {
    h_flex()
        .w(BAR_INSET + PICK_INSET + PICK_WIDTH)
        .pl(BAR_INSET)
        .h_full()
        .flex_none()
        .child(
            div()
                .id(bar)
                .test_support()
                .w(PICK_INSET)
                .h_full()
                .when_some(strip, gpui_kit::Styled::bg),
        )
        .children(target)
}

/// The edges of the current region's frame one display row draws.
#[derive(Clone, Copy)]
struct FrameEdges {
    top: bool,
    bottom: bool,
}

/// The part of the current region's frame over one cell's text, as the result's frame goes
/// round its lines' text: [`blink::BORDER`] wide in `colour`.
fn cell_frame(id: ElementId, edges: FrameEdges, colour: Hsla) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .absolute()
        .inset_0()
        .border_color(colour)
        .border_l(blink::BORDER)
        .border_r(blink::BORDER)
        .when(edges.top, |d| d.border_t(blink::BORDER))
        .when(edges.bottom, |d| d.border_b(blink::BORDER))
}

/// Give the result editor the scrollbars `setting` asks for, fed by the ruler: their mode
/// and the feed the ruler's marks go through.
fn install_scrollbars(
    result: &Entity<EditorState>,
    setting: Scrollbars,
    cx: &mut App,
) -> (ScrollbarMode, scrollbars::Feed) {
    let (mode, feed) = (scrollbars::mode(setting), scrollbars::Feed::default());
    result.update(cx, |state, _| scrollbars::install(state, mode, Some(feed.clone())));
    (mode, feed)
}

/// The accessible label of the pick target for `region` in the pane titled `title`.
fn pick_label(doc: &MergeDocument, inherited: &Inherited, title: &str, region: RegionIx) -> String {
    let note = match *doc.resolution(region) {
        Resolution::Unresolved if inherited.contains(region) => strings::PickNote::Inherited,
        Resolution::Unresolved => strings::PickNote::Unresolved,
        _ if doc.is_kept_in_part(region) => strings::PickNote::Part,
        _ => strings::PickNote::None,
    };
    strings::pick_label(title, region, doc.regions().len(), note)
}

/// The pick target on a region's first row: filled, and toggled on, when its source is in
/// the pick; half filled, and toggled off, when an unresolved conflict shows it, in the
/// conflict tone, or when a selection keeps part of the change.
fn pick_target(
    target: PickTarget,
    label: String,
    cx: &mut Context<MergeWindow>,
) -> impl IntoElement + use<> {
    let PickTarget { state, shown, pane, row, region, source, active } = target;
    div()
        .id(pick_id(pane, row))
        .test_support()
        .role(Role::Button)
        .aria_toggled(match state {
            PickState::On => Toggled::True,
            PickState::Off | PickState::Shown | PickState::Part => Toggled::False,
        })
        .aria_label(label)
        .w(PICK_WIDTH)
        .pl(PICK_GLYPH_GAP)
        .flex_none()
        .when(state == PickState::Shown, |d| d.text_color(shown))
        .child(div().id(pick_glyph_id(pane, row)).test_support().child(match state {
            PickState::On => KEPT_WHOLE,
            PickState::Off => NOT_KEPT,
            PickState::Shown | PickState::Part => KEPT_IN_PART,
        }))
        .when(active, |d| {
            d.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.pick(region, Some(source), window, cx);
            }))
        })
}

/// How a cell paints its marks and matches, and how it draws its line.
struct CellPaint {
    fills: MatchFills,
    /// The background of the selected characters.
    selected: Hsla,
    unusual: UnusualPaint,
    drawing: Drawing,
}

/// How an unusual character paints (spec §5): an invisible one's code point in `text` on
/// `fill`, an odd space on `fill`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UnusualPaint {
    pub fill: Hsla,
    pub text: Hsla,
}

impl UnusualPaint {
    /// The editors' colours, so every pane marks alike.
    pub(crate) fn of(cx: &App) -> Self {
        let (fill, text) = gpui_kit::base::input::char_mark_colours(cx);
        Self { fill, text }
    }
}

/// How the editors draw an unusual character (spec §5): an invisible one as a badge showing
/// its code point, an odd space on a grey background.
pub(crate) fn char_mark(c: char) -> Option<CharMark> {
    Some(match merge_core::unusual::classify(c)? {
        Unusual::Invisible => CharMark::Badge,
        Unusual::Space => CharMark::Shade,
    })
}

/// The editors' search paints the other matches in the selection colour at this saturation.
const OTHER_MATCH_SATURATION: f32 = 0.1;

/// The backgrounds of search matches in the top panes, as the editors' search paints them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MatchFills {
    other: Hsla,
    current: Hsla,
}

impl MatchFills {
    fn of(selection: Hsla) -> Self {
        Self { other: Hsla { s: OTHER_MATCH_SATURATION, ..selection }, current: selection }
    }
}

/// A line without its terminator, in its syntax colours, with the characters that differ
/// marked over them and the search matches over both.
/// A top pane's text on one row, `id`: clipped, and scrolled `left` to the right, or the
/// deletion note on a filler row, which stays put. `probe` measures its width, which every
/// row shares: the panes wrap at it.
fn cell_text(
    id: ElementId,
    line: Option<AnyElement>,
    lookalikes: Option<impl IntoElement>,
    note: Option<impl IntoElement>,
    left: Pixels,
    probe: Option<impl IntoElement>,
    frame: Option<impl IntoElement>,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .cursor_text()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .when_some(line, |d, line| {
            d.child(
                div().relative().left(-left).whitespace_nowrap().child(line).children(lookalikes),
            )
        })
        .children(note)
        .children(probe)
        .children(frame)
}

/// The part `segment` of a cell's `text`, with the parts of `highlights` that fall in it, in
/// the part's own bytes. The whole text when the part covers it.
fn segment_text(
    text: SharedString,
    highlights: CellHighlights,
    segment: Range<usize>,
) -> (SharedString, CellHighlights) {
    if segment == (0..text.len()) {
        return (text, highlights);
    }
    let clipped = highlights
        .into_iter()
        .filter_map(|(range, style)| {
            let start = range.start.max(segment.start);
            let end = range.end.min(segment.end);
            (start < end).then(|| (start - segment.start..end - segment.start, style))
        })
        .collect();
    (SharedString::from(text[segment].to_owned()), clipped)
}

/// The lookalike characters of the line `text` that `marking` marks, in bytes of the line.
fn line_lookalikes(marking: Option<Marking>, text: &str) -> impl Iterator<Item = Range<usize>> {
    marking.into_iter().flat_map(move |marking| marking.line(text))
}

/// The text of a line that its cell's name holds: all of it, or of a very long line the `part`
/// that the pane draws.
fn named_text<'a>(text: &'a str, part: &Part) -> &'a str {
    if text.len() <= NAMED_LINE_BYTES { text } else { &text[part.bytes.clone()] }
}

/// The lookalike characters that `marking` marks in `part` of the line `text`, in bytes of the
/// line. A read of a long line stays near the part.
fn part_lookalikes(
    marking: Option<Marking>,
    text: &str,
    part: &Part,
) -> impl Iterator<Item = Range<usize>> {
    let near = lookalike::window(text.len(), part.bytes.clone());
    let start = text.floor_char_boundary(near.start);
    let near = &text[start..text.ceil_char_boundary(near.end)];
    let bytes = part.bytes.clone();
    marking
        .filter(|_| !near.is_ascii())
        .into_iter()
        .flat_map(move |marking| marking.in_window(near, start, text.len(), bytes.clone()))
}

/// What a cell draws over its line's text, in bytes of the line.
struct Overlays<'a, L> {
    matched: &'a [(Range<usize>, Matched)],
    selected: Option<Range<usize>>,
    /// The lookalike characters, which take frames.
    lookalikes: L,
}

/// The text a cell draws for `part` of `line` and its highlights, with `changed` behind the characters that
/// differ, and the lookalike characters to frame, in bytes of that text.
fn line_highlights(
    line: &str,
    part: &Part,
    spans: &CellSpans,
    syntax: &[(Range<usize>, HighlightStyle)],
    overlays: Overlays<'_, impl IntoIterator<Item = Range<usize>>>,
    changed: Option<Hsla>,
    paint: &CellPaint,
) -> (SharedString, CellHighlights, Vec<Range<usize>>) {
    let Overlays { matched, selected, lookalikes } = overlays;
    let syntax: Vec<_> =
        syntax.iter().filter_map(|(range, style)| Some((part.clip(range)?, *style))).collect();
    let matched: Vec<_> =
        matched.iter().filter_map(|(range, kind)| Some((part.clip(range)?, *kind))).collect();
    let (text, runs, frames) = runs::drawn_cell(
        tabs::expand_part(line, part, paint.drawing),
        &part.spans(spans),
        &syntax,
        &matched,
        selected.and_then(|range| part.clip(&range)),
        lookalikes.into_iter().filter_map(|range| part.clip(&range)),
    );
    (
        SharedString::from(text.into_owned()),
        runs.into_iter()
            .map(|run| {
                let style = match_style(
                    mark_style(run_style(run.style, run.changed, changed), run.mark, paint.unusual),
                    run.matched,
                    paint.fills,
                );
                let style = if run.selected {
                    HighlightStyle { background_color: Some(paint.selected), ..style }
                } else {
                    style
                };
                (run.range, style)
            })
            .collect(),
        frames,
    )
}

/// The frames that lie in the part `segment` of a cell's text, in the part's own bytes. A
/// row wraps between characters, so each frame lies in one part.
fn segment_frames(frames: Vec<Range<usize>>, segment: &Range<usize>) -> Vec<Range<usize>> {
    frames
        .into_iter()
        .filter(|frame| segment.start <= frame.start && frame.end <= segment.end)
        .map(|frame| frame.start - segment.start..frame.end - segment.start)
        .collect()
}

/// A run's style with the mark it shows: an odd space on grey, an invisible character's code
/// point in the muted text colour on grey, a whitespace symbol in the muted text colour.
fn mark_style(style: HighlightStyle, mark: Option<Mark>, paint: UnusualPaint) -> HighlightStyle {
    match mark {
        None => style,
        Some(Mark::Unusual(Unusual::Space)) => {
            HighlightStyle { background_color: Some(paint.fill), ..style }
        }
        Some(Mark::Unusual(Unusual::Invisible)) => {
            HighlightStyle { color: Some(paint.text), background_color: Some(paint.fill), ..style }
        }
        Some(Mark::Whitespace) => HighlightStyle { color: Some(paint.text), ..style },
    }
}

/// How the top panes draw a line under `typography`, with whitespace shown or not.
fn drawing(typography: &Typography, whitespace: bool) -> Drawing {
    Drawing { tab_width: typography.tab_width, whitespace }
}

/// A run's style with the fill of the search match it lies in.
fn match_style(
    style: HighlightStyle,
    matched: Option<Matched>,
    fills: MatchFills,
) -> HighlightStyle {
    let fill = match matched {
        Some(Matched::Current) => fills.current,
        Some(Matched::Other) => fills.other,
        None => return style,
    };
    HighlightStyle { background_color: Some(fill), ..style }
}

/// A cell's highlights in bytes of the text it draws, sorted and disjoint.
pub type CellHighlights = Vec<(Range<usize>, HighlightStyle)>;

/// The background of the characters that differ in the cells of a region that shows in `tone`.
fn changed_colour(tones: &Tones, tone: Option<Tone>) -> Option<Hsla> {
    tone.map(|tone| tones.mark(tone).opacity(INTRALINE_ALPHA))
}

/// A run's style: its syntax style, with the change mark's background when it differs.
fn run_style(
    style: Option<HighlightStyle>,
    differs: bool,
    changed: Option<gpui_kit::Hsla>,
) -> HighlightStyle {
    let style = style.unwrap_or_default();
    match changed.filter(|_| differs) {
        Some(mark) => HighlightStyle { background_color: Some(mark), ..style },
        None => style,
    }
}

/// How a pane heading draws: its text size, whether a divider sits on its left, and its tone.
#[derive(Clone, Copy)]
pub(crate) struct HeadingLook {
    pub text_size: Pixels,
    pub divided: bool,
    pub accent: Hsla,
}

/// The text colour of a chip in the tone `accent` of its pane, over the opaque `under`.
fn chip_text(accent: Hsla, under: Hsla) -> Hsla {
    readable(accent, over(accent.opacity(CHIP_ALPHA), under.into()))
}

/// The colour of text in the tone `accent` on a row of a top pane: on `band`, when the row has
/// one, over `background`.
fn text_on_row(accent: Hsla, band: Option<Hsla>, background: Hsla) -> Hsla {
    let background = Rgba::from(background);
    readable(accent, band.map_or(background, |band| over(band, background)))
}

/// The height of a pane heading over text of `text_size`: room for a button and for its own line.
pub(crate) fn heading_height(text_size: Pixels, cx: &App) -> Pixels {
    let line = (text_size * HEADING_TEXT_SCALE * HEADING_LINE).ceil();
    (line + scale::pixels(HEADING_PADDING * 2. + ACCENT_HEIGHT, cx))
        .max(scale::pixels(HEADING_HEIGHT, cx))
}

/// A pane's heading: a role chip, when it has one, then its title, then the chip of the
/// commit its input shows, over a bar in its tone. It lines up with its pane: the same width
/// and the same divider on its left.
pub(crate) fn pane_heading(
    look: HeadingLook,
    pane: usize,
    collapse: Option<AnyElement>,
    role: Option<SharedString>,
    text: HeadingText,
    controls: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let HeadingLook { text_size, divided, accent } = look;
    let HeadingText { title, chip, chip_leads, copy } = text;
    let chip = chip.map(|chip| revision_chip_element(text_size, pane, chip, cx));
    let (lead, trail) = match copy {
        Some(copy) => {
            let chips = copy_chips(copy, pane, text_size * CHIP_TEXT_SCALE, cx);
            (Some(chips.into_any_element()), chip)
        }
        None if chip_leads => (chip, None),
        None => (None, chip),
    };
    // The end of a file name says the most, so a long one loses its start. The summary after
    // an ID loses its end.
    let words = div().min_w_0().overflow_hidden().whitespace_nowrap().child(title);
    let title = match lead {
        Some(lead) => h_flex()
            .id(title_box_id(pane))
            .test_support()
            .min_w_0()
            .h(input_find::HEADING_BUTTON)
            .gap_2()
            .px_1()
            .rounded(theme.radius)
            .bg(theme.foreground.opacity(TITLE_BOX_ALPHA))
            .child(lead)
            .child(words.text_ellipsis())
            .into_any_element(),
        None => words.text_ellipsis_start().into_any_element(),
    };
    let title = h_flex().min_w_0().gap_2().child(title).children(trail);
    let role = role.map(|role| {
        div()
            .flex_none()
            .px_1()
            .rounded(CHIP_RADIUS)
            .bg(accent.opacity(CHIP_ALPHA))
            .text_color(chip_text(accent, pick_list::shade(theme)))
            .text_size(text_size * CHIP_TEXT_SCALE)
            .child(role)
    });
    v_flex()
        .flex_1()
        .min_w_0()
        .h(heading_height(text_size, cx))
        .bg(pick_list::shade(theme))
        .font_family(theme.font_family.clone())
        .when(divided, |d| d.border_l(PANE_DIVIDER).border_color(theme.border))
        .child(
            h_flex()
                .flex_grow(1.)
                .px(HEADING_SIDE)
                .py(HEADING_PADDING)
                .text_size(text_size * HEADING_TEXT_SCALE)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground)
                .child(
                    h_flex()
                        .min_w_0()
                        .flex_shrink(TITLE_SHRINK)
                        .overflow_hidden()
                        .gap_2()
                        .children(role)
                        .child(title),
                )
                .children(collapse.map(|button| div().flex_none().ml_1().child(button)))
                .children(controls.map(|controls| {
                    h_flex()
                        .ml_auto()
                        .min_w_0()
                        .overflow_hidden()
                        .child(div().flex_none().pl_2().child(controls))
                })),
        )
        .child(div().h(ACCENT_HEIGHT).w_full().bg(accent))
}

/// The text before the IDs of a copy in a pane's heading, then the chip of its number and that of
/// its commit, as in the list of the copies.
fn copy_chips(
    copy: CopyTitle,
    pane: usize,
    text_size: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let CopyTitle { before, ids } = copy;
    let [number, commit] = copy_chip_ids(pane);
    let chip = |element: ElementId, id: &ShortId, kind| {
        let menu = format!("{element}-menu");
        let chip = id_chip(id, Named::Revision(kind), cx).id(element).test_support();
        let chip = chip.role(Role::Label).aria_label(id.text.clone()).text_size(text_size);
        copyable(menu, chip, id.full.as_ref())
    };
    h_flex()
        .flex_none()
        .gap_1()
        .children((!before.is_empty()).then_some(before))
        .child(chip(number, &ids.number, IdKind::Change))
        .child(chip(commit, &ids.commit, IdKind::Commit))
}

/// The chip naming the commit a pane's input shows, with its hover card and its copy menu. It
/// keeps its width while the title loses its start. The mark of jj's `@` is before it, as in
/// the lists.
pub(crate) fn revision_chip_element(
    text_size: Pixels,
    pane: usize,
    chip: RevisionChip,
    cx: &App,
) -> AnyElement {
    let RevisionChip { id: revision, kind, hover, working_copy } = chip;
    let id = revision_chip_id(pane);
    let menu = format!("{id}-menu");
    let element = id_chip(&revision, Named::Revision(kind), cx)
        .id(id)
        .test_support()
        .text_size(text_size * CHIP_TEXT_SCALE)
        .tooltip(crate::tooltip::build(hover));
    let element = copyable(menu, element, revision.full.as_ref());
    if !working_copy {
        return element;
    }
    let theme = cx.theme();
    let mark = marked(&SharedString::new_static(WORKING_COPY_MARK), theme)
        .id(working_copy_mark_id(pane))
        .test_support()
        .font_family(theme.mono_font_family.clone())
        .font_weight(FontWeight::NORMAL)
        .text_size(text_size * CHIP_TEXT_SCALE)
        .text_color(theme.foreground);
    h_flex().flex_none().gap_1().child(mark).child(element).into_any_element()
}

/// A pane's heading, as the window draws it.
struct Heading {
    title: SharedString,
    /// The role chip's text, in capitals.
    role: Option<SharedString>,
    tone: Tone,
}

impl From<status::PaneHeading<'_>> for Heading {
    fn from(heading: status::PaneHeading<'_>) -> Self {
        Self {
            title: heading.title.into_owned().into(),
            role: heading.role.map(|role| role.to_uppercase().into()),
            tone: heading.tone,
        }
    }
}

/// Whether the result wraps at first: if `wanted`, unless an input is too long to wrap.
fn input_wrap(doc: &MergeDocument, wanted: bool) -> Wrap {
    let inputs = doc.inputs();
    let lines = inputs.sides().iter().chain(inputs.bases());
    Wrap::new(wanted, lines.map(Text::line_count))
}

/// The result pane's heading: OUTPUT's name, or the file's path in a selection that has one.
fn result_heading(doc: &MergeDocument, settings: &WindowSettings) -> Heading {
    match settings.title.as_deref() {
        Some(title) if selecting(doc) => {
            status::selection_heading(&strings::shown_path(title), strings::role).into()
        }
        _ => {
            let role = status::Role::of_result(doc);
            status::result_heading(settings.result_name(), role, strings::role).into()
        }
    }
}

fn headings(doc: &MergeDocument, panes: PaneSet, names: &FileNames) -> Vec<Heading> {
    status::pane_headings(doc, panes, names, strings::role).into_iter().map(Heading::from).collect()
}

/// The result pane's right-click menu: the current region's suggestions, then the choices,
/// with the one it holds checked, then the editing items the editor's own menu has.
fn choice_menu(menu: NativeMenu, items: &[MenuChoice]) -> NativeMenu {
    use strings::edit_menu;
    items
        .iter()
        .enumerate()
        .fold(menu, |menu, (n, item)| {
            let after_suggestions = n > 0 && items[n - 1].suggested && !item.suggested;
            let menu = if after_suggestions { menu.separator() } else { menu };
            let label = if item.suggested {
                strings::suggested_label(item.action)
            } else {
                strings::menu_label(item.action)
            };
            menu.menu_with_check(label, item.checked, item.action.action())
        })
        .separator()
        .menu(edit_menu::cut(), Box::new(input::Cut))
        .menu(edit_menu::copy(), Box::new(input::Copy))
        .menu(edit_menu::paste(), Box::new(input::Paste))
        .separator()
        .menu(edit_menu::select_all(), Box::new(input::SelectAll))
}

/// One spacer row and its note for each placeholder of the result (`placeholder::placeholders`),
/// filled, framed and marked as the block it stands for (`marks::placeholder_mark`).
/// The result's spacer rows, as the editor takes them, their notes, each with its region,
/// and the region of each placeholder.
struct ResultSpacers {
    spacers: Vec<LineSpacer>,
    notes: Vec<(RegionIx, SpacerNote)>,
    placeholders: Vec<RegionIx>,
}

/// The result's spacer rows and their notes, each with its region: a placeholder for each
/// region with no lines (§A6.2) and a fold row for each of `folds`, with the region of each
/// placeholder. A placeholder above hidden lines moves below them; on one line, rows go in
/// region order.
fn result_spacers(
    doc: &MergeDocument,
    inherited: &Inherited,
    tones: &Tones,
    folds: &[MergeFold],
    muted: Hsla,
) -> ResultSpacers {
    let colour = tones.deleted();
    let found = placeholder::placeholders(doc);
    let regions = found.iter().map(|p| p.region).collect();
    let shown =
        |line: usize| merge_fold::fold_over_line(folds, line).map_or(line, |fold| fold.result.end);
    let fold_rows = folds.iter().map(|fold| {
        let line = fold.result.end;
        let note = SpacerNote::new(line, strings::unchanged_lines(fold.len()), muted);
        let spacer = LineSpacer { line, rows: FOLD_ROWS };
        (RegionSpacer { region: fold.region, spacer }, note)
    });
    let mut rows: Vec<_> = found
        .iter()
        .map(|p| {
            let roles = p
                .sources
                .iter()
                .map(|&s| strings::role(status::Role::of(doc, s)))
                .collect::<Vec<_>>();
            let label = strings::placeholder_label(p.lines, roles.iter().map(AsRef::as_ref));
            let look = marks::placeholder_mark(doc, p.region, &p.sources, inherited);
            let line = shown(p.line.get());
            let note = SpacerNote::new(line, label, colour)
                .with_fill(tones.band(look.tone))
                .with_gutter_mark(GutterMark::new(look.mark.label, tones.mark(look.mark.tone)));
            let note = match look.border {
                Some(tone) => note.with_border(tones.mark(tone)),
                None => note,
            };
            let spacer = LineSpacer { line, rows: placeholder::PLACEHOLDER_ROWS };
            (RegionSpacer { region: p.region, spacer }, note)
        })
        .chain(fold_rows)
        .collect();
    rows.sort_by_key(|(found, _)| (found.spacer.line, found.region));
    let (spacers, notes) =
        rows.into_iter().map(|(found, note)| (found.spacer, (found.region, note))).unzip();
    ResultSpacers { spacers, notes, placeholders: regions }
}

/// The strength of the line between the blocks of a conflict, in the tone of its frame.
const DIVIDER_ALPHA: f32 = 0.35;

/// A full-line band and a gutter mark for each band of the result (`marks::bands`), then one
/// frame round each unresolved conflict (`marks::frames`).
fn region_decorations(
    doc: &MergeDocument,
    inherited: &Inherited,
    tones: &Tones,
) -> Vec<RangeDecoration> {
    let full_line = |bytes: Range<usize>, fill: Hsla| {
        RangeDecoration::new(bytes).with_style(RangeDecorationStyle::FullLine).with_color(fill)
    };
    let bands = marks::bands(doc, inherited).into_iter().map(|band| {
        let tone = tones.mark(band.mark.tone);
        let mark = GutterMark::new(band.mark.label, tone);
        let mark = if band.mark.takes_press() { mark.clickable() } else { mark };
        let fill =
            if band.inherited { tones.inherited_band(band.tone) } else { tones.band(band.tone) };
        let decoration = full_line(band.bytes, fill).with_gutter_mark(mark);
        if band.divided { decoration.with_divider(tone.opacity(DIVIDER_ALPHA)) } else { decoration }
    });
    let frames = marks::frames(doc, inherited).into_iter().map(|(bytes, tone)| {
        full_line(bytes, gpui_kit::transparent_black()).with_border(tones.mark(tone))
    });
    bands.chain(frames).collect()
}

impl MergeWindow {
    /// The status bar: the counts, the save note, the mixed-endings warning and the warning
    /// that the session keeps no journal.
    fn render_status(&self, warning_tone: Hsla, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        status_bar::bar(STATUS_ID, self.status.clone(), theme)
            .child(status_bar::item(STATUS_TEXT_ID, self.status.clone()))
            .children(self.save_note.clone().map(|note| {
                div()
                    .id(SAVE_NOTE_ID)
                    .test_support()
                    .role(Role::Status)
                    .aria_label(note.clone())
                    .child(note)
            }))
            .when(self.counts.mixed_endings, |d| {
                d.child(
                    div()
                        .id(MIXED_ENDINGS_ID)
                        .test_support()
                        .role(Role::Status)
                        .aria_label(strings::mixed_endings())
                        .text_color(warning_tone)
                        .child(strings::mixed_endings()),
                )
            })
            .children(self.journal_off().map(|off| {
                let note = strings::journal_off(off);
                div()
                    .id(JOURNAL_OFF_ID)
                    .test_support()
                    .role(Role::Status)
                    .aria_label(note.clone())
                    .text_color(warning_tone)
                    .child(note)
            }))
            .children(notice::status_items(|this: &mut Self| &mut this.cards, &self.cards, cx))
    }

    /// Whether the window draws its own menu bar (spec §2.2).
    #[must_use]
    pub fn has_menu_bar(&self) -> bool {
        self.menu_bar.bar().is_some()
    }
}

impl Render for MergeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ticks = self.view_ticks();
        self.menu_bar.show(ticks, window, cx);
        let (open, columns) = (self.panes.sources().len(), self.panes.shown().len());
        self.strip_width =
            strip_width(window.viewport_size().width, open, columns - open, window.rem_size());
        self.drive_measure(window, cx);
        let warning_tone = self.tones(cx).mark(Tone::Conflict);
        let controls = self.input_controls(cx);
        let theme = cx.theme();
        let (ui_font, border) = (theme.font_family.clone(), theme.border);
        let status = self.render_status(warning_tone, cx);
        let (input_headings, result_heading) = self.render_headings(controls, cx);
        let selecting = selecting(self.session.document());
        let sidebar = self.page.as_ref().map(|page| page.sidebar.clone());
        let body = v_flex().flex_1().min_w_0().h_full();
        let body = match self.render_whole(cx) {
            Some(versions) => body.child(result_heading).child(versions),
            None => body
                .child(input_headings)
                .child(self.render_rows(cx))
                .child({
                    // Between the panes: after the rows' prepaint, and before the result's, which
                    // applies a scroll offset set here and drops one set after it.
                    let this = cx.entity().downgrade();
                    canvas(
                        move |_, window, cx| {
                            ignore_closed_view(this.update(cx, |this, cx| {
                                this.fit_rows(window, cx);
                                if !this.apply_reveal(window, cx) {
                                    this.sync_scroll(window, cx);
                                }
                            }));
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .size_0()
                })
                .child(div().h(PANE_DIVIDER).w_full().bg(border))
                .child(result_heading)
                .child(self.render_result(cx)),
        };
        let content = div().id("merge-content").flex().flex_1().min_h_0().w_full();
        let content = content.children(sidebar).child(body);
        let content =
            notice::over(content, |this: &mut Self| &mut this.cards, &self.cards, window, cx);
        // A read-only merge binds no command that changes it, so macOS greys their items.
        v_flex()
            .when(!self.session.is_read_only(), |root| {
                self.on_change_actions(root, selecting, ticks.executable.is_some(), cx)
            })
            .size_full()
            .child(self.fit.probe(Pixels::ZERO))
            .key_context(WINDOW_CONTEXT)
            .on_action(cx.listener(|this, _: &NextDifference, window, cx| {
                this.navigate(nav::next, Target::Difference, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousDifference, window, cx| {
                this.navigate(nav::previous, Target::Difference, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextConflict, window, cx| {
                this.navigate(nav::next, Target::Unresolved, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousConflict, window, cx| {
                this.navigate(nav::previous, Target::Unresolved, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoToMoveEnd, window, cx| {
                this.send_edits(window, cx);
                if let Some(end) = moves::end_in(&this.move_ends, this.current_region(cx)) {
                    let (other, to) = (end.other, end.other_region);
                    this.go_to_move_end(other, to, window, cx);
                }
            }))
            .on_action(cx.listener(Self::toggle_syntax))
            .on_action(cx.listener(Self::toggle_soft_wrap))
            .on_action(cx.listener(Self::toggle_collapse_unchanged))
            .on_action(cx.listener(Self::toggle_whitespace))
            .on_action(cx.listener(Self::toggle_scroll_sync))
            // Without origins there is nothing to blame, so the Blame key does nothing.
            .when(self.origin_column.origins().loaded(), |root| {
                root.on_action(cx.listener(Self::toggle_origin_column))
            })
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::open_go_to_line))
            .when(self.page.is_none(), |root| {
                root.on_action(cx.listener(|this, _: &Cancel, window, cx| this.cancel(window, cx)))
            })
            .font_family(ui_font)
            .text_size(self.typography.size)
            .child(crate::menu_bar::render(
                self.menu_bar.bar(),
                self.render_toolbar(ticks, window, cx),
                cx.theme().is_dark(),
                window.is_fullscreen(),
                pick_list::shade(cx.theme()),
            ))
            .children(render_banner(self.settings_errors.as_ref(), |v| &mut v.settings_errors, cx))
            .children(self.render_notice(cx))
            .children(
                self.output_banner().map(|text| alert::warning_banner(OUTPUT_BANNER_ID, text, cx)),
            )
            .child(content)
            .child(status)
    }
}

impl MergeWindow {
    /// The opener's warning, with Show as diff when the window stands in for a diff.
    fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.notice.clone()?;
        if self.stands_for.is_none() {
            return Some(alert::warning_banner(NOTICE_BANNER_ID, text, cx).into_any_element());
        }
        let show = cx.listener(|this, _: &ClickEvent, window, cx| this.show_diff(window, cx));
        let button = (SHOW_DIFF_ID, strings::show_diff());
        Some(alert::warning_banner_with_button(NOTICE_BANNER_ID, text, button, show, cx))
    }

    /// Show the diff this window stands in for, in its place in this window. The first time, the
    /// files are compared off the UI thread, and the merge stays until then.
    fn show_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(diff) = self.diff_view.clone() {
            return Self::swap_in(&diff, window, cx);
        }
        let Some(stand_in) = self.stands_for.clone().filter(|_| self.comparing.is_none()) else {
            return;
        };
        let comparing = cx.background_spawn(async move { stand_in.compare() });
        self.comparing = Some(cx.spawn_in(window, async move |this, cx| {
            let compared = comparing.await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.comparing = None;
                let diff = compared.build(this.finish.clone(), window, cx);
                this.diff_view = Some(diff.clone());
                Self::swap_in(&diff, window, cx);
            }));
        }));
    }

    fn swap_in(diff: &Entity<DiffWindow>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        diff.update(cx, |diff, _| diff.stand_for(this));
        crate::conflict_view::swap(diff, window, cx);
        crate::diff_window::show(diff, window, cx);
    }

    /// The code the window ends with: `code`, or the diff's 0 when it stands in for one and
    /// did not fail. The diff view goes with it.
    pub(crate) fn ending(&mut self, code: ExitCode) -> ExitCode {
        // The diff view holds this one; dropping it here frees both.
        self.diff_view = None;
        self.comparing = None;
        match code {
            ExitCode::Resolved | ExitCode::Conflicts | ExitCode::Cancelled
                if self.stands_for.is_some() =>
            {
                ExitCode::Resolved
            }
            ExitCode::Resolved | ExitCode::Conflicts | ExitCode::Cancelled | ExitCode::Error => {
                code
            }
        }
    }
}

/// Whether a search keeps each pane's current match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keep {
    Yes,
    No,
}

/// Show `title` and `detail` in an alert whose OK only closes it: the window stays as it was.
pub(crate) fn alert(title: &str, detail: &str, window: &mut Window, cx: &mut App) {
    tracing::error!(detail, "{title}");
    crate::alert::ask(title, detail, vec![prompt::ok_button()], window, cx).detach();
}

/// What a search step reached, for its blink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    /// The current match of a top pane.
    Input(usize),
    /// A match in the result, by its bytes.
    Result(usize, usize),
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::ThemeMode;

    use super::*;
    use crate::contrast::contrast;

    /// A proportional font's digits, after Georgia's: `8` widest, wider still in bold.
    fn proportional(digit: char, weight: FontWeight) -> Pixels {
        match (digit, weight == PICKED_WEIGHT) {
            ('8', true) => px(12.5),
            ('8', false) => px(11.),
            ('1', _) => px(7.),
            (_, true) => px(11.5),
            (_, false) => px(10.),
        }
    }

    /// A picked line can stand in a region of another tone, or in a moved block.
    #[gpui_kit::test]
    fn a_picked_number_and_a_deletion_note_read_on_each_band(cx: &mut TestAppContext) {
        const LEAST_CONTRAST: f32 = 4.5;
        const PANES: [Tone; 5] = [Tone::Left, Tone::Right, Tone::Side3, Tone::Side4, Tone::Base];
        const BANDS: [Tone; 9] = [
            Tone::Left,
            Tone::Right,
            Tone::Side3,
            Tone::Side4,
            Tone::Base,
            Tone::Both,
            Tone::Conflict,
            Tone::WordMerged,
            Tone::Moved,
        ];
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                gpui_kit::component::Theme::change(mode, None, cx);
                let (background, palette) = (cx.theme().background, Palette::default());
                let tones = palette.tones(cx.theme().is_dark());
                let bands = BANDS
                    .into_iter()
                    .flat_map(|tone| [tones.band(tone), tones.inherited_band(tone)])
                    .map(Some)
                    .chain([None]);
                for band in bands {
                    let row = Rgba::from(background);
                    let row = band.map_or(row, |band| over(band, row));
                    for accent in
                        PANES.map(|tone| tones.mark(tone)).into_iter().chain([tones.deleted()])
                    {
                        let ratio = contrast(text_on_row(accent, band, background).into(), row);
                        assert!(
                            ratio >= LEAST_CONTRAST,
                            "{mode:?} {accent} on {band:?}: {ratio:.2}"
                        );
                    }
                }
            });
        }
    }

    /// STYLE.md § Pane headings. The strip of a collapsed pane is `secondary` on hover.
    #[gpui_kit::test]
    fn the_chip_of_each_pane_reads_on_its_heading_and_on_its_strip(cx: &mut TestAppContext) {
        const LEAST_CONTRAST: f32 = 4.5;
        const TONES: [Tone; 6] =
            [Tone::Left, Tone::Right, Tone::Side3, Tone::Side4, Tone::Base, Tone::Edited];
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                gpui_kit::component::Theme::change(mode, None, cx);
                let theme = cx.theme();
                let (shade, hover) = (pick_list::shade(theme), theme.secondary);
                // The text is for one surface, and the strip has two.
                for (text_for, under) in [(shade, shade), (hover, hover), (hover, shade)] {
                    for tone in TONES {
                        let accent = Palette::default().tones(theme.is_dark()).mark(tone);
                        let fill = over(accent.opacity(0.18), under.into());
                        let ratio = contrast(chip_text(accent, text_for).into(), fill);
                        assert!(ratio >= LEAST_CONTRAST, "{mode:?} {tone:?}: {ratio:.2}");
                    }
                }
            });
        }
    }

    #[test]
    fn line_numbers_fit_the_widest_digit_in_the_picked_weight() {
        // Three bold eights: 3 × 12.5 = 37.5, rounded up to whole pixels.
        assert_eq!(number_column_width(3, proportional), px(38.));
        // Four digits: 4 × 12.5.
        assert_eq!(number_column_width(4, proportional), px(50.));
    }

    #[test]
    fn line_numbers_fit_a_regular_digit_wider_than_any_bold_one() {
        let regular_wide = |digit: char, weight: FontWeight| {
            if digit == '4' && weight != PICKED_WEIGHT { px(9.) } else { px(6.) }
        };
        assert_eq!(number_column_width(3, regular_wide), px(27.));
    }

    #[test]
    fn only_an_unresolved_blocks_mark_shows_a_pointing_hand() {
        use merge_core::merge3::Inputs;
        use merge_core::testing::text;
        // Left changes b, right changes d, both change f alike, and they conflict over h.
        let doc = MergeDocument::new(
            Inputs::three_way(
                text("a\nb\nc\nd\ne\nf\ng\nh\ni\n"),
                text("a\nB\nc\nd\ne\nF\ng\nH\ni\n"),
                text("a\nb\nc\nD\ne\nF\ng\nX\ni\n"),
            ),
            MergeOptions::default(),
            merge_core::document::Labels::none(),
        )
        .expect("no labels");
        let decorations =
            region_decorations(&doc, &Inherited::NONE, Palette::default().tones(false));
        let marks: Vec<_> = decorations
            .iter()
            .filter_map(RangeDecoration::gutter_mark)
            .map(|mark| (mark.label().as_ref(), mark.is_clickable()))
            .collect();
        // Spec §5, Gutters: a press on a block's `!` picks it; one on any other mark does nothing.
        assert_eq!(marks, [("L", false), ("R", false), ("=", false), ("!", true), ("!", true)]);
        // An inherited conflict's blocks take the blended bands and the inherited marks.
        let inherited = Inherited::find(&doc, &[doc.inputs().clone()]);
        let palette = Palette::default();
        let tones = palette.tones(false);
        let decorations = region_decorations(&doc, &inherited, tones);
        let conflict: Vec<_> = decorations[3..]
            .iter()
            .map(|d| (d.color(), d.border(), d.gutter_mark().map(GutterMark::color)))
            .collect();
        let (grey, flag) = (Some(tones.mark(Tone::Inherited)), Some(tones.mark(Tone::Inherited)));
        assert_eq!(
            conflict,
            [
                (Some(tones.inherited_band(Tone::Left)), None, flag),
                (Some(tones.inherited_band(Tone::Right)), None, flag),
                // One frame round both blocks.
                (Some(gpui_kit::transparent_black()), grey, None),
            ]
        );
        assert_ne!(tones.inherited_band(Tone::Left), tones.band(Tone::Left));
    }

    #[test]
    fn closing_offers_save_and_exit_first_then_discard_then_keep_editing() {
        assert_eq!(Closing::ALL.map(closing_label), ["Save & Exit", "Discard", "Keep Editing"]);
    }

    #[test]
    fn a_segment_keeps_the_highlights_inside_it_in_its_own_bytes() {
        let style = |colour| HighlightStyle { color: Some(colour), ..HighlightStyle::default() };
        let (red, blue) = (style(gpui_kit::red()), style(gpui_kit::blue()));
        // "abcdefgh": red over "bcd", blue over "fg".
        let highlights = vec![(1..4, red), (5..7, blue)];
        let (text, clipped) = segment_text("abcdefgh".into(), highlights.clone(), 3..6);
        assert_eq!(text.as_ref(), "def");
        assert_eq!(clipped, vec![(0..1, red), (2..3, blue)]);
        let (text, clipped) = segment_text("abcdefgh".into(), highlights.clone(), 4..5);
        assert_eq!((text.as_ref(), clipped), ("e", vec![]));
        let (text, clipped) = segment_text("abcdefgh".into(), highlights.clone(), 0..8);
        assert_eq!((text.as_ref(), clipped), ("abcdefgh", highlights));
    }

    #[test]
    fn a_mark_keeps_the_syntax_colour_and_sets_the_background() {
        let red = gpui_kit::red();
        let blue = gpui_kit::blue();
        let keyword = HighlightStyle { color: Some(red), ..HighlightStyle::default() };
        assert_eq!(
            run_style(Some(keyword), true, Some(blue)),
            HighlightStyle {
                color: Some(red),
                background_color: Some(blue),
                ..HighlightStyle::default()
            }
        );
        assert_eq!(run_style(Some(keyword), false, Some(blue)), keyword);
        assert_eq!(run_style(Some(keyword), true, None), keyword);
        assert_eq!(
            run_style(None, true, Some(blue)),
            HighlightStyle { background_color: Some(blue), ..HighlightStyle::default() }
        );
    }

    #[test]
    fn a_match_fills_over_a_mark_and_keeps_the_syntax_colour() {
        let (red, blue, green, grey) =
            (gpui_kit::red(), gpui_kit::blue(), gpui_kit::green(), gpui_kit::black());
        let fills = MatchFills { other: grey, current: green };
        let marked = HighlightStyle {
            color: Some(red),
            background_color: Some(blue),
            ..HighlightStyle::default()
        };
        let filled = |background| HighlightStyle {
            color: Some(red),
            background_color: Some(background),
            ..HighlightStyle::default()
        };
        assert_eq!(match_style(marked, Some(Matched::Current), fills), filled(green));
        assert_eq!(match_style(marked, Some(Matched::Other), fills), filled(grey));
        assert_eq!(match_style(marked, None, fills), marked);
    }

    #[test]
    fn other_matches_fill_in_a_greyed_selection_colour() {
        let selection = gpui_kit::hsla(0.6, 0.8, 0.5, 0.4);
        assert_eq!(
            MatchFills::of(selection),
            MatchFills { other: gpui_kit::hsla(0.6, 0.1, 0.5, 0.4), current: selection }
        );
    }
}
