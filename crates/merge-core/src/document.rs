//! A merge session: regions, their resolutions, the result text and undo (spec §4.4).
//!
//! The result text is the concatenation of every region's text. The document is its single
//! source of truth: each command returns the patches that turn the old text into the new one,
//! and the view applies them to its editor. Edits typed in the editor reach the document as
//! [`Command::Edit`] after the editor has made them (spec §4.5).

use std::borrow::Cow;
use std::ops::Range;

use ropey::{Rope, RopeBuilder, RopeSlice};
use serde::{Deserialize, Serialize};

use crate::boundaries::Boundaries;
use crate::diff::DiffOptions;
pub use crate::edit::{BatchError, EditBatch, TextPatch};
use crate::edit::{apply, caret_after, inverse, prepare, starts_after};
use crate::index::{ByteOffset, Line, RegionIx};
use crate::journal::alignment_hash;
use crate::lengths::RegionLengths;
use crate::line_pick::{PickedLines, in_line_order, set, toggle, whole_sources};
use crate::merge3::{
    Aligned, Alignment, Duplicate, HunkLevel, Inputs, Kind, LEFT, RIGHT, Refine, Region,
    SameChange, Semantics, SideMove, Source, align_bounded, duplicates, side_moves, word_merge,
};
use crate::region_lines::{LineCount, RegionLines};
use crate::text::{
    Encoding, EndingCounts, LineEnding, LineEndings, Text, output_encoding, typed_ending,
    with_endings,
};

/// git's and jj's conflict marker length.
pub const DEFAULT_MARKER_LENGTH: usize = 7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeOptions {
    /// git's or jj's merge (spec §4.3). Absent from a version-2 journal header, which restore
    /// then refuses by its version.
    #[serde(default)]
    pub semantics: Semantics,
    pub diff: DiffOptions,
    /// Whether a region where every side made the same change resolves (spec §4.3).
    #[serde(default)]
    pub same_change: SameChange,
    /// Whether conflicts merge word by word (spec §4.3). Absent from a version-3 journal
    /// header, which restore then refuses by its version.
    #[serde(default)]
    pub hunk_level: HunkLevel,
    /// How far conflicts are refined (spec §4.3). A version-4 journal header holds a bool,
    /// which still parses, and restore then refuses by its version.
    pub refine: Refine,
    /// Whether deep refinement and the word merge keep off the inside of syntax nodes, where
    /// the document is given a grammar (`docs/DESIGN.md` §B5.8). Absent from a
    /// version-6 journal header, which restore then refuses by its version.
    #[serde(default)]
    pub syntax_boundaries: bool,
    /// The requested marker length. Markers grow past marker-like input lines (spec §4.4).
    pub marker_length: usize,
    /// How a two-sided conflict's markers are written. Absent from older journal headers,
    /// which read as [`MarkerStyle::Diff3`].
    #[serde(default)]
    pub marker_style: MarkerStyle,
    /// What the result is for. Absent from older journal headers, which read as
    /// [`Purpose::Merge`].
    #[serde(default)]
    pub purpose: Purpose,
}

/// What a document's result is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    /// Merging the sides' changes to their base.
    #[default]
    Merge,
    /// Choosing which changes of one file to keep. Base and left are the file before them,
    /// right the file after them, so every change is right's and is kept until dropped.
    Selection { file: FileChange },
}

/// How a selection's file itself changes, beside the lines of its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileChange {
    #[default]
    None,
    /// It becomes executable.
    Executable,
    /// It stops being executable.
    Plain,
    /// It has no lines to choose from, such as a binary file or a link: the file before the
    /// change or the one after it stands whole, and the document's texts are empty.
    Whole,
}

/// How a document was aligned, for a journal to check its replay against (spec §6.2): the
/// options, and a hash of the alignment they gave before any command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub options: MergeOptions,
    /// SHA-256, in hex, of each region's kind, line ranges and text length as aligned.
    pub alignment: String,
}

/// The markers of a two-sided conflict (spec §4.4). More sides take jj's snapshot style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkerStyle {
    /// git's `diff3`: left, the base after `|||||||`, then right.
    #[default]
    Diff3,
    /// git's `merge`: left and right, without the base section.
    Merge,
}

impl Default for MergeOptions {
    fn default() -> Self {
        Self {
            semantics: Semantics::default(),
            diff: DiffOptions::default(),
            same_change: SameChange::default(),
            hunk_level: HunkLevel::default(),
            refine: Refine::default(),
            syntax_boundaries: false,
            marker_length: DEFAULT_MARKER_LENGTH,
            marker_style: MarkerStyle::default(),
            purpose: Purpose::default(),
        }
    }
}

impl MergeOptions {
    #[must_use]
    pub fn alignment(&self) -> Alignment {
        Alignment {
            semantics: self.semantics,
            diff: self.diff.clone(),
            same_change: self.same_change,
            hunk_level: self.hunk_level,
            refine: self.refine,
        }
    }
}

/// Names written after conflict markers: one per side and one per base, or none at all. An
/// empty name leaves its marker bare, or numbered in jj's snapshot style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Labels {
    sides: Vec<String>,
    bases: Vec<String>,
    /// The number of the copy that gives each side, or empty when no side has one.
    copy_numbers: Vec<Option<usize>>,
}

impl Labels {
    /// No names: markers stand alone.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Each label ends at its first line break, `\n` or `\r`: a marker line holds one line,
    /// and a break inside a label would write marker lines of its own.
    #[must_use]
    pub fn new(sides: Vec<String>, bases: Vec<String>) -> Self {
        let first_lines =
            |labels: Vec<String>| labels.into_iter().map(first_line).collect::<Vec<_>>();
        Self { sides: first_lines(sides), bases: first_lines(bases), copy_numbers: Vec::new() }
    }

    /// Side `i`'s label, if it has a non-empty one.
    #[must_use]
    pub fn side(&self, i: usize) -> Option<&str> {
        self.sides.get(i).map(String::as_str).filter(|l| !l.is_empty())
    }

    /// The number that jj gives the copy of a divergent change that side `i` shows. None when
    /// no copy gives the side.
    #[must_use]
    pub fn copy_number(&self, i: usize) -> Option<usize> {
        self.copy_numbers.get(i).copied().flatten()
    }

    /// The number that names side `i`: that of its copy, or else the next number from 1 that no
    /// copy has. Without copies, this is its place from 1.
    #[must_use]
    pub fn side_number(&self, i: usize) -> usize {
        let before = (0..i).filter(|&side| self.copy_number(side).is_none()).count();
        self.copy_number(i)
            .or_else(|| (1..).filter(|&n| !self.copy_numbers.contains(&Some(n))).nth(before))
            .unwrap_or(i + 1)
    }

    /// Base `i`'s label, if it has a non-empty one.
    #[must_use]
    pub fn base(&self, i: usize) -> Option<&str> {
        self.bases.get(i).map(String::as_str).filter(|l| !l.is_empty())
    }

    #[must_use]
    pub fn three_way(left: &str, base: &str, right: &str) -> Self {
        Self::new(vec![left.to_owned(), right.to_owned()], vec![base.to_owned()])
    }
}

/// `label` up to its first `\n` or `\r`.
fn first_line(mut label: String) -> String {
    if let Some(at) = label.find(['\n', '\r']) {
        label.truncate(at);
    }
    label
}

/// How a region's text is chosen (spec §4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// The automatic result. Never held by a conflict.
    Auto,
    /// These sources' texts in this order, each at most once. Empty removes the region's text.
    Pick(Vec<Source>),
    /// Runs of the sources' lines, in the normal form of [`crate::line_pick`] and the order the
    /// result takes them in. Never takes every source it names whole; that is a [`Resolution::Pick`].
    Lines(Vec<PickedLines>),
    /// Text typed in the result pane. It lives in the result text.
    Edited,
    /// A conflict nobody has decided: the result pane shows every side in order, and the
    /// saved file conflict markers.
    Unresolved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Add `source` to the end of the region's pick, or remove it if present. Removing a
    /// conflict's last source leaves it unresolved.
    Toggle {
        region: RegionIx,
        source: Source,
    },
    /// Pick `lines` of `source`, counted from the region's first line of it, or turn them off
    /// when every one is picked. A pick of whole sources becomes their lines. Turning off a
    /// conflict's last line leaves it unresolved.
    ToggleLines {
        region: RegionIx,
        source: Source,
        lines: Range<usize>,
    },
    /// Pick `lines` of `source`, counted as [`Command::ToggleLines`] counts them, or turn them
    /// off. Lines that are so already change nothing.
    SetLines {
        region: RegionIx,
        source: Source,
        lines: Range<usize>,
        picked: bool,
    },
    /// Pick nothing: the region contributes no text.
    Clear {
        region: RegionIx,
    },
    /// Pick these sources in this order, each at most once.
    Pick {
        region: RegionIx,
        sources: Vec<Source>,
    },
    /// Pick these sources in every region `scope` names, as one step. Regions that already
    /// hold the pick stay as they are. A pick of one side in all regions takes the file itself
    /// from it too, as [`Command::PickFile`] does.
    PickAll {
        scope: PickScope,
        sources: Vec<Source>,
    },
    /// Take the file itself from `source`, left or right, in a selection whose
    /// [`FileChange`] is not `None`.
    PickFile {
        source: Source,
    },
    /// Patches the editor has already made to its text.
    Edit(EditBatch),
    Undo,
    Redo,
}

/// How much of a file's change a [`Purpose::Selection`] keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The file is as after the change.
    All,
    Part,
    /// The file is as before the change.
    Nothing,
}

/// The regions a [`Command::PickAll`] picks in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PickScope {
    /// Every unresolved conflict.
    Unresolved,
    /// Every region, so a single source gives that input's text byte for byte.
    All,
}

/// What a command changed, and whether regions merged or split.
///
/// The patches are sorted and non-overlapping, with offsets in the editor's text before any of
/// them, as in an [`EditBatch`]. For [`Command::Edit`] they are the line-ending corrections to
/// the text the user's edit left.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Applied {
    pub patches: Vec<TextPatch>,
    pub regions_changed: bool,
}

/// The text to save (spec §6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Every conflict is resolved: the result pane's text.
    Resolved(String),
    /// Some conflict is unresolved: the text with conflict markers in its place.
    Conflicted(String),
}

/// The line endings of the saved output (`docs/DESIGN.md` §E5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputEnding {
    /// Each region keeps its source's bytes (spec §4.1).
    #[default]
    Keep,
    /// Every line ends in base's dominant ending, else left's, else `\n`.
    Base,
    Lf,
    CrLf,
}

impl Output {
    /// The output with every line ending made `to`; unchanged without one.
    #[must_use]
    pub fn with_ending(self, to: Option<LineEnding>) -> Self {
        let Some(to) = to else {
            return self;
        };
        let convert = |text: String| match with_endings(&text, to) {
            Cow::Borrowed(_) => text,
            Cow::Owned(converted) => converted,
        };
        match self {
            Output::Resolved(text) => Output::Resolved(convert(text)),
            Output::Conflicted(text) => Output::Conflicted(convert(text)),
        }
    }

    #[must_use]
    pub fn is_resolved(&self) -> bool {
        matches!(self, Output::Resolved(_))
    }

    #[must_use]
    pub fn into_text(self) -> String {
        match self {
            Output::Resolved(text) | Output::Conflicted(text) => text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("no region {region}: the merge has {regions} regions")]
    NoRegion { region: RegionIx, regions: usize },
    #[error("the merge has no input {input:?}")]
    NoInput { input: Source },
    #[error("the region has lines 0..{available} of {input:?}, not {lines:?}")]
    NoLines { input: Source, lines: Range<usize>, available: usize },
    #[error("the file itself has no change to pick")]
    NoFileChange,
    #[error("input {input:?} is picked twice")]
    RepeatedInput { input: Source },
    #[error(transparent)]
    Edit(#[from] BatchError),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "{label_sides} side labels and {label_bases} base labels do not fit a merge of {sides} sides"
)]
pub struct LabelCountError {
    pub label_sides: usize,
    pub label_bases: usize,
    pub sides: usize,
}

/// A region's state, as history keeps it.
#[derive(Debug, Clone)]
struct Slot {
    region: Region,
    resolution: Resolution,
    len: usize,
}

/// Regions `at..at + before` become `after`. Running a splice moves the regions it replaces
/// into its inverse, so history keeps each region state once.
#[derive(Debug, Clone)]
struct Splice {
    at: usize,
    before: usize,
    after: Vec<Slot>,
}

/// A change to the text and the regions. History keeps the steps that undo and redo commands.
#[derive(Debug, Clone)]
struct Step {
    /// Sorted, with offsets in the text before the step.
    patches: Vec<TextPatch>,
    /// Sorted by `at`, with indices of the regions before the step.
    splices: Vec<Splice>,
    /// The side the file itself comes from after the step; none to leave it.
    file: Option<usize>,
}

/// What running a step did.
struct Ran {
    /// The step that takes the text, regions and file side back.
    inverse: Step,
    /// The step's own patches.
    patches: Vec<TextPatch>,
    regions_changed: bool,
}

#[derive(Debug, Clone)]
pub struct MergeDocument {
    inputs: Inputs,
    labels: Labels,
    options: MergeOptions,
    /// The hash of the alignment as [`MergeDocument::new_bounded`] made it.
    alignment: String,
    regions: Vec<Region>,
    /// The blocks each side moved from base, found once from the aligned regions.
    moves: Vec<SideMove>,
    /// The blocks both sides insert at different places, found once with the moves.
    duplicates: Vec<Duplicate>,
    resolutions: Vec<Resolution>,
    result: Rope,
    lengths: RegionLengths,
    /// Each region's lines, kept as steps patch it, so a region's lines cost O(log n).
    lines: RegionLines,
    marker_length: usize,
    typed_ending: LineEnding,
    /// The endings of the result's lines, kept as steps patch it.
    endings: EndingCounts,
    /// The side a selection's file itself comes from.
    file: usize,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The last command typed text without a newline, so typing on at its end joins its step.
    typing: bool,
}

impl MergeDocument {
    /// Align the inputs and start with every conflict unresolved and every other region
    /// automatic. A merge of empty inputs has one empty unchanged region.
    ///
    /// # Errors
    ///
    /// [`LabelCountError`] unless `labels` is empty or has one label per side and per base.
    pub fn new(
        inputs: Inputs,
        options: MergeOptions,
        labels: Labels,
    ) -> Result<Self, LabelCountError> {
        Self::new_bounded(inputs, options, labels, None)
    }

    /// [`MergeDocument::new`], aligned with `boundaries` when
    /// [`MergeOptions::syntax_boundaries`] is on.
    ///
    /// # Errors
    ///
    /// As [`MergeDocument::new`].
    pub fn new_bounded(
        inputs: Inputs,
        options: MergeOptions,
        labels: Labels,
        boundaries: Option<&dyn Boundaries>,
    ) -> Result<Self, LabelCountError> {
        let (sides, bases) = (inputs.sides().len(), inputs.bases().len());
        let fits = (labels.sides.len(), labels.bases.len()) == (sides, bases);
        if !fits && labels != Labels::none() {
            return Err(LabelCountError {
                label_sides: labels.sides.len(),
                label_bases: labels.bases.len(),
                sides,
            });
        }
        let Aligned { mut regions, word_merged } = align_bounded(
            &inputs,
            &options.alignment(),
            boundaries.filter(|_| options.syntax_boundaries),
        );
        if regions.is_empty() {
            regions.push(Region {
                kind: Kind::Unchanged,
                bases: vec![0..0; bases],
                sides: vec![0..0; sides],
            });
        }
        let resolutions: Vec<Resolution> = regions
            .iter()
            .map(|r| match r.kind {
                Kind::Conflict => Resolution::Unresolved,
                _ => Resolution::Auto,
            })
            .collect();
        let moves = side_moves(&inputs, &regions, &options.diff);
        let duplicates = duplicates(&inputs, &regions, &options.diff);
        let mut doc = Self {
            marker_length: marker_length(&inputs, options.marker_length),
            options,
            alignment: String::new(),
            typed_ending: typed_ending(&inputs.bases()[0], &inputs.sides()[0]),
            inputs,
            labels,
            regions,
            moves,
            duplicates,
            resolutions,
            result: Rope::new(),
            endings: EndingCounts::default(),
            lengths: RegionLengths::new(Vec::new()),
            lines: RegionLines::default(),
            file: RIGHT,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: false,
        };
        let mut result = RopeBuilder::new();
        let mut word_merged = word_merged.into_iter();
        let (lengths, lines): (Vec<usize>, Vec<LineCount>) = (0..doc.regions.len())
            .map(|r| {
                // align has merged each word-merged region's words; render would merge them again.
                let kept =
                    (doc.regions[r].kind == Kind::WordMerged).then(|| word_merged.next()).flatten();
                let text = kept.map_or_else(|| doc.render(r, &doc.resolutions[r]), Cow::Owned);
                result.append(&text);
                (text.len(), LineCount::of(&text))
            })
            .unzip();
        doc.alignment = alignment_hash(&doc.regions, lengths.iter().copied());
        doc.lengths = RegionLengths::new(lengths);
        doc.lines = RegionLines::new(lines);
        doc.result = result.finish();
        doc.endings = endings_in(&doc.result, 0..doc.result.len_bytes());
        Ok(doc)
    }

    #[must_use]
    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// The blocks each side moved from base, by input lines (spec §4.3). Edits leave them.
    #[must_use]
    pub fn moves(&self) -> &[SideMove] {
        &self.moves
    }

    /// The blocks both sides insert at different places, by input lines (spec §4.3).
    #[must_use]
    pub fn duplicates(&self) -> &[Duplicate] {
        &self.duplicates
    }

    /// The result lines of both copies, left's then right's, of each duplicate the result
    /// still holds twice: while the region holding each copy takes its side's text, by
    /// itself or picked alone.
    pub fn held_duplicates(&self) -> impl Iterator<Item = [Range<usize>; 2]> + '_ {
        self.duplicates.iter().filter_map(|d| {
            Some([self.copy_lines(LEFT, &d.left)?, self.copy_lines(RIGHT, &d.right)?])
        })
    }

    /// The result lines of `side`'s `lines` while the region holding them takes `side`'s
    /// text: automatically, or picked alone.
    fn copy_lines(&self, side: usize, lines: &Range<usize>) -> Option<Range<usize>> {
        let index = self.regions.partition_point(|r| r.sides[side].end <= lines.start);
        let region = self.regions.get(index)?;
        let takes_side = match &self.resolutions[index] {
            Resolution::Auto => region.kind == Kind::OneSide(side),
            Resolution::Pick(sources) => sources[..] == [Source::Side(side)],
            Resolution::Lines(_) | Resolution::Edited | Resolution::Unresolved => false,
        };
        takes_side.then(|| {
            let start = self.region_lines(RegionIx::new(index)).start.get() + lines.start
                - region.sides[side].start;
            start..start + lines.len()
        })
    }

    #[must_use]
    pub fn inputs(&self) -> &Inputs {
        &self.inputs
    }

    #[must_use]
    pub fn labels(&self) -> &Labels {
        &self.labels
    }

    /// Give each side the number of the copy of a divergent change that it shows, in the order
    /// of the sides.
    pub fn number_copies(&mut self, numbers: Vec<Option<usize>>) {
        self.labels.copy_numbers = numbers;
    }

    #[must_use]
    pub fn options(&self) -> &MergeOptions {
        &self.options
    }

    /// The options and the alignment the document started from. Commands leave it as it is.
    #[must_use]
    pub fn start(&self) -> Start {
        Start { options: self.options.clone(), alignment: self.alignment.clone() }
    }

    #[must_use]
    pub fn resolutions(&self) -> &[Resolution] {
        &self.resolutions
    }

    /// Whether `source` is in `region`'s pick: an explicit pick, or the side an automatic
    /// region takes (spec §4.4).
    #[must_use]
    pub fn is_picked(&self, region: RegionIx, source: Source) -> bool {
        self.current_pick(region.get()).is_some_and(|sources| sources.contains(&source))
    }

    /// The sources `region`'s text comes from, in order. An automatic region that takes one
    /// side's text counts as picking that side. `None` when no pick gives the text: an
    /// unchanged or word-merged region, an edit, or an unresolved conflict.
    fn current_pick(&self, region: usize) -> Option<Cow<'_, [Source]>> {
        match &self.resolutions[region] {
            Resolution::Pick(sources) => Some(Cow::Borrowed(sources)),
            Resolution::Auto => match self.regions[region].kind {
                Kind::OneSide(side) => Some(Cow::Owned(vec![Source::Side(side)])),
                Kind::AllSame => Some(Cow::Owned(vec![Source::Side(0)])),
                Kind::Unchanged | Kind::WordMerged | Kind::Conflict => None,
            },
            Resolution::Lines(_) | Resolution::Edited | Resolution::Unresolved => None,
        }
    }

    /// The lines `region`'s text takes from each source, in the normal form of
    /// [`crate::line_pick`]. A pick of whole sources, automatic or not, takes all their lines,
    /// in the pick's order.
    /// None for a region no source gives the text of: an unchanged or word-merged region, an
    /// edit, or an unresolved conflict.
    ///
    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn line_selection(&self, region: RegionIx) -> Vec<PickedLines> {
        let region = region.get();
        if let Resolution::Lines(selection) = &self.resolutions[region] {
            return selection.clone();
        }
        self.current_pick(region)
            .unwrap_or_default()
            .iter()
            .map(|&source| PickedLines::new(source, 0..self.line_count_of(region, source)))
            .filter(|p| !p.lines.is_empty())
            .collect()
    }

    /// The lines `source` has in `region`.
    fn line_count_of(&self, region: usize, source: Source) -> usize {
        let r = &self.regions[region];
        match source {
            Source::Side(i) => r.sides[i].len(),
            Source::Base(i) => r.bases[i].len(),
        }
    }

    /// The marker length in use: the requested one, grown past marker-like input lines.
    #[must_use]
    pub fn marker_length(&self) -> usize {
        self.marker_length
    }

    /// The ending a newline typed into the result takes (spec §4.1).
    #[must_use]
    pub fn typed_ending(&self) -> LineEnding {
        self.typed_ending
    }

    /// # Errors
    ///
    /// [`CommandError`] for a region or input the merge does not have. The document is then
    /// unchanged.
    pub fn apply(&mut self, command: Command) -> Result<Applied, CommandError> {
        match command {
            Command::Toggle { region, source } => {
                self.check_region(region)?;
                self.check_input(source)?;
                let region = region.get();
                let picked = match self.current_pick(region) {
                    Some(sources) if sources.contains(&source) => {
                        sources.iter().copied().filter(|&s| s != source).collect()
                    }
                    Some(sources) => [&*sources, &[source]].concat(),
                    None => vec![source],
                };
                // A conflict never resolves to nothing by a toggle: Clear does that.
                let resolution = if picked.is_empty() && self.regions[region].kind == Kind::Conflict
                {
                    Resolution::Unresolved
                } else {
                    Resolution::Pick(picked)
                };
                Ok(self.resolve(region, resolution))
            }
            Command::ToggleLines { region, source, lines } => {
                self.check_lines(region, source, &lines)?;
                let selection = toggle(&self.line_selection(region), source, &lines);
                Ok(self.resolve(region.get(), self.lines_resolution(region.get(), selection)))
            }
            Command::SetLines { region, source, lines, picked } => {
                self.check_lines(region, source, &lines)?;
                let before = self.line_selection(region);
                let selection = set(&before, source, &lines, picked);
                if selection == before {
                    return Ok(Applied::default());
                }
                Ok(self.resolve(region.get(), self.lines_resolution(region.get(), selection)))
            }
            Command::Clear { region } => {
                self.check_region(region)?;
                Ok(self.resolve(region.get(), Resolution::Pick(Vec::new())))
            }
            Command::Pick { region, sources } => {
                self.check_region(region)?;
                self.check_pick(&sources)?;
                Ok(self.resolve(region.get(), Resolution::Pick(sources)))
            }
            Command::PickAll { scope, sources } => {
                self.check_pick(&sources)?;
                let regions: Vec<usize> = (0..self.regions.len())
                    .filter(|&r| match scope {
                        PickScope::Unresolved => self.resolutions[r] == Resolution::Unresolved,
                        PickScope::All => self.current_pick(r).as_deref() != Some(&sources),
                    })
                    .collect();
                let file = match (scope, &*sources) {
                    (PickScope::All, &[Source::Side(side)]) => self.file_step(side),
                    _ => None,
                };
                let picks = regions.into_iter().map(|r| (r, Resolution::Pick(sources.clone())));
                Ok(self.resolve_all(picks, file))
            }
            Command::PickFile { source } => {
                if self.file_change() == FileChange::None {
                    return Err(CommandError::NoFileChange);
                }
                self.check_input(source)?;
                let Source::Side(side) = source else {
                    return Err(CommandError::NoInput { input: source });
                };
                Ok(self.resolve_all([], self.file_step(side)))
            }
            Command::Edit(batch) => self.edit(batch),
            Command::Undo => Ok(self.replay(History::Undo)),
            Command::Redo => Ok(self.replay(History::Redo)),
        }
    }

    fn check_region(&self, region: RegionIx) -> Result<(), CommandError> {
        let regions = self.regions.len();
        (region.get() < regions).then_some(()).ok_or(CommandError::NoRegion { region, regions })
    }

    /// `lines` are lines of `source` in `region`, at least one.
    fn check_lines(
        &self,
        region: RegionIx,
        source: Source,
        lines: &Range<usize>,
    ) -> Result<(), CommandError> {
        self.check_region(region)?;
        self.check_input(source)?;
        let available = self.line_count_of(region.get(), source);
        if lines.is_empty() || lines.end > available {
            return Err(CommandError::NoLines { input: source, lines: lines.clone(), available });
        }
        Ok(())
    }

    /// The resolution that takes the lines of `selection` in `region`: in their order, or in a
    /// [`Purpose::Selection`] the removals dropped, then the additions kept.
    fn lines_resolution(&self, region: usize, selection: Vec<PickedLines>) -> Resolution {
        let selecting = matches!(self.options.purpose, Purpose::Selection { .. });
        let selection = if selecting { in_line_order(selection) } else { selection };
        if selection.is_empty() {
            let r = &self.regions[region];
            // As with a toggle, a conflict never resolves to nothing: Clear does that.
            return if r.kind == Kind::Conflict {
                Resolution::Unresolved
            } else {
                // A side without lines is whole with none picked.
                let whole = [LEFT, RIGHT].into_iter().find(|&side| r.sides[side].is_empty());
                let whole = whole.filter(|_| selecting).map(Source::Side);
                Resolution::Pick(whole.into_iter().collect())
            };
        }
        whole_sources(&selection, |source| self.line_count_of(region, source))
            .map_or(Resolution::Lines(selection), Resolution::Pick)
    }

    /// Every source of a pick is an input of the merge, and none comes twice.
    fn check_pick(&self, sources: &[Source]) -> Result<(), CommandError> {
        for (n, &source) in sources.iter().enumerate() {
            self.check_input(source)?;
            if sources[..n].contains(&source) {
                return Err(CommandError::RepeatedInput { input: source });
            }
        }
        Ok(())
    }

    fn check_input(&self, input: Source) -> Result<(), CommandError> {
        let exists = match input {
            Source::Side(i) => i < self.inputs.sides().len(),
            Source::Base(i) => i < self.inputs.bases().len(),
        };
        exists.then_some(()).ok_or(CommandError::NoInput { input })
    }

    /// Give `region` a new resolution and its text.
    fn resolve(&mut self, region: usize, resolution: Resolution) -> Applied {
        self.resolve_all([(region, resolution)], None)
    }

    fn file_change(&self) -> FileChange {
        match self.options.purpose {
            Purpose::Merge => FileChange::None,
            Purpose::Selection { file } => file,
        }
    }

    /// What a step to take the file itself from `side` sets; none when it does, or has no
    /// change.
    fn file_step(&self, side: usize) -> Option<usize> {
        (self.file_change() != FileChange::None && self.file != side).then_some(side)
    }

    /// Whether a selection keeps the change to the file itself; none without one.
    #[must_use]
    pub fn file_kept(&self) -> Option<bool> {
        (self.file_change() != FileChange::None).then_some(self.file == RIGHT)
    }

    /// Whether the result is executable, in a selection that chooses it.
    #[must_use]
    pub fn executable(&self) -> Option<bool> {
        match self.file_change() {
            FileChange::None | FileChange::Whole => None,
            FileChange::Executable => Some(self.file == RIGHT),
            FileChange::Plain => Some(self.file == LEFT),
        }
    }

    /// Give each region its new resolution and text, and take the file itself from side `file`,
    /// as one step. The regions come in order; none and no side, no step.
    fn resolve_all(
        &mut self,
        resolutions: impl IntoIterator<Item = (usize, Resolution)>,
        file: Option<usize>,
    ) -> Applied {
        let (patches, splices): (Vec<_>, Vec<_>) = resolutions
            .into_iter()
            .map(|(region, resolution)| {
                let text = self.render(region, &resolution).into_owned();
                let after =
                    Slot { region: self.regions[region].clone(), resolution, len: text.len() };
                let patch = TextPatch { range: self.bytes_of(region), text };
                let splice = Splice { at: region, before: 1, after: vec![after] };
                (patch, splice)
            })
            .unzip();
        if splices.is_empty() && file.is_none() {
            return Applied::default();
        }
        self.commit(Step { patches, splices, file }, false)
    }

    /// Fold an edit the editor has made into the regions (spec §4.5). Newlines in inserted text
    /// take the typed ending; the returned patches make that change in the editor.
    fn edit(&mut self, batch: EditBatch) -> Result<Applied, CommandError> {
        let Some(prepared) = prepare(&self.result, batch, self.typed_ending)? else {
            return Ok(Applied::default());
        };
        let step = Step {
            splices: self.edit_splices(&prepared.patches),
            patches: prepared.patches,
            file: None,
        };
        let regions_changed = self.commit(step, prepared.typing).regions_changed;
        Ok(Applied { patches: prepared.corrections, regions_changed })
    }

    /// One splice for each run of regions the patches touch, turning it into one edited region.
    fn edit_splices(&self, patches: &[TextPatch]) -> Vec<Splice> {
        // Each run of regions, with the bytes its patches insert and remove.
        let mut runs: Vec<(Range<usize>, usize, usize)> = Vec::new();
        for p in patches {
            let touched = self.touched(&p.range);
            match runs.last_mut() {
                Some((run, inserted, removed)) if touched.start < run.end => {
                    run.end = run.end.max(touched.end);
                    *inserted += p.text.len();
                    *removed += p.range.len();
                }
                _ => runs.push((touched, p.text.len(), p.range.len())),
            }
        }
        runs.into_iter()
            .map(|(run, inserted, removed)| {
                let bytes = self.bytes_of(run.start).start..self.bytes_of(run.end - 1).end;
                Splice {
                    at: run.start,
                    before: run.len(),
                    after: vec![Slot {
                        region: merged(&self.regions[run]),
                        resolution: Resolution::Edited,
                        len: bytes.len() + inserted - removed,
                    }],
                }
            })
            .collect()
    }

    /// The regions an edit of `range` changes: those holding its bytes, or for an insertion, the
    /// one that takes the text (spec §4.5).
    fn touched(&self, range: &Range<usize>) -> Range<usize> {
        if range.is_empty() {
            let r = self.insertion_region(range.start);
            r..r + 1
        } else {
            self.region_of(range.start)..self.region_of(range.end - 1) + 1
        }
    }

    /// Text inserted mid-line joins the region the line's earlier bytes belong to. At a line
    /// start it goes to the first empty region there, otherwise to the region after.
    fn insertion_region(&self, offset: usize) -> usize {
        if offset > 0 && self.result.byte(offset - 1) != b'\n' {
            return self.region_of(offset - 1);
        }
        let next = self.lengths.first_starting_from(offset);
        let empty_here = next < self.regions.len()
            && self.lengths.len(next) == 0
            && self.lengths.start(next) == offset;
        if empty_here { next } else { self.region_of(offset) }
    }

    /// Make a new step and record its inverse for undo. Typing on at the end of typed text
    /// joins the step before.
    fn commit(&mut self, step: Step, typing: bool) -> Applied {
        let start = step.patches.first().map(|p| p.range.start);
        let Ran { inverse: undo, patches, regions_changed } = self.run(step);
        self.redo.clear();
        let joined = match self.undo.last_mut() {
            Some(top) if typing && self.typing => {
                (start.is_some() && caret_after(&top.patches) == start).then(|| {
                    top.patches[0].range.end = undo.patches[0].range.end;
                    top.splices[0].before = undo.splices[0].before;
                })
            }
            _ => None,
        };
        if joined.is_none() {
            self.undo.push(undo);
        }
        self.typing = typing;
        Applied { patches, regions_changed }
    }

    /// Undo or redo one step, recording its inverse on the other stack.
    fn replay(&mut self, direction: History) -> Applied {
        self.typing = false;
        let from = match direction {
            History::Undo => &mut self.undo,
            History::Redo => &mut self.redo,
        };
        let Some(step) = from.pop() else {
            return Applied::default();
        };
        let Ran { inverse, patches, regions_changed } = self.run(step);
        match direction {
            History::Undo => self.redo.push(inverse),
            History::Redo => self.undo.push(inverse),
        }
        Applied { patches, regions_changed }
    }

    /// Patch the text and splice the regions, moving the regions each splice replaces into
    /// the inverse step.
    fn run(&mut self, step: Step) -> Ran {
        let Step { patches, splices, file } = step;
        let inverse_patches = inverse(&patches, &self.result);
        let inverse_file = file.map(|_| self.file);
        self.file = file.unwrap_or(self.file);
        // Last patch first, so each one's offsets hold. A patch changes the endings of the
        // newlines it removes and inserts, and of the newline just after it, whose `\r` it
        // may add or take away.
        for patch in patches.iter().rev() {
            let reach = |end: usize, text: &Rope| (end + 1).min(text.len_bytes());
            let before =
                endings_in(&self.result, patch.range.start..reach(patch.range.end, &self.result));
            apply(&mut self.result, std::slice::from_ref(patch));
            let inserted = patch.range.start + patch.text.len();
            let after = endings_in(&self.result, patch.range.start..reach(inserted, &self.result));
            self.endings.lf = self.endings.lf - before.lf + after.lf;
            self.endings.crlf = self.endings.crlf - before.crlf + after.crlf;
        }
        // Each splice's start and region counts before and after it.
        let shapes: Vec<(usize, usize, usize)> =
            splices.iter().map(|s| (s.at, s.before, s.after.len())).collect();
        let mut regions_changed = false;
        let mut replaced = Vec::with_capacity(splices.len());
        for Splice { at, before, after } in splices.into_iter().rev() {
            let range = at..at + before;
            let lens: Vec<usize> = after.iter().map(|x| x.len).collect();
            let (regions, resolutions): (Vec<_>, Vec<_>) =
                after.into_iter().map(|x| (x.region, x.resolution)).unzip();
            let out: Vec<Slot> = self
                .regions
                .splice(range.clone(), regions)
                .zip(self.resolutions.splice(range.clone(), resolutions))
                .zip(range.clone())
                .map(|((region, resolution), r)| Slot {
                    region,
                    resolution,
                    len: self.lengths.len(r),
                })
                .collect();
            replaced.push(out);
            if before == lens.len() {
                for (region, len) in range.zip(lens) {
                    self.lengths.set(region, len);
                }
            } else {
                regions_changed = true;
                self.lines.splice(range.clone(), lens.iter().map(|_| LineCount::default()));
                self.lengths.splice(range, lens);
            }
        }
        // Count the lines of each region the splices wrote, now that every length holds. A
        // splice's regions move by the count change of the splices before it.
        let mut shift = 0_isize;
        for &(at, before, after) in &shapes {
            let start = at.strict_add_signed(shift);
            for region in start..start + after {
                let bytes = self.bytes_of(region);
                self.lines.set(region, LineCount::in_rope(&self.result, bytes));
            }
            shift += after.cast_signed() - before.cast_signed();
        }
        let ats = starts_after(shapes.iter().map(|&(at, before, after)| (at..at + before, after)));
        let inverse_splices = shapes
            .iter()
            .zip(ats)
            .zip(replaced.into_iter().rev())
            .map(|((&(_, _, after), at), out)| Splice { at, before: after, after: out })
            .collect();
        Ran {
            inverse: Step {
                patches: inverse_patches,
                splices: inverse_splices,
                file: inverse_file,
            },
            patches,
            regions_changed,
        }
    }

    fn region_text(&self, region: usize) -> String {
        let bytes = self.bytes_of(region);
        self.result.byte_slice(bytes).to_string()
    }

    /// A region's text under `resolution`. An edited region's text is whatever it holds. Text
    /// taken whole from one input borrows it.
    fn render(&self, region: usize, resolution: &Resolution) -> Cow<'_, str> {
        let r = &self.regions[region];
        match resolution {
            // A conflict never holds `Auto`; were it to, it would show its markers.
            Resolution::Auto => auto_text(&self.inputs, r, self.options.same_change)
                .unwrap_or_else(|| {
                    self.markers(r, |source| self.source_text(r, source).into(), false).into()
                }),
            Resolution::Pick(sources) => self.pick_text(r, sources),
            Resolution::Lines(selection) => self.joined_text(self.line_texts(r, selection)),
            Resolution::Edited => self.region_text(region).into(),
            Resolution::Unresolved => self.pick_text(r, &self.sides()),
        }
    }

    /// Every side, in order: what an unresolved conflict shows.
    fn sides(&self) -> Vec<Source> {
        (0..self.inputs.sides().len()).map(Source::Side).collect()
    }

    fn pick_text(&self, region: &Region, sources: &[Source]) -> Cow<'_, str> {
        self.joined_text(self.source_texts(region, sources))
    }

    /// Each source's text in `region`.
    fn source_texts<'s, 'r>(
        &'s self,
        region: &'r Region,
        sources: &'r [Source],
    ) -> impl Iterator<Item = (Source, &'s str)> + use<'s, 'r> {
        sources.iter().map(move |&source| (source, self.source_text(region, source)))
    }

    /// The text of each run of picked lines in `region`.
    fn line_texts<'s, 'r>(
        &'s self,
        region: &'r Region,
        selection: &'r [PickedLines],
    ) -> impl Iterator<Item = (Source, &'s str)> + use<'s, 'r> {
        selection.iter().map(move |p| {
            let start = match p.source {
                Source::Side(i) => region.sides[i].start,
                Source::Base(i) => region.bases[i].start,
            };
            let lines = start + p.lines.start..start + p.lines.end;
            (p.source, self.inputs.text(p.source).span(lines))
        })
    }

    fn joined_text<'a>(&self, texts: impl Iterator<Item = (Source, &'a str)>) -> Cow<'a, str> {
        match self.pieces(texts).as_slice() {
            [] => Cow::Borrowed(""),
            &[(_, text, _)] => Cow::Borrowed(text),
            pieces => pieces.iter().flat_map(|&(_, text, joint)| [text, joint]).collect(),
        }
    }

    /// The texts that are not empty, each with the newline joining it to the next: the typed
    /// ending when it lacks one and another text follows, otherwise none.
    fn pieces<'a>(
        &self,
        texts: impl Iterator<Item = (Source, &'a str)>,
    ) -> Vec<(Source, &'a str, &'static str)> {
        let texts: Vec<(Source, &str)> = texts.filter(|(_, t)| !t.is_empty()).collect();
        let ending = self.typed_ending.as_str();
        let last = texts.len().saturating_sub(1);
        texts
            .into_iter()
            .enumerate()
            .map(|(n, (source, t))| {
                let joined = n < last && !t.ends_with('\n');
                (source, t, if joined { ending } else { "" })
            })
            .collect()
    }

    fn source_text(&self, region: &Region, source: Source) -> &str {
        let lines = match source {
            Source::Side(i) => region.sides[i].clone(),
            Source::Base(i) => region.bases[i].clone(),
        };
        self.inputs.text(source).span(lines)
    }

    /// Conflict markers around each source's `text`: git's diff3 or merge style for two
    /// sides, by the options' marker style; jj's snapshot style, holding every input, for
    /// more. `region` spans the lines the markers cover. `at_end`: no text follows the
    /// markers in the output.
    ///
    /// A section whose last line has no newline gets one, so the next marker starts on its
    /// own line. Under git semantics only that section takes it, as git writes. Under jj
    /// semantics, at the end of the output, every section takes one and the end marker none,
    /// as jj writes, so jj reads each term back whole.
    fn markers<'a>(
        &self,
        region: &Region,
        text: impl Fn(Source) -> Cow<'a, str>,
        at_end: bool,
    ) -> String {
        let eol = marker_ending(&self.inputs, region).as_str();
        let line = |marker: &MarkerLine<'_>| marker.render(self.marker_length);
        let MarkerLines { start, sections, end } = self.marker_lines();
        let start = start.as_ref().map(line);
        let end = line(&end);
        let texts: Vec<(String, Cow<'a, str>)> =
            sections.iter().map(|(marker, source)| (line(marker), text(*source))).collect();
        let unbroken = |text: &str| !text.is_empty() && !text.ends_with('\n');
        let spread = at_end
            && self.options.semantics == Semantics::Jj
            && texts.iter().any(|(_, text)| unbroken(text));
        let mut out = String::new();
        if let Some(start) = start {
            out.extend([start.as_str(), eol]);
        }
        for (marker, text) in &texts {
            let ending = if spread || unbroken(text) { eol } else { "" };
            out.extend([marker.as_str(), eol, text, ending]);
        }
        out.extend([end.as_str(), if spread { "" } else { eol }]);
        out
    }

    /// The marker lines of a conflict, without their endings: git's diff3 or merge style
    /// for two sides, jj's snapshot style for more.
    fn marker_lines(&self) -> MarkerLines<'_> {
        // A label the output encoding cannot hold is left out, so the save can encode.
        let encoding = self.output_encoding();
        let given = |source: Source| {
            let (labels, i) = match source {
                Source::Side(i) => (&self.labels.sides, i),
                Source::Base(i) => (&self.labels.bases, i),
            };
            label(labels, i, encoding).map(Cow::Borrowed)
        };
        let line = |c: char, label: Option<Cow<'static, str>>| MarkerLine { c, label };
        if self.inputs.is_three_way() {
            let section =
                |c: char, source: Source| (MarkerLine { c, label: given(source) }, source);
            let base = (self.options.marker_style == MarkerStyle::Diff3)
                .then(|| section('|', Source::Base(0)));
            let sections = std::iter::once(section('<', Source::Side(0)))
                .chain(base)
                .chain(std::iter::once((line('=', None), Source::Side(1))))
                .collect();
            let end = MarkerLine { c: '>', label: given(Source::Side(1)) };
            MarkerLines { start: None, sections, end }
        } else {
            let term = |c: char, kind: &str, i: usize, source: Source| {
                let name =
                    given(source).unwrap_or_else(|| Cow::Owned(format!("{kind} #{}", i + 1)));
                (MarkerLine { c, label: Some(name) }, source)
            };
            let sections = (0..self.inputs.sides().len())
                .flat_map(|i| {
                    let side = term('+', "side", i, Source::Side(i));
                    let base = (i < self.inputs.bases().len())
                        .then(|| term('-', "base", i, Source::Base(i)));
                    std::iter::once(side).chain(base)
                })
                .collect();
            MarkerLines {
                start: Some(line('<', Some(Cow::Borrowed("conflict")))),
                sections,
                end: line('>', Some(Cow::Borrowed("conflict ends"))),
            }
        }
    }

    /// The bytes the conflict markers take, their line endings included, when every
    /// conflict is unresolved in markers of its own: at most what any output writes for
    /// markers, since jj's semantics join neighbouring conflicts under one set. Counted
    /// without building a marker, whose width grows with the inputs' longest marker-like
    /// line (spec §4.4).
    #[must_use]
    pub fn marker_bytes(&self) -> u64 {
        let MarkerLines { start, sections, end } = self.marker_lines();
        let lines: Vec<&MarkerLine<'_>> =
            start.iter().chain(sections.iter().map(|(line, _)| line)).chain([&end]).collect();
        let width: u64 = lines.iter().map(|line| line.len(self.marker_length)).sum();
        self.regions
            .iter()
            .filter(|region| region.kind == Kind::Conflict)
            .map(|region| {
                let eol = marker_ending(&self.inputs, region).as_str().len() as u64;
                width + eol * lines.len() as u64
            })
            .sum()
    }

    /// The result pane's text: every region's text in order.
    #[must_use]
    pub fn text(&self) -> String {
        self.result.to_string()
    }

    /// The result pane's text in place, for reading without a copy.
    #[must_use]
    pub fn text_slice(&self) -> RopeSlice<'_> {
        self.result.slice(..)
    }

    /// The document as it stands, without its undo and redo history, for another thread to
    /// build its output from. The texts and the result share their nodes, so the copy costs
    /// O(regions): 0.9 ms at 1M lines.
    #[must_use]
    pub fn snapshot(&self) -> Self {
        Self {
            inputs: self.inputs.clone(),
            labels: self.labels.clone(),
            options: self.options.clone(),
            alignment: self.alignment.clone(),
            regions: self.regions.clone(),
            moves: self.moves.clone(),
            duplicates: self.duplicates.clone(),
            resolutions: self.resolutions.clone(),
            result: self.result.clone(),
            lengths: self.lengths.clone(),
            lines: self.lines.clone(),
            marker_length: self.marker_length,
            typed_ending: self.typed_ending,
            endings: self.endings,
            file: self.file,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: false,
        }
    }

    /// The bytes each source's text fills in a picked or unresolved region, in order, or each
    /// run of picked lines. A newline joining a piece to the next belongs to the first.
    /// Sources without text get none. Automatic and edited regions have none.
    ///
    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn blocks(&self, region: RegionIx) -> Vec<(Source, Range<usize>)> {
        let region = region.get();
        let r = &self.regions[region];
        let sides;
        let pieces = match &self.resolutions[region] {
            Resolution::Pick(sources) => self.pieces(self.source_texts(r, sources)),
            Resolution::Unresolved => {
                sides = self.sides();
                self.pieces(self.source_texts(r, &sides))
            }
            Resolution::Lines(selection) => self.pieces(self.line_texts(r, selection)),
            Resolution::Auto | Resolution::Edited => return Vec::new(),
        };
        let mut at = self.bytes_of(region).start;
        pieces
            .into_iter()
            .map(|(source, text, joint)| {
                let start = at;
                at += text.len() + joint.len();
                (source, start..at)
            })
            .collect()
    }

    /// The encoding the output is written in: a merge's by [`output_encoding`]. A selection
    /// takes the encoding after the changes, or the one before them once every change is
    /// dropped, so each whole file goes out byte for byte. A part of a file the changes empty
    /// keeps its encoding.
    #[must_use]
    pub fn output_encoding(&self) -> Encoding {
        let sides = self.inputs.sides();
        match self.options.purpose {
            Purpose::Merge => output_encoding(&self.inputs.bases()[0], &sides[LEFT]),
            Purpose::Selection { .. } => {
                let holds = |side: usize| self.result == sides[side].content();
                let before = !holds(RIGHT) && (holds(LEFT) || sides[RIGHT].content().is_empty());
                sides[if before { LEFT } else { RIGHT }].encoding().written()
            }
        }
    }

    /// The text to save.
    #[must_use]
    pub fn output(&self) -> Output {
        if !self.resolutions.contains(&Resolution::Unresolved) {
            return Output::Resolved(self.text());
        }
        // The last region that writes text: markers always do.
        let last = self.resolutions.iter().enumerate().rposition(|(region, resolution)| {
            *resolution == Resolution::Unresolved || !self.bytes_of(region).is_empty()
        });
        let mut text = String::new();
        let mut at = 0;
        for run in self.marked_runs() {
            text.extend((at..run.start).map(|region| self.region_text(region)));
            let at_end = last.is_some_and(|last| last < run.end);
            text.push_str(&self.markers(
                &self.span(run.clone()),
                |source| self.run_text(run.clone(), source),
                at_end,
            ));
            at = run.end;
        }
        text.extend((at..self.regions.len()).map(|region| self.region_text(region)));
        Output::Conflicted(text)
    }

    /// The regions each set of saved markers spans, in order, one run per unresolved
    /// conflict or group of them. Under git semantics a run is one conflict. Under jj
    /// semantics it takes in every changed region next to the conflict: the pieces
    /// refinement split off one hunk of jj's diff. Markers over the whole hunk let jj read
    /// each term back as it is; jj reads text outside markers into every term, the base
    /// included.
    fn marked_runs(&self) -> Vec<Range<usize>> {
        let changed = |region: usize| self.regions[region].kind != Kind::Unchanged;
        let jj = self.options.semantics == Semantics::Jj;
        let mut runs: Vec<Range<usize>> = Vec::new();
        for (region, resolution) in self.resolutions.iter().enumerate() {
            let covered = runs.last().is_some_and(|run| run.contains(&region));
            if *resolution != Resolution::Unresolved || covered {
                continue;
            }
            let (mut start, mut end) = (region, region + 1);
            if jj {
                while start > 0 && changed(start - 1) {
                    start -= 1;
                }
                while end < self.regions.len() && changed(end) {
                    end += 1;
                }
            }
            runs.push(start..end);
        }
        runs
    }

    /// One region covering the lines of the regions in `run`.
    fn span(&self, run: Range<usize>) -> Region {
        let (first, last) = (&self.regions[run.start], &self.regions[run.end - 1]);
        let join = |a: &[Range<usize>], b: &[Range<usize>]| {
            a.iter().zip(b).map(|(a, b)| a.start..b.end).collect()
        };
        Region {
            kind: Kind::Conflict,
            bases: join(&first.bases, &last.bases),
            sides: join(&first.sides, &last.sides),
        }
    }

    /// Whether a region in a marked run writes each source's own text into that source's
    /// section: an unresolved conflict, or a region whose text every side holds. Any other
    /// region is resolved text, which every section takes.
    fn keeps_sources(&self, region: usize) -> bool {
        if self.resolutions[region] == Resolution::Unresolved {
            return true;
        }
        let r = &self.regions[region];
        let text = self.region_text(region);
        (0..r.sides.len()).all(|side| self.source_text(r, Source::Side(side)) == text)
    }

    /// The text of `source`'s section in markers over `run`.
    fn run_text(&self, run: Range<usize>, source: Source) -> Cow<'_, str> {
        let piece = |region: usize| -> Cow<'_, str> {
            if self.keeps_sources(region) {
                self.source_text(&self.regions[region], source).into()
            } else {
                self.region_text(region).into()
            }
        };
        if run.len() == 1 {
            return piece(run.start);
        }
        Cow::Owned(run.map(piece).collect())
    }

    /// The text to save with its line endings made as `ending` says.
    #[must_use]
    pub fn output_with(&self, ending: OutputEnding) -> Output {
        let to = match ending {
            OutputEnding::Keep => None,
            OutputEnding::Base => Some(self.typed_ending),
            OutputEnding::Lf => Some(LineEnding::Lf),
            OutputEnding::CrLf => Some(LineEnding::CrLf),
        };
        self.output().with_ending(to)
    }

    /// The endings [`MergeDocument::output_with`] holds under `ending`, without building it.
    #[must_use]
    pub fn saved_endings(&self, ending: OutputEnding) -> LineEndings {
        let to = match ending {
            OutputEnding::Keep => return self.output_endings(),
            OutputEnding::Base => self.typed_ending,
            OutputEnding::Lf => LineEnding::Lf,
            OutputEnding::CrLf => LineEnding::CrLf,
        };
        match (self.output_endings(), to) {
            (LineEndings::None, _) => LineEndings::None,
            (_, LineEnding::Lf) => LineEndings::Lf,
            (_, LineEnding::CrLf) => LineEndings::CrLf,
        }
    }

    /// The endings [`MergeDocument::output`] holds, without building it: the result's, and
    /// for each unresolved conflict, its markers' and base sections'. Its sides' lines are
    /// already in the result.
    #[must_use]
    pub fn output_endings(&self) -> LineEndings {
        let (mut lf, mut crlf) = (self.endings.lf > 0, self.endings.crlf > 0);
        let three_way = self.inputs.is_three_way();
        let bases = if three_way && self.options.marker_style == MarkerStyle::Merge {
            0
        } else {
            self.inputs.bases().len()
        };
        for run in self.marked_runs() {
            if lf && crlf {
                break;
            }
            match marker_ending(&self.inputs, &self.span(run.clone())) {
                LineEnding::Lf => lf = true,
                LineEnding::CrLf => crlf = true,
            }
            // Resolved text in a base section is in the result already.
            for region in run.filter(|&region| self.keeps_sources(region)) {
                for base in 0..bases {
                    let text = self.source_text(&self.regions[region], Source::Base(base));
                    let counts = EndingCounts::of(text.as_bytes(), None);
                    lf |= counts.lf > 0;
                    crlf |= counts.crlf > 0;
                }
            }
        }
        LineEndings::from_presence(lf, crlf)
    }

    /// The region whose text holds byte `offset`. Empty regions hold no bytes. At the end of
    /// the text, the last region.
    ///
    /// # Panics
    ///
    /// If `offset` is past the end of the text.
    #[must_use]
    pub fn region_at_byte(&self, offset: ByteOffset) -> RegionIx {
        RegionIx::new(self.region_of(offset.get()))
    }

    /// [`Self::region_at_byte`] for an offset held across commands: none past the end of the
    /// text.
    #[must_use]
    pub fn region_at(&self, offset: ByteOffset) -> Option<RegionIx> {
        (offset.get() <= self.lengths.total()).then(|| self.region_at_byte(offset))
    }

    fn region_of(&self, offset: usize) -> usize {
        let total = self.lengths.total();
        // An offset past the end is a caller's bug, as with slice indexing.
        assert!(offset <= total, "byte {offset} is past the end of the result ({total} bytes)");
        self.lengths.containing(offset).unwrap_or(self.regions.len() - 1)
    }

    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn region(&self, region: RegionIx) -> &Region {
        &self.regions[region.get()]
    }

    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn resolution(&self, region: RegionIx) -> &Resolution {
        &self.resolutions[region.get()]
    }

    /// Every region's index, in order.
    pub fn region_ixs(
        &self,
    ) -> impl DoubleEndedIterator<Item = RegionIx> + ExactSizeIterator + use<> {
        (0..self.regions.len()).map(RegionIx::new)
    }

    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn region_bytes(&self, region: RegionIx) -> Range<usize> {
        self.bytes_of(region.get())
    }

    /// The offset `region` starts at.
    ///
    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn region_start(&self, region: RegionIx) -> ByteOffset {
        ByteOffset::new(self.lengths.start(region.get()))
    }

    fn bytes_of(&self, region: usize) -> Range<usize> {
        let start = self.lengths.start(region);
        start..start + self.lengths.len(region)
    }

    /// The line holding byte `offset`. Only `\n` ends a line.
    ///
    /// # Panics
    ///
    /// If `offset` is past the end of the text.
    #[must_use]
    pub fn line_of_byte(&self, offset: ByteOffset) -> Line {
        Line::new(self.result.byte_to_line(offset.get()))
    }

    /// The lines of `region` in the result: from the line its first byte is on to the line
    /// after its last byte. A region without text has none, at the line it would start on.
    /// Costs O(log n) in the regions.
    ///
    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn region_lines(&self, region: RegionIx) -> Range<Line> {
        let range = self.lines.of(region.get());
        Line::new(range.start)..Line::new(range.end)
    }

    /// The conflicts still unresolved: what a save writes as markers.
    #[must_use]
    pub fn unresolved(&self) -> usize {
        self.resolutions.iter().filter(|r| **r == Resolution::Unresolved).count()
    }

    /// How many changes the result keeps some part of: the regions that differ between the
    /// inputs and whose text is not left's, the file before the changes in a
    /// [`Purpose::Selection`], and the change to the file itself.
    #[must_use]
    pub fn kept(&self) -> usize {
        self.regions
            .iter()
            .enumerate()
            .filter(|(index, region)| {
                region.kind != Kind::Unchanged
                    && self.result.byte_slice(self.bytes_of(*index))
                        != self.source_text(region, Source::Side(LEFT))
            })
            .count()
            + usize::from(self.file_kept() == Some(true))
    }

    /// How much of a [`Purpose::Selection`]'s change the result keeps, the change to the file
    /// itself and edits of unchanged lines included.
    #[must_use]
    pub fn kept_whole(&self) -> Kept {
        let holds = |side: usize| {
            self.file_kept().is_none_or(|_| self.file == side)
                && self.regions.iter().enumerate().all(|(index, region)| {
                    self.result.byte_slice(self.bytes_of(index))
                        == self.source_text(region, Source::Side(side))
                })
        };
        if holds(RIGHT) {
            Kept::All
        } else if holds(LEFT) {
            Kept::Nothing
        } else {
            Kept::Part
        }
    }

    /// Whether line picks keep a part of `region`'s change in a [`Purpose::Selection`]: its
    /// text is neither side's whole.
    ///
    /// # Panics
    ///
    /// If the region does not exist.
    #[must_use]
    pub fn is_kept_in_part(&self, region: RegionIx) -> bool {
        matches!(self.options.purpose, Purpose::Selection { .. })
            && match &self.resolutions[region.get()] {
                Resolution::Lines(_) => true,
                Resolution::Pick(sources) => sources.len() != 1,
                Resolution::Auto | Resolution::Edited | Resolution::Unresolved => false,
            }
    }

    /// Whether a pick, a clear or an edit has changed any region, or the file itself, from its
    /// automatic resolution. Undoing them all leaves nothing changed.
    #[must_use]
    pub fn changed(&self) -> bool {
        self.resolutions
            .iter()
            .any(|r| matches!(r, Resolution::Pick(_) | Resolution::Lines(_) | Resolution::Edited))
            || self.file != RIGHT
    }

    /// Lines in the result. An unterminated last line counts; an empty text has none.
    #[must_use]
    pub fn line_count(&self) -> usize {
        let len = self.result.len_bytes();
        let terminated = len == 0 || self.result.byte(len - 1) == b'\n';
        self.result.len_lines() - usize::from(terminated)
    }

    /// The byte where `line` starts. The line after the last starts at the end of the text.
    ///
    /// # Panics
    ///
    /// If `line` is past the line after the last.
    #[must_use]
    pub fn byte_of_line(&self, line: Line) -> ByteOffset {
        ByteOffset::new(self.result.line_to_byte(line.get()))
    }
}

#[derive(Clone, Copy)]
enum History {
    Undo,
    Redo,
}

/// One region covering `regions`, which follow each other. It is a conflict if any of them is,
/// otherwise it has the first one's kind.
fn merged(regions: &[Region]) -> Region {
    let (first, last) = (&regions[0], &regions[regions.len() - 1]);
    let kind =
        if regions.iter().any(|r| r.kind == Kind::Conflict) { Kind::Conflict } else { first.kind };
    let join = |a: &[Range<usize>], b: &[Range<usize>]| -> Vec<Range<usize>> {
        a.iter().zip(b).map(|(a, b)| a.start..b.end).collect()
    };
    Region { kind, bases: join(&first.bases, &last.bases), sides: join(&first.sides, &last.sides) }
}

/// One conflict marker line without its ending: its character `width` times, then a space
/// and the label when there is one.
struct MarkerLine<'a> {
    c: char,
    label: Option<Cow<'a, str>>,
}

impl MarkerLine<'_> {
    fn len(&self, width: usize) -> u64 {
        let label = self.label.as_ref().map_or(0, |label| 1 + label.len());
        (width * self.c.len_utf8() + label) as u64
    }

    fn render(&self, width: usize) -> String {
        let run = self.c.to_string().repeat(width);
        match &self.label {
            Some(label) => format!("{run} {label}"),
            None => run,
        }
    }
}

/// A conflict's marker lines: the opening line of jj's snapshot style, each section's line
/// and source in order, and the end line.
struct MarkerLines<'a> {
    start: Option<MarkerLine<'a>>,
    sections: Vec<(MarkerLine<'a>, Source)>,
    end: MarkerLine<'a>,
}

/// Characters that start marker lines in diff3 style and in jj's snapshot style.
const DIFF3_MARKER_CHARS: [char; 4] = ['<', '|', '=', '>'];
const SNAPSHOT_MARKER_CHARS: [char; 5] = ['<', '>', '+', '-', '%'];

/// The requested length, or one more than the longest run of one marker character at the
/// start of any input line when that run is at least the requested length. Under jj, the
/// requested length is jj's `$marker_length` (spec §4.4).
fn marker_length(inputs: &Inputs, requested: usize) -> usize {
    let chars: &[char] =
        if inputs.is_three_way() { &DIFF3_MARKER_CHARS } else { &SNAPSHOT_MARKER_CHARS };
    let run = |line: &str| {
        line.chars()
            .next()
            .filter(|c| chars.contains(c))
            .map_or(0, |first| line.chars().take_while(|&c| c == first).count())
    };
    let longest = inputs
        .sides()
        .iter()
        .chain(inputs.bases())
        .flat_map(Text::lines)
        .map(run)
        .max()
        .unwrap_or(0);
    if longest >= requested { longest + 1 } else { requested }
}

/// git `merge-file`'s rule: CRLF when base's first line ends in CRLF and no side's reference
/// line ends in a bare LF. A side's reference line is the one before the conflict, or its
/// first line when the conflict starts the file. A line without a newline settles nothing.
/// The endings of the newlines in bytes `range` of `text`.
fn endings_in(text: &Rope, range: Range<usize>) -> EndingCounts {
    let mut counts = EndingCounts::default();
    let mut previous = range.start.checked_sub(1).map(|at| text.byte(at));
    for chunk in text.byte_slice(range).chunks() {
        counts.add(chunk.as_bytes(), previous);
        previous = chunk.as_bytes().last().copied().or(previous);
    }
    counts
}

fn marker_ending(inputs: &Inputs, region: &Region) -> LineEnding {
    let ending = |text: &Text, line: usize| -> Option<LineEnding> {
        (line < text.line_count())
            .then(|| text.line(line))
            .filter(|l| l.ends_with('\n'))
            .map(|l| if l.ends_with("\r\n") { LineEnding::CrLf } else { LineEnding::Lf })
    };
    let no_side_lf =
        inputs.sides().iter().zip(&region.sides).all(|(text, range)| {
            ending(text, range.start.saturating_sub(1)) != Some(LineEnding::Lf)
        });
    if no_side_lf && ending(&inputs.bases()[0], 0) == Some(LineEnding::CrLf) {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    }
}

/// Label `i`, unless it is empty or `encoding` cannot hold it.
fn label(labels: &[String], i: usize, encoding: Encoding) -> Option<&str> {
    labels
        .get(i)
        .map(String::as_str)
        .filter(|label| !label.is_empty() && encoding.holds([*label]).is_ok())
}

/// The automatic text of a region; none for a conflict, which has no automatic text. A
/// word-merged region's text is computed again from the inputs: regions carry no text.
/// Whitespace modes decide equality only: on each line of an unchanged region, the first
/// side whose bytes differ from base gives the bytes (spec §4.2).
#[expect(
    clippy::expect_used,
    reason = "invariant: `align` word-merges a region only after its words merge"
)]
fn auto_text<'a>(
    inputs: &'a Inputs,
    region: &Region,
    same_change: SameChange,
) -> Option<Cow<'a, str>> {
    let side = |i: usize| inputs.sides()[i].span(region.sides[i].clone());
    match region.kind {
        Kind::Unchanged => {
            let base = &inputs.bases()[0];
            let base_text = base.span(region.bases[0].clone());
            let same_bytes = (0..inputs.sides().len()).all(|i| side(i) == base_text);
            if same_bytes {
                return Some(Cow::Borrowed(base_text));
            }
            let start = region.bases[0].start;
            let text = (0..region.bases[0].len())
                .map(|n| {
                    let original = base.line(start + n);
                    inputs
                        .sides()
                        .iter()
                        .zip(&region.sides)
                        .map(|(text, range)| text.line(range.start + n))
                        .find(|&line| line != original)
                        .unwrap_or(original)
                })
                .collect::<String>();
            Some(Cow::Owned(text))
        }
        Kind::OneSide(i) => Some(side(i).into()),
        Kind::AllSame => Some(side(0).into()),
        Kind::WordMerged => Some(Cow::Owned(
            word_merge(inputs, region, same_change)
                .expect("align marks a region word-merged only when its words merge"),
        )),
        Kind::Conflict => None,
    }
}

#[cfg(test)]
#[expect(
    clippy::single_range_in_vec_init,
    reason = "a one-base merge has one base range, and a one-region result one byte range"
)]
mod tests;
