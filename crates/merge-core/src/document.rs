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
        Self { sides: first_lines(sides), bases: first_lines(bases) }
    }

    /// Side `i`'s label, if it has a non-empty one.
    #[must_use]
    pub fn side(&self, i: usize) -> Option<&str> {
        self.sides.get(i).map(String::as_str).filter(|l| !l.is_empty())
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
mod tests {
    use super::*;
    use crate::boundaries::{Marked, node};
    use crate::diff::{CaseRule, LineEndingRule, Whitespace};
    use crate::testing::{text, three};

    const L: Source = Source::Side(LEFT);
    const R: Source = Source::Side(RIGHT);
    const B: Source = Source::Base(0);

    fn doc_with(base: &str, left: &str, right: &str, options: MergeOptions) -> MergeDocument {
        let inputs = three(base, left, right);
        MergeDocument::new(inputs, options, Labels::three_way("left", "base", "right"))
            .expect("three labels fit")
    }

    fn doc(base: &str, left: &str, right: &str) -> MergeDocument {
        doc_with(base, left, right, MergeOptions::default())
    }

    fn by_word() -> MergeOptions {
        MergeOptions { hunk_level: HunkLevel::Word, ..MergeOptions::default() }
    }

    #[test]
    fn a_word_merged_region_resolves_to_its_merged_text() {
        let d = doc_with("a\nlet x = 1;\n", "a\nlet y = 1;\n", "a\nlet x = 2;\n", by_word());
        assert_eq!(d.regions()[1].kind, Kind::WordMerged);
        assert_eq!(d.resolutions()[1], Resolution::Auto);
        assert_eq!(d.output(), Output::Resolved("a\nlet y = 2;\n".to_owned()));
    }

    #[test]
    fn word_merged_regions_around_a_conflict_each_take_their_own_text() {
        let mut d = doc_with(
            "p q\nk\nr\nk\nu v\n",
            "P q\nk\ns\nk\nU v\n",
            "p Q\nk\nt\nk\nu V\n",
            by_word(),
        );
        let resolve_conflict =
            Command::Pick { region: RegionIx::new(2), sources: vec![Source::Side(LEFT)] };
        d.apply(resolve_conflict).unwrap();
        assert_eq!(d.output(), Output::Resolved("P Q\nk\ns\nk\nU V\n".to_owned()));
    }

    #[test]
    fn undoing_a_pick_on_a_word_merged_region_returns_to_the_merged_text() {
        let mut d = doc_with("a\nlet x = 1;\n", "a\nlet y = 1;\n", "a\nlet x = 2;\n", by_word());
        d.apply(pick(1, &[R])).expect("applies");
        assert_eq!(text_of(&d), "a\nlet x = 2;\n");
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(text_of(&d), "a\nlet y = 2;\n");
        assert_eq!(d.resolutions()[1], Resolution::Auto);
        d.apply(toggle(1, L)).expect("applies");
        assert_eq!(text_of(&d), "a\nlet y = 1;\n");
        d.apply(toggle(1, L)).expect("applies");
        assert_eq!(text_of(&d), "a\n", "an empty pick removes the text");
    }

    #[test]
    fn a_word_merge_uses_the_documents_same_change_rule() {
        let keep = MergeOptions { same_change: SameChange::Keep, ..by_word() };
        let d = doc_with("x = 1;\n", "y = 2;\n", "x = 2;\n", keep);
        assert_eq!(d.regions()[0].kind, Kind::Conflict);
        let accept = doc_with("x = 1;\n", "y = 2;\n", "x = 2;\n", by_word());
        assert_eq!(accept.output(), Output::Resolved("y = 2;\n".to_owned()));
    }

    #[test]
    fn line_count_counts_an_unterminated_last_line() {
        assert_eq!(doc("", "", "").line_count(), 0);
        assert_eq!(doc("a\n", "a\n", "a\n").line_count(), 1);
        assert_eq!(doc("a\nb", "a\nb", "a\nb").line_count(), 2);
        assert_eq!(doc("a\n\n", "a\n\n", "a\n\n").line_count(), 2);
    }

    #[test]
    fn a_position_past_the_end_is_in_no_region() {
        // Result "a\nB\n": region 0 holds bytes 0..2, region 1 holds 2..4.
        let d = doc("a\nb\n", "a\nB\n", "a\nb\n");
        let at = |offset| d.region_at(ByteOffset::new(offset)).map(RegionIx::get);
        assert_eq!([0, 1, 2, 3, 4, 5].map(at), [Some(0), Some(0), Some(1), Some(1), Some(1), None]);
    }

    #[test]
    fn a_region_starts_after_the_bytes_of_those_before_it() {
        let d = doc("a\nb\n", "a\nB\n", "a\nb\n");
        assert_eq!(d.regions().len(), 2);
        assert_eq!(d.region_start(RegionIx::new(0)), ByteOffset::new(0));
        assert_eq!(d.region_start(RegionIx::new(1)), ByteOffset::new(2));
    }

    #[test]
    fn byte_of_line_gives_line_starts_and_the_end() {
        let d = doc("a\nbc\n", "a\nbc\n", "a\nbc\n");
        assert_eq!([0, 1, 2].map(|line| d.byte_of_line(Line::new(line)).get()), [0, 2, 5]);
    }

    fn patch(range: Range<usize>, text: &str) -> TextPatch {
        TextPatch { range, text: text.to_owned() }
    }

    #[test]
    fn a_duplicate_holds_while_both_copies_take_their_sides_text() {
        // Result: `a b c` (lines 0–2), right's `m1 m2` (3–4), `d e` (5–6), left's `m1 m2`
        // (7–8). Regions: 0 both delete, 1 `a b c`, 2 right's copy, 3 `d e`, 4 left's copy.
        let mut d =
            doc("m1\nm2\na\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\nm1\nm2\n", "a\nb\nc\nm1\nm2\nd\ne\n");
        assert_eq!(d.duplicates(), [Duplicate { left: 5..7, right: 3..5 }]);
        let held = |d: &MergeDocument| d.held_duplicates().collect::<Vec<[Range<usize>; 2]>>();
        assert_eq!(held(&d), [[7..9, 3..5]]);
        let right_copy = RegionIx::new(2);
        d.apply(Command::Pick { region: right_copy, sources: vec![R] }).expect("picks");
        assert_eq!(held(&d), [[7..9, 3..5]], "picking right alone keeps right's text");
        d.apply(Command::Pick { region: right_copy, sources: vec![B] }).expect("picks");
        assert_eq!(held(&d), Vec::<[Range<usize>; 2]>::new(), "base drops right's copy");
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(held(&d), [[7..9, 3..5]]);
        let left_copy = d.region_bytes(RegionIx::new(4));
        d.apply(Command::Edit(EditBatch(vec![patch(left_copy.start..left_copy.start, "x")])))
            .expect("edits");
        assert_eq!(held(&d), Vec::<[Range<usize>; 2]>::new(), "an edit of left's copy ends it");
        assert_eq!(d.duplicates(), [Duplicate { left: 5..7, right: 3..5 }], "found at load");
    }

    #[test]
    fn a_copy_partway_into_its_region_maps_to_its_own_result_lines() {
        // Left inserts `n x1 x2` after `a` (result lines 1–3); right inserts `x1 x2` before
        // `e` (result lines 7–8). Left's copy is its lines 2–3, result lines 2–3.
        let d = doc("a\nb\nc\nd\ne\n", "a\nn\nx1\nx2\nb\nc\nd\ne\n", "a\nb\nc\nd\nx1\nx2\ne\n");
        assert_eq!(d.held_duplicates().collect::<Vec<_>>(), [[2..4, 7..9]]);
    }

    #[test]
    fn moves_found_at_load_outlive_an_edit_that_joins_regions() {
        let mut d = doc("m1\nm2\na\nb\nc\n", "a\nb\nc\nm1\nm2\n", "m1\nm2\na\nb\nc\n");
        let left_move = SideMove { side: LEFT, base: 0..2, lines: 3..5 };
        assert_eq!(d.moves(), std::slice::from_ref(&left_move));
        assert_eq!(d.regions().len(), 3);
        let whole = 0..d.text().len();
        d.apply(Command::Edit(EditBatch(vec![patch(whole, "x\n")]))).expect("applies");
        // Left's deletion holds no bytes and stays; the edit joins `a b c` and the insertion.
        assert_eq!(d.regions().len(), 2);
        assert_eq!(d.moves(), [left_move]);
    }

    #[expect(clippy::unnecessary_wraps, reason = "compared with `apply`'s result")]
    fn applied(patches: Vec<TextPatch>) -> Result<Applied, CommandError> {
        Ok(Applied { patches, regions_changed: false })
    }

    fn toggle(region: usize, source: Source) -> Command {
        Command::Toggle { region: RegionIx::new(region), source }
    }

    fn text_of(doc: &MergeDocument) -> String {
        doc.text()
    }

    fn pick(region: usize, sources: &[Source]) -> Command {
        Command::Pick { region: RegionIx::new(region), sources: sources.to_vec() }
    }

    /// Unchanged `a`, a conflict on the middle line, unchanged `c`.
    fn conflict() -> MergeDocument {
        doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n")
    }

    /// Region 1 of [`conflict`] in the saved file while it is unresolved.
    const MARKERS: &str = "<<<<<<< left\nL\n||||||| base\nb\n=======\nR\n>>>>>>> right\n";
    /// The end of region 1 of [`conflict`] while it is unresolved: `a\n`, then `L\nR\n`.
    const UNRESOLVED_END: usize = 6;
    /// Region 1 of [`conflict`] in the result pane while it is unresolved.
    const UNRESOLVED: &str = "L\nR\n";

    // Snapshot and text access

    #[test]
    fn a_snapshot_saves_as_the_document_stood_and_carries_no_history() {
        let mut d = conflict();
        d.apply(Command::Pick { region: RegionIx::new(1), sources: vec![L] }).expect("picks");
        let mut snapshot = d.snapshot();
        assert_eq!(snapshot.output(), Output::Resolved("a\nL\nc\n".to_owned()));
        assert_eq!(snapshot.apply(Command::Undo).expect("applies"), Applied::default());
        assert_eq!(snapshot.text(), "a\nL\nc\n");
        // The document keeps its own history, and a change to it leaves the snapshot alone.
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(d.text(), format!("a\n{UNRESOLVED}c\n"));
        assert_eq!(snapshot.text(), "a\nL\nc\n");
    }

    #[test]
    fn the_text_slice_holds_the_result_pane_text() {
        let mut d = conflict();
        d.apply(Command::Pick { region: RegionIx::new(1), sources: vec![L] }).expect("picks");
        let slice = d.text_slice();
        assert_eq!(slice.len_bytes(), 6);
        assert_eq!(slice.to_string(), "a\nL\nc\n");
    }

    // Unresolved and changed

    #[test]
    fn a_fresh_merge_counts_its_conflicts_unresolved_and_nothing_changed() {
        let d = doc("a\nb\nc\nd\ne\n", "a\nL\nc\nM\ne\n", "a\nR\nc\nN\ne\n");
        assert_eq!(d.unresolved(), 2);
        assert!(!d.changed());
    }

    #[test]
    fn a_pick_resolves_and_changes_and_its_undo_changes_nothing() {
        let mut d = conflict();
        d.apply(pick(1, &[L])).expect("picks");
        assert_eq!(d.unresolved(), 0);
        assert!(d.changed());
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(d.unresolved(), 1);
        assert!(!d.changed());
    }

    #[test]
    fn a_clear_of_an_automatic_region_changes_it() {
        let mut d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
        d.apply(Command::Clear { region: RegionIx::new(0) }).expect("clears");
        assert_eq!(d.unresolved(), 0);
        assert!(d.changed());
    }

    #[test]
    fn an_edit_changes_the_merge() {
        let mut d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
        d.apply(Command::Edit(EditBatch(vec![patch(0..0, "x")]))).expect("applies");
        assert!(d.changed());
    }

    // Starting state and output

    #[test]
    fn resolved_regions_take_their_automatic_text() {
        let d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
        assert_eq!(d.output(), Output::Resolved("A\nb\nC\n".to_owned()));
        assert_eq!(d.resolutions(), [Resolution::Auto, Resolution::Auto, Resolution::Auto]);
    }

    #[test]
    fn an_unresolved_conflict_shows_left_then_right_and_saves_diff3_markers() {
        let d = conflict();
        assert_eq!(d.text(), "a\nL\nR\nc\n");
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
        assert_eq!(d.resolutions(), [Resolution::Auto, Resolution::Unresolved, Resolution::Auto]);
        assert_eq!(
            (
                d.region_bytes(RegionIx::new(0)),
                d.region_bytes(RegionIx::new(1)),
                d.region_bytes(RegionIx::new(2))
            ),
            (0..2, 2..UNRESOLVED_END, UNRESOLVED_END..UNRESOLVED_END + 2)
        );
    }

    #[test]
    fn an_unresolved_side_without_a_final_newline_gets_the_typed_one_before_the_next() {
        assert_eq!(doc("a\nb", "a\nL", "a\nR").text(), "a\nL\nR");
        assert_eq!(doc("a\r\nb", "a\r\nL", "a\r\nR").text(), "a\r\nL\r\nR");
    }

    #[test]
    fn an_unresolved_conflict_with_a_deleted_side_shows_the_other_side() {
        let d = doc("a\nb\nc\n", "a\nc\n", "a\nR\nc\n");
        assert_eq!(d.regions()[1].kind, Kind::Conflict);
        assert_eq!(d.text(), "a\nR\nc\n");
        assert_eq!(
            d.output().into_text(),
            "a\n<<<<<<< left\n||||||| base\nb\n=======\nR\n>>>>>>> right\nc\n"
        );
    }

    #[test]
    fn an_unresolved_conflict_of_more_sides_shows_every_side_in_order() {
        let inputs = Inputs::new(
            vec![text("a\n"), text("b\n"), text("c\n")],
            vec![text("x\n"), text("x\n")],
        )
        .expect("three sides, two bases");
        let d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        assert_eq!(d.text(), "a\nb\nc\n");
        assert_eq!(d.blocks(RegionIx::new(0)), [(L, 0..2), (R, 2..4), (Source::Side(2), 4..6)]);
    }

    // Bulk picks

    fn pick_all(scope: PickScope, sources: &[Source]) -> Command {
        Command::PickAll { scope, sources: sources.to_vec() }
    }

    /// Conflicts at regions 1, 3 and 5; unchanged lines between them.
    fn three_conflicts() -> MergeDocument {
        doc("a\nb\nc\nd\ne\nf\ng\n", "a\nB1\nc\nD1\ne\nF1\ng\n", "a\nB2\nc\nD2\ne\nF2\ng\n")
    }

    #[test]
    fn picking_for_all_unresolved_leaves_picked_and_edited_conflicts_alone() {
        let mut d = three_conflicts();
        d.apply(pick(1, &[R])).expect("applies");
        // Region 3, unresolved, shows "D1\nD2\n" from byte 7.
        d.apply(Command::Edit(EditBatch(vec![patch(7..7, "x")]))).expect("applies");
        d.apply(pick_all(PickScope::Unresolved, &[L])).expect("applies");
        assert_eq!(text_of(&d), "a\nB2\nc\nxD1\nD2\ne\nF1\ng\n");
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R]));
        assert_eq!(d.resolutions()[3], Resolution::Edited);
        assert_eq!(d.resolutions()[5], Resolution::Pick(vec![L]));
        assert_eq!(d.output(), Output::Resolved("a\nB2\nc\nxD1\nD2\ne\nF1\ng\n".to_owned()));
    }

    #[test]
    fn one_undo_reverts_a_bulk_pick_and_one_redo_makes_it_again() {
        let mut d = three_conflicts();
        let before = text_of(&d);
        d.apply(pick_all(PickScope::Unresolved, &[R])).expect("applies");
        assert_eq!(text_of(&d), "a\nB2\nc\nD2\ne\nF2\ng\n");
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(text_of(&d), before);
        assert!(d.resolutions().iter().skip(1).step_by(2).all(|r| *r == Resolution::Unresolved));
        d.apply(Command::Redo).expect("redoes");
        assert_eq!(text_of(&d), "a\nB2\nc\nD2\ne\nF2\ng\n");
    }

    #[test]
    fn picking_one_side_everywhere_gives_that_sides_bytes() {
        let (base, left, right) =
            ("a\r\nb\r\nc\r\nd\r\ne\r\n", "A\r\nb\r\nL\r\nd\r\ne", "a\r\nb\r\nR\r\nd\r\nE\r\n");
        let mut d = doc(base, left, right);
        // Region 1, unchanged "b\r\n", starts after left's "A\r\n".
        d.apply(Command::Edit(EditBatch(vec![patch(3..3, "x")]))).expect("applies");
        d.apply(pick_all(PickScope::All, &[L])).expect("applies");
        assert_eq!(d.output(), Output::Resolved(left.to_owned()));
        d.apply(pick_all(PickScope::All, &[R])).expect("applies");
        assert_eq!(d.output(), Output::Resolved(right.to_owned()));
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(text_of(&d), left);
        d.apply(pick_all(PickScope::All, &[B])).expect("applies");
        assert_eq!(text_of(&d), base);
    }

    #[test]
    fn a_bulk_pick_with_nothing_to_change_adds_no_undo_step() {
        let mut d = three_conflicts();
        d.apply(pick_all(PickScope::Unresolved, &[L])).expect("applies");
        let after_first = text_of(&d);
        let again = d.apply(pick_all(PickScope::Unresolved, &[R])).expect("applies");
        assert_eq!(again, Applied::default(), "no conflict is unresolved");
        assert_eq!(text_of(&d), after_first);
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(text_of(&d), text_of(&three_conflicts()), "the first pick undone");

        // A left-only region already picks left.
        let mut left_only = doc("a\n", "b\n", "a\n");
        let applied = left_only.apply(pick_all(PickScope::All, &[L])).expect("applies");
        assert_eq!(applied, Applied::default());
        assert_eq!(left_only.resolutions(), [Resolution::Auto]);
    }

    #[test]
    fn a_bulk_pick_of_a_missing_or_repeated_input_changes_nothing() {
        let mut d = three_conflicts();
        let before = text_of(&d);
        let missing = d
            .apply(pick_all(PickScope::Unresolved, &[Source::Side(2)]))
            .expect_err("a three-way merge has two sides");
        assert_eq!(missing, CommandError::NoInput { input: Source::Side(2) });
        let repeated = d.apply(pick_all(PickScope::All, &[L, L])).expect_err("left twice");
        assert_eq!(repeated, CommandError::RepeatedInput { input: L });
        assert_eq!(text_of(&d), before);
        assert_eq!(d.apply(Command::Undo).expect("undoes"), Applied::default());
    }

    #[test]
    fn a_bulk_pick_takes_any_side_of_a_conflict_of_more_sides() {
        let inputs = Inputs::new(
            vec![text("a\n"), text("b\n"), text("c\n")],
            vec![text("x\n"), text("x\n")],
        )
        .expect("three sides, two bases");
        let mut d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        d.apply(pick_all(PickScope::Unresolved, &[Source::Side(2)])).expect("applies");
        assert_eq!(d.output(), Output::Resolved("c\n".to_owned()));
    }

    // Blocks

    #[test]
    fn blocks_give_each_source_its_bytes_in_pick_order() {
        let mut d = conflict();
        assert_eq!(d.blocks(RegionIx::new(1)), [(L, 2..4), (R, 4..6)]);
        assert_eq!(d.blocks(RegionIx::new(0)), []);
        d.apply(pick(1, &[R, B, L])).expect("right, base, left");
        assert_eq!(d.blocks(RegionIx::new(1)), [(R, 2..4), (B, 4..6), (L, 6..8)]);
        d.apply(pick(1, &[])).expect("nothing");
        assert_eq!(d.blocks(RegionIx::new(1)), []);
    }

    #[test]
    fn a_joining_newline_belongs_to_the_block_before_it() {
        let mut d = doc("a\nb", "a\nL", "a\nR");
        assert_eq!(d.blocks(RegionIx::new(1)), [(L, 2..4), (R, 4..5)]);
        d.apply(pick(1, &[R, L])).expect("right, left");
        assert_eq!(d.text(), "a\nR\nL");
        assert_eq!(d.blocks(RegionIx::new(1)), [(R, 2..4), (L, 4..5)]);
    }

    #[test]
    fn blocks_skip_sources_without_text() {
        let d = doc("a\nb\nc\n", "a\nc\n", "a\nR\nc\n");
        assert_eq!(d.blocks(RegionIx::new(1)), [(R, 2..4)]);
    }

    #[test]
    fn edited_and_automatic_regions_have_no_blocks() {
        let mut d = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
        assert_eq!(d.blocks(RegionIx::new(0)), []);
        d.apply(pick(2, &[R])).expect("right");
        assert_eq!(d.blocks(RegionIx::new(2)), [(R, 4..6)]);
        let mut c = conflict();
        c.apply(Command::Edit(EditBatch(vec![patch(3..3, "x")]))).expect("type");
        assert_eq!(c.resolutions()[1], Resolution::Edited);
        assert_eq!(c.blocks(RegionIx::new(1)), []);
    }

    // Explicit picks

    #[test]
    fn pick_sets_the_sources_in_the_given_order() {
        let mut d = conflict();
        assert_eq!(d.apply(pick(1, &[R, L])), applied(vec![patch(2..UNRESOLVED_END, "R\nL\n")]));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R, L]));
        assert_eq!(d.output(), Output::Resolved("a\nR\nL\nc\n".to_owned()));
        assert_eq!(d.apply(pick(1, &[L])), applied(vec![patch(2..UNRESOLVED_END, "L\n")]));
        assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, "R\nL\n")]));
        assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..UNRESOLVED_END, "L\nR\n")]));
        assert_eq!(d.resolutions()[1], Resolution::Unresolved);
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    }

    #[test]
    fn pick_of_the_sides_in_order_resolves_a_conflict_without_changing_its_text() {
        let mut d = conflict();
        assert_eq!(d.apply(pick(1, &[L, R])), applied(vec![patch(2..UNRESOLVED_END, "L\nR\n")]));
        assert_eq!(d.output(), Output::Resolved("a\nL\nR\nc\n".to_owned()));
    }

    #[test]
    fn a_refused_pick_changes_nothing() {
        let mut d = conflict();
        assert_eq!(d.apply(pick(1, &[L, R, L])), Err(CommandError::RepeatedInput { input: L }));
        assert_eq!(
            d.apply(pick(1, &[L, Source::Side(2)])),
            Err(CommandError::NoInput { input: Source::Side(2) })
        );
        assert_eq!(
            d.apply(pick(1, &[Source::Base(1)])),
            Err(CommandError::NoInput { input: Source::Base(1) })
        );
        assert_eq!(
            d.apply(pick(3, &[L])),
            Err(CommandError::NoRegion { region: RegionIx::new(3), regions: 3 })
        );
        assert_eq!(d.text(), "a\nL\nR\nc\n");
        assert_eq!(d.resolutions()[1], Resolution::Unresolved);
        assert_eq!(d.apply(Command::Undo), applied(vec![]));
    }

    #[test]
    fn same_change_on_both_sides_takes_left() {
        let d = doc("a\n", "b\n", "b\n");
        assert_eq!(d.output(), Output::Resolved("b\n".to_owned()));
    }

    #[test]
    fn empty_inputs_have_one_empty_region() {
        let d = doc("", "", "");
        assert_eq!(d.output(), Output::Resolved(String::new()));
        assert_eq!(d.regions().len(), 1);
        assert_eq!(d.regions()[0].kind, Kind::Unchanged);
        assert_eq!(
            (d.region_bytes(RegionIx::new(0)), d.region_at_byte(ByteOffset::new(0)).get()),
            (0..0, 0)
        );
    }

    // Picks

    #[test]
    fn toggling_a_source_on_an_unresolved_conflict_picks_it() {
        let mut d = conflict();
        assert_eq!(d.apply(toggle(1, L)), applied(vec![patch(2..UNRESOLVED_END, "L\n")]));
        assert_eq!(d.output(), Output::Resolved("a\nL\nc\n".to_owned()));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
        assert_eq!(d.region_bytes(RegionIx::new(2)), 4..6);
    }

    #[test]
    fn toggling_appends_and_removes_in_selection_order() {
        let mut d = conflict();
        d.apply(toggle(1, L)).expect("left");
        assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..4, "L\nR\n")]));
        assert_eq!(d.apply(toggle(1, L)), applied(vec![patch(2..6, "R\n")]));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R]));
        d.apply(toggle(1, L)).expect("left again");
        assert_eq!(text_of(&d), "a\nR\nL\nc\n");
        d.apply(toggle(1, B)).expect("base");
        assert_eq!(text_of(&d), "a\nR\nL\nb\nc\n");
        d.apply(toggle(1, L)).expect("left off");
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R, B]));
        assert_eq!(text_of(&d), "a\nR\nb\nc\n");
    }

    #[test]
    fn base_alone_can_be_picked() {
        let mut d = conflict();
        d.apply(toggle(1, B)).expect("base");
        assert_eq!(d.output(), Output::Resolved("a\nb\nc\n".to_owned()));
    }

    #[test]
    fn toggling_the_last_source_off_a_conflict_leaves_it_unresolved() {
        let mut d = conflict();
        d.apply(toggle(1, R)).expect("right");
        assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..4, UNRESOLVED)]));
        assert_eq!(d.resolutions()[1], Resolution::Unresolved);
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
        d.apply(Command::Undo).expect("undo");
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![R]));
        assert_eq!(text_of(&d), "a\nR\nc\n");
    }

    #[test]
    fn toggling_off_the_last_of_several_sources_leaves_a_conflict_unresolved() {
        let mut d = conflict();
        d.apply(pick(1, &[L, B])).expect("left, base");
        d.apply(toggle(1, L)).expect("left off");
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![B]));
        d.apply(toggle(1, B)).expect("base off");
        assert_eq!(d.resolutions()[1], Resolution::Unresolved);
        assert_eq!(text_of(&d), "a\nL\nR\nc\n");
    }

    #[test]
    fn clear_and_an_empty_pick_still_resolve_a_conflict_to_nothing() {
        let mut d = conflict();
        d.apply(pick(1, &[])).expect("empty pick");
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![]));
        assert_eq!(d.output(), Output::Resolved("a\nc\n".to_owned()));
    }

    #[test]
    fn clear_picks_nothing() {
        let mut d = conflict();
        assert_eq!(
            d.apply(Command::Clear { region: RegionIx::new(1) }),
            applied(vec![patch(2..UNRESOLVED_END, "")])
        );
        assert_eq!(d.output(), Output::Resolved("a\nc\n".to_owned()));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![]));
        assert_eq!(d.region_bytes(RegionIx::new(1)), 2..2);
        assert_eq!(
            d.apply(Command::Clear { region: RegionIx::new(0) }),
            applied(vec![patch(0..2, "")])
        );
        assert_eq!(text_of(&d), "c\n");
    }

    /// Left changed `a`, right changed `c`: `LeftOnly`, `Unchanged`, `RightOnly`.
    fn one_sided() -> MergeDocument {
        doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n")
    }

    /// Whether left, base and right are in `region`'s pick, in that order.
    fn picked(d: &MergeDocument, region: usize) -> [bool; 3] {
        [L, B, R].map(|source| d.is_picked(RegionIx::new(region), source))
    }

    #[test]
    fn toggling_another_source_on_an_automatic_region_follows_the_side_it_takes() {
        let mut d = one_sided();
        assert_eq!(d.apply(toggle(0, R)), applied(vec![patch(0..2, "A\na\n")]));
        assert_eq!(d.resolutions()[0], Resolution::Pick(vec![L, R]));
        assert_eq!(text_of(&d), "A\na\nb\nC\n");
    }

    #[test]
    fn toggling_the_side_an_automatic_region_takes_removes_it() {
        let mut d = one_sided();
        assert_eq!(d.apply(toggle(0, L)), applied(vec![patch(0..2, "")]));
        assert_eq!(d.resolutions()[0], Resolution::Pick(vec![]));
        assert_eq!(d.apply(toggle(2, R)), applied(vec![patch(2..4, "")]));
        assert_eq!(d.resolutions()[2], Resolution::Pick(vec![]));
        assert_eq!(text_of(&d), "b\n");
    }

    #[test]
    fn a_same_change_region_takes_left() {
        let mut d = doc("a\n", "S\n", "S\n");
        assert_eq!(d.regions()[0].kind, Kind::AllSame);
        assert_eq!(picked(&d, 0), [true, false, false]);
        d.apply(toggle(0, R)).expect("right");
        assert_eq!(d.resolutions()[0], Resolution::Pick(vec![L, R]));
        assert_eq!(text_of(&d), "S\nS\n");
    }

    #[test]
    fn an_automatic_region_has_the_side_it_takes_picked() {
        let d = one_sided();
        assert_eq!(picked(&d, 0), [true, false, false]);
        assert_eq!(picked(&d, 1), [false; 3], "an unchanged region has no pick");
        assert_eq!(picked(&d, 2), [false, false, true]);
    }

    #[test]
    fn a_word_merged_region_has_nothing_picked() {
        let d = doc_with("a\nlet x = 1;\n", "a\nlet y = 1;\n", "a\nlet x = 2;\n", by_word());
        assert_eq!(d.regions()[1].kind, Kind::WordMerged);
        assert_eq!(picked(&d, 1), [false; 3]);
    }

    #[test]
    fn picked_follows_an_explicit_pick_and_nothing_else() {
        let mut d = conflict();
        assert_eq!(picked(&d, 1), [false; 3], "unresolved");
        d.apply(pick(1, &[R, B])).expect("applies");
        assert_eq!(picked(&d, 1), [false, true, true]);
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clears");
        assert_eq!(picked(&d, 1), [false; 3], "an empty pick");
        let mut e = conflict();
        e.apply(Command::Edit(EditBatch(vec![patch(3..3, "x")]))).expect("type");
        assert_eq!(e.resolutions()[1], Resolution::Edited);
        assert_eq!(picked(&e, 1), [false; 3], "an edit");
    }

    #[test]
    fn a_picked_source_without_a_final_newline_gets_one_before_the_next() {
        let mut d = doc("a\nb", "a\nL", "a\nR");
        d.apply(toggle(1, L)).expect("left");
        assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..3, "L\nR")]));
        let mut crlf = doc("a\r\nb", "a\r\nL", "a\r\nR");
        crlf.apply(toggle(1, L)).expect("left");
        crlf.apply(toggle(1, R)).expect("right");
        assert_eq!(text_of(&crlf), "a\r\nL\r\nR");
    }

    #[test]
    fn an_empty_source_adds_no_newline_after_the_one_before() {
        // At the end of the file base's section is empty, so left's `L` stays last.
        let mut d = doc("a\n", "a\nL", "a\nR");
        d.apply(toggle(1, L)).expect("left");
        d.apply(toggle(1, B)).expect("base");
        assert_eq!(d.output(), Output::Resolved("a\nL".to_owned()));
    }

    // Undo and redo

    /// `a b` before, `A b` after, in a file that became executable.
    fn made_executable() -> MergeDocument {
        let options = MergeOptions {
            purpose: Purpose::Selection { file: FileChange::Executable },
            ..MergeOptions::default()
        };
        doc_with("a\nb\n", "a\nb\n", "A\nb\n", options)
    }

    fn pick_file(source: Source) -> Command {
        Command::PickFile { source }
    }

    #[test]
    fn a_change_to_the_file_is_picked_apart_from_its_lines() {
        let mut d = made_executable();
        assert_eq!((d.file_kept(), d.executable(), d.kept()), (Some(true), Some(true), 2));
        assert!(!d.changed());
        d.apply(pick_file(L)).expect("drops");
        assert_eq!((d.file_kept(), d.executable(), d.kept()), (Some(false), Some(false), 1));
        assert!(d.changed());
        assert_eq!(text_of(&d), "A\nb\n");
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(d.file_kept(), Some(true));
        d.apply(Command::Redo).expect("redoes");
        assert_eq!(d.file_kept(), Some(false));
    }

    #[test]
    fn a_pick_of_everything_takes_the_file_too_as_one_step() {
        let mut d = made_executable();
        let all = |source| Command::PickAll { scope: PickScope::All, sources: vec![source] };
        d.apply(all(L)).expect("drops");
        assert_eq!((text_of(&d).as_str(), d.file_kept(), d.kept()), ("a\nb\n", Some(false), 0));
        d.apply(Command::Undo).expect("undoes");
        assert_eq!((text_of(&d).as_str(), d.file_kept(), d.kept()), ("A\nb\n", Some(true), 2));
    }

    #[test]
    fn a_selection_is_kept_whole_only_while_every_part_of_it_is() {
        let mut d = made_executable();
        assert_eq!(d.kept_whole(), Kept::All);
        d.apply(pick_file(L)).expect("drops the bit");
        assert_eq!(d.kept_whole(), Kept::Part);
        d.apply(pick(0, &[L])).expect("drops the lines");
        assert_eq!(d.kept_whole(), Kept::Nothing);
        d.apply(pick_file(R)).expect("keeps the bit");
        assert_eq!(d.kept_whole(), Kept::Part);
        d.apply(pick(0, &[R])).expect("keeps the lines");
        assert_eq!(d.kept_whole(), Kept::All);
    }

    #[test]
    fn an_edit_of_an_unchanged_line_keeps_the_change_in_part() {
        let mut d = made_executable();
        d.apply(pick_all(PickScope::All, &[L])).expect("drops");
        // "b", after "a\n", is the same on both sides.
        d.apply(Command::Edit(EditBatch(vec![patch(2..3, "x")]))).expect("applies");
        assert_eq!((d.kept(), d.kept_whole()), (0, Kept::Part));
    }

    #[test]
    fn a_repeated_pick_of_the_file_is_no_step() {
        let mut d = made_executable();
        d.apply(pick_file(L)).expect("drops");
        d.apply(pick_file(L)).expect("drops nothing more");
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(d.file_kept(), Some(true));
    }

    #[test]
    fn a_pick_of_the_file_needs_a_change_to_it_and_one_of_its_two_sides() {
        let mut d = conflict();
        assert_eq!(d.apply(pick_file(L)), Err(CommandError::NoFileChange));
        assert_eq!((d.file_kept(), d.executable()), (None, None));
        let mut d = made_executable();
        assert_eq!(d.apply(pick_file(B)), Err(CommandError::NoInput { input: B }));
        let side = Source::Side(2);
        assert_eq!(d.apply(pick_file(side)), Err(CommandError::NoInput { input: side }));
        assert_eq!(d.file_kept(), Some(true));
    }

    #[test]
    fn undo_and_redo_walk_the_history() {
        let mut d = conflict();
        d.apply(toggle(1, L)).expect("left");
        d.apply(toggle(1, R)).expect("right");
        assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..6, "L\n")]));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
        assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, UNRESOLVED)]));
        assert_eq!(d.resolutions()[1], Resolution::Unresolved);
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
        assert_eq!(d.apply(Command::Undo), applied(vec![]));
        assert_eq!(d.apply(Command::Redo), applied(vec![patch(2..UNRESOLVED_END, "L\n")]));
        assert_eq!(d.apply(Command::Redo), applied(vec![patch(2..4, "L\nR\n")]));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L, R]));
        assert_eq!(d.apply(Command::Redo), applied(vec![]));
        assert_eq!(text_of(&d), "a\nL\nR\nc\n");
    }

    #[test]
    fn a_new_command_drops_the_redo_history() {
        let mut d = conflict();
        d.apply(toggle(1, L)).expect("left");
        d.apply(Command::Undo).expect("undo");
        d.apply(toggle(1, R)).expect("right");
        assert_eq!(d.apply(Command::Redo), applied(vec![]));
        assert_eq!(text_of(&d), "a\nR\nc\n");
    }

    #[test]
    fn undo_restores_a_region_of_another_length_and_shifts_later_regions() {
        let mut d = conflict();
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
        d.apply(toggle(2, B)).expect("base");
        assert_eq!(d.region_bytes(RegionIx::new(2)), 2..4);
        d.apply(Command::Undo).expect("undo base");
        d.apply(Command::Undo).expect("undo clear");
        assert_eq!(d.region_bytes(RegionIx::new(2)), UNRESOLVED_END..UNRESOLVED_END + 2);
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    }

    // Errors

    #[test]
    fn commands_on_missing_regions_or_sources_fail_and_change_nothing() {
        let mut d = conflict();
        assert_eq!(
            d.apply(toggle(3, L)),
            Err(CommandError::NoRegion { region: RegionIx::new(3), regions: 3 })
        );
        assert_eq!(
            d.apply(Command::Clear { region: RegionIx::new(9) }),
            Err(CommandError::NoRegion { region: RegionIx::new(9), regions: 3 })
        );
        for source in [Source::Side(2), Source::Base(1)] {
            assert_eq!(d.apply(toggle(1, source)), Err(CommandError::NoInput { input: source }));
        }
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
        assert_eq!(d.apply(Command::Undo), applied(vec![]));
    }

    #[test]
    fn labels_must_fit_the_merge() {
        let inputs = || three("a\n", "b\n", "c\n");
        let labels = Labels::new(vec!["l".to_owned()], vec!["b".to_owned()]);
        assert_eq!(
            MergeDocument::new(inputs(), MergeOptions::default(), labels).err(),
            Some(LabelCountError { label_sides: 1, label_bases: 1, sides: 2 })
        );
        let d = MergeDocument::new(inputs(), MergeOptions::default(), Labels::none())
            .expect("no labels fit");
        assert_eq!(d.output().into_text(), "<<<<<<<\nb\n|||||||\na\n=======\nc\n>>>>>>>\n");
    }

    // Markers (spec §4.4)

    #[test]
    fn an_empty_label_leaves_its_marker_bare() {
        let inputs = three("b\n", "L\n", "R\n");
        let d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::three_way("ours", "", ""))
                .expect("three labels fit");
        assert_eq!(d.output().into_text(), "<<<<<<< ours\nL\n|||||||\nb\n=======\nR\n>>>>>>>\n");
    }

    #[test]
    fn a_label_ends_at_its_first_line_break() {
        // Without the cut, the label would write a separator and an end marker of its own.
        let inputs = three("b\n", "L\n", "R\n");
        let labels = Labels::three_way("ours\n=======\nx\n>>>>>>>", "base\r\nmore", "\rtheirs");
        let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
        assert_eq!(
            d.output().into_text(),
            "<<<<<<< ours\nL\n||||||| base\nb\n=======\nR\n>>>>>>>\n"
        );
        assert_eq!(d.labels(), &Labels::three_way("ours", "base", ""));
    }

    #[test]
    fn a_label_the_output_encoding_cannot_hold_leaves_its_marker_bare() {
        // Windows-1252 inputs: `ł` has no byte there, `é` has.
        let w = |bytes: &[u8]| Text::decode(bytes.to_vec()).expect("Windows-1252 decodes");
        let inputs = Inputs::three_way(w(b"b\xE9\n"), w(b"L\xE9\n"), w(b"R\xE9\n"));
        let labels = Labels::three_way("Zdzisław", "base", "café");
        let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
        assert_eq!(
            d.output().into_text(),
            "<<<<<<<\nLé\n||||||| base\nbé\n=======\nRé\n>>>>>>> café\n"
        );
        // The pane titles keep every label.
        assert_eq!(d.labels(), &Labels::three_way("Zdzisław", "base", "café"));
    }

    #[test]
    fn an_empty_snapshot_label_falls_back_to_a_number() {
        let abc = "a\nb\n";
        let inputs = Inputs::new(
            vec![text("a\nX\n"), text(abc), text("a\nY\n")],
            vec![text(abc), text(abc)],
        )
        .expect("three sides");
        let labels = Labels::new(
            vec![String::new(), "s1".to_owned(), "s2".to_owned()],
            vec!["b0".to_owned(), String::new()],
        );
        let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
        assert_eq!(
            d.output().into_text(),
            "a\n<<<<<<< conflict\n+++++++ side #1\nX\n------- b0\nb\n+++++++ s1\nb\n\
             ------- base #2\nb\n+++++++ s2\nY\n>>>>>>> conflict ends\n"
        );
    }

    #[test]
    fn markers_grow_past_a_marker_like_input_line() {
        let d = doc("a\n", "<<<<<<< x\n", "b\n");
        assert_eq!(d.marker_length(), 8);
        assert_eq!(
            d.output().into_text(),
            "<<<<<<<< left\n<<<<<<< x\n|||||||| base\na\n========\nb\n>>>>>>>> right\n"
        );
    }

    #[test]
    fn marker_bytes_count_each_marker_line_of_a_diff3_conflict() {
        // `<<<<<<<< left\n` 14, `|||||||| base\n` 14, `========\n` 9, `>>>>>>>> right\n` 15.
        assert_eq!(doc("a\n", "<<<<<<< x\n", "b\n").marker_bytes(), 52);
        assert_eq!(doc("a\n", "a\n", "a\n").marker_bytes(), 0);
    }

    #[test]
    fn marker_bytes_count_every_conflict_in_its_own_line_ending() {
        // Per conflict: `<<<<<<< left\r\n` 14, `||||||| base\r\n` 14, `=======\r\n` 9,
        // `>>>>>>> right\r\n` 15.
        let d = doc(
            "a\r\nb\r\nc\r\nd\r\ne\r\n",
            "a\r\nL\r\nc\r\nM\r\ne\r\n",
            "a\r\nR\r\nc\r\nN\r\ne\r\n",
        );
        assert_eq!(d.marker_bytes(), 2 * 52);
    }

    #[test]
    fn marker_bytes_of_merge_style_leave_out_the_base_line() {
        // `<<<<<<< left\n` 13, `=======\n` 8, `>>>>>>> right\n` 14.
        assert_eq!(doc_with("a\nb\n", "a\nL\n", "a\nR\n", merge_style()).marker_bytes(), 35);
    }

    #[test]
    fn marker_bytes_of_snapshot_markers_count_the_default_names() {
        let abc = "a\nb\n";
        let inputs = Inputs::new(
            vec![text("a\nX\n"), text(abc), text("a\nY\n")],
            vec![text(abc), text(abc)],
        )
        .expect("three sides");
        let d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        // `<<<<<<< conflict\n` 17, five of `+++++++ side #1\n` and the like at 16,
        // `>>>>>>> conflict ends\n` 22.
        assert_eq!(d.marker_bytes(), 17 + 5 * 16 + 22);
    }

    #[test]
    fn marker_bytes_grow_with_the_width_without_building_the_markers() {
        const RUN: usize = 100_000;
        let left = format!("{}\n", "<".repeat(RUN));
        let d = doc("a\n", &left, "b\n");
        let width = (RUN + 1) as u64;
        // Four marker lines; labels ` left`, ` base`, ` right`; four newlines.
        assert_eq!(d.marker_bytes(), 4 * width + 5 + 5 + 6 + 4);
    }

    #[test]
    fn marker_length_follows_the_longest_run_in_any_input() {
        assert_eq!(doc("=========\na\n", "=========\nL\n", "=========\nR\n").marker_length(), 10);
        assert_eq!(doc("a\n", "<<<<<<\n", ">>>>>>\n").marker_length(), DEFAULT_MARKER_LENGTH);
        assert_eq!(doc("a\n", "|||||||\n", "b\n").marker_length(), 8);
        // A run counts only at the start of a line, and only of one character.
        assert_eq!(doc("a\n", "x<<<<<<<<\n", "<<<<===\n").marker_length(), DEFAULT_MARKER_LENGTH);
    }

    #[test]
    fn a_longer_requested_length_wins_and_a_shorter_one_still_grows() {
        let with = |marker_length| {
            let options = MergeOptions { marker_length, ..MergeOptions::default() };
            doc_with("a\n", "<<<<<<<\n", "<<<<<\n", options).marker_length()
        };
        assert_eq!(with(9), 9);
        assert_eq!(with(5), 8);
        assert_eq!(with(8), 8);
    }

    fn merge_style() -> MergeOptions {
        MergeOptions { marker_style: MarkerStyle::Merge, ..MergeOptions::default() }
    }

    #[test]
    fn merge_style_drops_the_base_section_and_its_marker() {
        let d = doc_with("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n", merge_style());
        assert_eq!(
            d.output(),
            Output::Conflicted("a\n<<<<<<< left\nL\n=======\nR\n>>>>>>> right\nc\n".to_owned())
        );
    }

    #[test]
    fn merge_style_keeps_crlf_markers_and_an_empty_side() {
        let d = doc_with("a\r\nb\r\n", "a\r\n", "a\r\nR\r\n", merge_style());
        assert_eq!(
            d.output().into_text(),
            "a\r\n<<<<<<< left\r\n=======\r\nR\r\n>>>>>>> right\r\n"
        );
    }

    #[test]
    fn merge_style_leaves_a_resolved_merge_alone() {
        let d = doc_with("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n", merge_style());
        assert_eq!(d.output(), Output::Resolved("A\nb\nC\n".to_owned()));
    }

    #[test]
    fn the_default_marker_style_is_diff3() {
        assert_eq!(MergeOptions::default().marker_style, MarkerStyle::Diff3);
    }

    #[test]
    fn more_than_two_sides_keep_jj_snapshot_markers_in_merge_style() {
        let abc = "a\nb\n";
        let inputs = Inputs::new(
            vec![text("a\nX\n"), text(abc), text("a\nY\n")],
            vec![text(abc), text(abc)],
        )
        .expect("three sides");
        let d = MergeDocument::new(inputs, merge_style(), Labels::none()).expect("no labels");
        assert_eq!(
            d.output().into_text(),
            "a\n<<<<<<< conflict\n+++++++ side #1\nX\n------- base #1\nb\n+++++++ side #2\nb\n\
             ------- base #2\nb\n+++++++ side #3\nY\n>>>>>>> conflict ends\n"
        );
    }

    #[test]
    fn crlf_file_gets_crlf_markers() {
        let d = doc("a\r\nb\r\n", "a\r\nL\r\n", "a\r\nR\r\n");
        assert_eq!(
            d.output().into_text(),
            "a\r\n<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n>>>>>>> right\r\n"
        );
    }

    #[test]
    fn a_side_whose_line_before_the_conflict_ends_in_lf_gives_lf_markers() {
        // Only a whitespace mode lets the line before a conflict differ between sides. The
        // unchanged first line also takes right's bytes, as right changed it.
        let options = MergeOptions {
            diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        let d = doc_with("a\r\nb\r\n", "a\r\nL\r\n", "a\nR\r\n", options);
        assert_eq!(
            d.output().into_text(),
            "a\n<<<<<<< left\nL\r\n||||||| base\nb\r\n=======\nR\r\n>>>>>>> right\n"
        );
    }

    #[test]
    fn a_conflict_at_the_first_line_reads_each_sides_first_line() {
        let crlf = doc("b\r\n", "L\r\n", "R\r\n");
        assert_eq!(
            crlf.output().into_text(),
            "<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n>>>>>>> right\r\n"
        );
        let lf = doc("b\r\n", "L\r\n", "R\n");
        assert_eq!(
            lf.output().into_text(),
            "<<<<<<< left\nL\r\n||||||| base\nb\r\n=======\nR\n>>>>>>> right\n"
        );
    }

    #[test]
    fn a_line_without_a_newline_settles_nothing() {
        let d = doc("b\r\n", "L", "R\r\n");
        assert_eq!(
            d.output().into_text(),
            "<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n>>>>>>> right\r\n"
        );
    }

    #[test]
    fn add_add_markers_end_in_lf_because_base_has_no_first_line() {
        let d = doc("", "L\r\n", "R\r\n");
        assert_eq!(
            d.output().into_text(),
            "<<<<<<< left\nL\r\n||||||| base\n=======\nR\r\n>>>>>>> right\n"
        );
    }

    #[test]
    fn a_section_without_a_final_newline_gets_one_in_the_markers_ending() {
        let d = doc("a\nb", "a\nL", "a\nR");
        assert_eq!(
            d.output().into_text(),
            "a\n<<<<<<< left\nL\n||||||| base\nb\n=======\nR\n>>>>>>> right\n"
        );
    }

    #[test]
    fn more_than_two_sides_use_jj_snapshot_markers() {
        let abc = "a\nb\n";
        let inputs = Inputs::new(
            vec![text("a\nX\n"), text(abc), text("a\nY\n")],
            vec![text(abc), text(abc)],
        )
        .expect("three sides");
        let mut d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        assert_eq!(
            d.output(),
            Output::Conflicted(
                "a\n<<<<<<< conflict\n+++++++ side #1\nX\n------- base #1\nb\n+++++++ side #2\nb\n\
                 ------- base #2\nb\n+++++++ side #3\nY\n>>>>>>> conflict ends\n"
                    .to_owned()
            )
        );
        d.apply(toggle(1, Source::Side(2))).expect("side 2");
        d.apply(toggle(1, Source::Base(1))).expect("base 1");
        assert_eq!(d.output(), Output::Resolved("a\nY\nb\n".to_owned()));
    }

    #[test]
    fn snapshot_markers_grow_past_their_own_characters_and_diff3_markers_do_not() {
        let ab = "a\nb\n";
        let inputs =
            Inputs::new(vec![text("+++++++\nX\n"), text(ab), text(ab)], vec![text(ab), text(ab)])
                .expect("three sides");
        let d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        assert_eq!(d.marker_length(), 8);
        assert_eq!(doc("a\n", "+++++++\n", "-------\n").marker_length(), 7);
    }

    #[test]
    fn snapshot_markers_use_labels_when_given() {
        let abc = "a\nb\n";
        let inputs = Inputs::new(
            vec![text("a\nX\n"), text(abc), text("a\nY\n")],
            vec![text(abc), text(abc)],
        )
        .expect("three sides");
        let labels = Labels::new(
            vec!["s0".to_owned(), "s1".to_owned(), "s2".to_owned()],
            vec!["b0".to_owned(), "b1".to_owned()],
        );
        let d = MergeDocument::new(inputs, MergeOptions::default(), labels).expect("labels fit");
        assert_eq!(
            d.output().into_text(),
            "a\n<<<<<<< conflict\n+++++++ s0\nX\n------- b0\nb\n+++++++ s1\nb\n------- b1\nb\n\
             +++++++ s2\nY\n>>>>>>> conflict ends\n"
        );
    }

    // Whitespace modes (spec §4.2): equality only, never bytes.

    #[test]
    fn a_whitespace_only_change_keeps_the_changed_sides_bytes_line_by_line() {
        let options = MergeOptions {
            diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        // Line 0: left changed. Line 1: right changed. Line 2: both changed, left wins.
        let d = doc_with("a\nb\nc\n", "a \nb\nc \n", "a\nb\t\nc\t\n", options);
        assert_eq!(d.regions().len(), 1);
        assert_eq!(d.output(), Output::Resolved("a \nb\t\nc \n".to_owned()));
    }

    #[test]
    fn jj_mode_keeps_the_changed_sides_bytes_as_git_mode_does() {
        let options = MergeOptions {
            semantics: Semantics::Jj,
            diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        let d = doc_with("a\nb\nc\n", "a \nb\nc \n", "a\nb\t\nc\t\n", options.clone());
        assert_eq!(d.regions().len(), 1);
        assert_eq!(d.output(), Output::Resolved("a \nb\t\nc \n".to_owned()));
        // jj would keep base's `a`; triad takes left's changed bytes, then right's change.
        let d = doc_with("a\nb\n", "a \nb\n", "a\nB\n", options);
        assert_eq!(d.output(), Output::Resolved("a \nB\n".to_owned()));
    }

    #[test]
    fn sides_equal_under_the_mode_take_lefts_bytes() {
        let options = MergeOptions {
            diff: DiffOptions { whitespace: Whitespace::Trailing, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        let d = doc_with("a\nb\n", "a\nB \n", "a\nB\n", options);
        assert_eq!(d.regions()[1].kind, Kind::AllSame);
        assert_eq!(d.output(), Output::Resolved("a\nB \n".to_owned()));
    }

    #[test]
    fn a_side_converted_to_lf_merges_cleanly_when_line_endings_are_ignored() {
        let (base, left, right) = ("a\r\nb\r\nc\r\n", "a\nb\nc\n", "a\r\nB\r\nc\r\n");
        let compare = doc_with(base, left, right, MergeOptions::default());
        assert!(
            matches!(compare.output(), Output::Conflicted(_)),
            "left changed every line by its ending"
        );
        for semantics in [Semantics::Git, Semantics::Jj] {
            let options = MergeOptions {
                semantics,
                diff: DiffOptions {
                    line_endings: LineEndingRule::Ignore,
                    ..DiffOptions::default()
                },
                ..MergeOptions::default()
            };
            // Left's endings on the lines only left changed; right's change with its own.
            assert_eq!(
                doc_with(base, left, right, options).output(),
                Output::Resolved("a\nB\r\nc\n".to_owned()),
                "{semantics:?}"
            );
        }
    }

    #[test]
    fn sides_that_differ_only_in_case_agree_when_case_is_ignored_and_left_s_bytes_win() {
        let conflicted = doc_with("a\nb\n", "a\nC\n", "a\nc\n", MergeOptions::default());
        assert!(matches!(conflicted.output(), Output::Conflicted(_)), "C and c differ");
        for semantics in [Semantics::Git, Semantics::Jj] {
            let options = MergeOptions {
                semantics,
                diff: DiffOptions { case: CaseRule::Ignore, ..DiffOptions::default() },
                ..MergeOptions::default()
            };
            let d = doc_with("a\nb\n", "a\nC\n", "a\nc\n", options);
            assert_eq!(d.regions()[1].kind, Kind::AllSame, "{semantics:?}");
            assert_eq!(d.output(), Output::Resolved("a\nC\n".to_owned()), "{semantics:?}");
        }
    }

    #[test]
    fn a_side_that_only_changed_case_merges_cleanly_when_case_is_ignored() {
        let (base, left, right) = ("A\nB\nC\n", "a\nb\nc\n", "A\nX\nC\n");
        let compare = doc_with(base, left, right, MergeOptions::default());
        assert!(matches!(compare.output(), Output::Conflicted(_)), "left changed every line");
        for semantics in [Semantics::Git, Semantics::Jj] {
            let options = MergeOptions {
                semantics,
                diff: DiffOptions { case: CaseRule::Ignore, ..DiffOptions::default() },
                ..MergeOptions::default()
            };
            // Left's case on the lines only left changed; right's change on the line it changed.
            assert_eq!(
                doc_with(base, left, right, options).output(),
                Output::Resolved("a\nX\nc\n".to_owned()),
                "{semantics:?}"
            );
        }
    }

    #[test]
    fn sides_that_differ_only_in_pattern_matches_agree_and_left_s_bytes_win() {
        let (base, left, right) = ("v1 // a\nb\n", "v1 // L\nb\n", "v1 // R\nB\n");
        let conflicted = doc_with(base, left, right, MergeOptions::default());
        assert!(matches!(conflicted.output(), Output::Conflicted(_)), "the comments differ");
        for semantics in [Semantics::Git, Semantics::Jj] {
            let options = MergeOptions {
                semantics,
                diff: DiffOptions {
                    patterns: crate::pattern::Patterns::new(["//.*"]).expect("valid"),
                    ..DiffOptions::default()
                },
                ..MergeOptions::default()
            };
            // Line 1 compares equal on every side: left's changed bytes. Line 2: right's change.
            assert_eq!(
                doc_with(base, left, right, options).output(),
                Output::Resolved("v1 // L\nB\n".to_owned()),
                "{semantics:?}"
            );
        }
    }

    // Offsets

    #[test]
    fn region_at_byte_skips_empty_regions_and_ends_on_the_last() {
        let mut d = conflict();
        let at = |d: &MergeDocument, offsets: &[usize]| -> Vec<usize> {
            offsets.iter().map(|&o| d.region_at_byte(ByteOffset::new(o)).get()).collect()
        };
        assert_eq!(at(&d, &[0, 1, 2, 5, 6, 7, 8]), [0, 0, 1, 1, 2, 2, 2]);
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
        assert_eq!(at(&d, &[0, 1, 2, 3, 4]), [0, 0, 2, 2, 2]);
    }

    #[test]
    #[should_panic(expected = "byte 9 is past the end of the result (8 bytes)")]
    fn region_at_byte_past_the_end_panics() {
        let _ = conflict().region_at_byte(ByteOffset::new(UNRESOLVED_END + 3));
    }

    #[test]
    fn line_of_byte_counts_only_lf() {
        let d = doc("a\rb\nc\n", "a\rb\nc\n", "a\rb\nc\n");
        let lines: Vec<usize> = (0..=6).map(|o| d.line_of_byte(ByteOffset::new(o)).get()).collect();
        assert_eq!(lines, [0, 0, 0, 0, 1, 1, 2]);
    }

    #[test]
    fn typed_ending_comes_from_base() {
        assert_eq!(doc("a\r\n", "a\n", "a\n").typed_ending(), LineEnding::CrLf);
        assert_eq!(doc("", "a\r\n", "b\r\n").typed_ending(), LineEnding::CrLf);
        assert_eq!(doc("a", "b", "c").typed_ending(), LineEnding::Lf);
    }

    // Labels

    #[test]
    fn labels_give_only_non_empty_names_in_range() {
        let l = Labels::new(vec!["L".to_owned(), String::new()], vec!["B".to_owned()]);
        assert_eq!(
            [l.side(0), l.side(1), l.side(2)],
            [Some("L"), None, None],
            "named, empty, out of range"
        );
        assert_eq!([l.base(0), l.base(1)], [Some("B"), None]);
        let none = Labels::none();
        assert_eq!([none.side(0), none.base(0)], [None, None]);
    }

    // Edits (spec §4.5)

    fn edit(patches: &[(Range<usize>, &str)]) -> Command {
        Command::Edit(EditBatch(patches.iter().map(|(r, t)| patch(r.clone(), t)).collect()))
    }

    fn insert(at: usize, text: &str) -> Command {
        edit(&[(at..at, text)])
    }

    #[expect(clippy::unnecessary_wraps, reason = "compared with `apply`'s result")]
    fn restructured(patches: Vec<TextPatch>) -> Result<Applied, CommandError> {
        Ok(Applied { patches, regions_changed: true })
    }

    fn bytes(d: &MergeDocument) -> Vec<Range<usize>> {
        d.region_ixs().map(|r| d.region_bytes(r)).collect()
    }

    /// Regions `A\n` (left changed), `b\n` (unchanged) and `C\n` (right changed).
    fn three_lines() -> MergeDocument {
        doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n")
    }

    const AUTO: Resolution = Resolution::Auto;
    const EDITED: Resolution = Resolution::Edited;

    #[test]
    fn an_edit_inside_one_region_makes_it_edited() {
        let mut d = three_lines();
        assert_eq!(d.apply(insert(3, "x")), applied(vec![]));
        assert_eq!(d.output(), Output::Resolved("A\nbx\nC\n".to_owned()));
        assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..5, 5..7]);
        assert_eq!(d.apply(edit(&[(2..3, "yy")])), applied(vec![]));
        assert_eq!(text_of(&d), "A\nyyx\nC\n");
        assert_eq!(d.regions(), three_lines().regions());
    }

    #[test]
    fn an_edit_across_a_boundary_merges_the_regions_it_touches() {
        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(1..3, "")])), restructured(vec![]));
        assert_eq!(d.output(), Output::Resolved("A\nC\n".to_owned()));
        assert_eq!(
            d.regions(),
            [
                Region { kind: Kind::OneSide(LEFT), bases: vec![0..2], sides: vec![0..2, 0..2] },
                three_lines().regions()[2].clone(),
            ]
        );
        assert_eq!(d.resolutions(), [EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..4]);
    }

    #[test]
    fn a_merge_that_takes_in_a_conflict_is_a_conflict() {
        let mut d = conflict();
        assert_eq!(d.apply(edit(&[(1..3, "")])), restructured(vec![]));
        assert_eq!(d.output(), Output::Resolved("a\nR\nc\n".to_owned()));
        assert_eq!(
            d.regions()[0],
            Region { kind: Kind::Conflict, bases: vec![0..2], sides: vec![0..2, 0..2] }
        );
        assert_eq!(d.resolutions(), [EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..UNRESOLVED_END - 2, UNRESOLVED_END - 2..UNRESOLVED_END]);
    }

    #[test]
    fn patches_that_share_a_region_merge_every_region_they_touch() {
        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(1..3, ""), (3..5, "")])), restructured(vec![]));
        assert_eq!(d.output(), Output::Resolved("A\n".to_owned()));
        assert_eq!(d.resolutions(), [EDITED]);
        assert_eq!(bytes(&d), [0..2]);

        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(1..3, ""), (4..4, "z")])), restructured(vec![]));
        assert_eq!(text_of(&d), "A\nzC\n");
        assert_eq!(d.resolutions(), [EDITED, EDITED]);
        assert_eq!(bytes(&d), [0..2, 2..5]);
    }

    #[test]
    fn an_insertion_at_a_line_start_boundary_goes_to_the_region_after_it() {
        let cases = [
            (0, "xA\nb\nC\n", [EDITED, AUTO, AUTO]),
            (2, "A\nxb\nC\n", [AUTO, EDITED, AUTO]),
            (6, "A\nb\nC\nx", [AUTO, AUTO, EDITED]),
        ];
        for (at, text, resolutions) in cases {
            let mut d = three_lines();
            assert_eq!(d.apply(insert(at, "x")), applied(vec![]), "at {at}");
            assert_eq!(text_of(&d), text);
            assert_eq!(d.resolutions(), resolutions, "at {at}");
        }
    }

    #[test]
    fn typing_into_an_empty_region_between_two_others_stays_in_it() {
        let mut d = conflict();
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
        d.apply(insert(2, "x")).expect("x");
        assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..3, 3..5]);
        // Mid-line, the text joins the region the line started in.
        d.apply(insert(3, "y")).expect("y");
        d.apply(insert(4, "\n")).expect("newline");
        assert_eq!(text_of(&d), "a\nxy\nc\n");
        assert_eq!(bytes(&d), [0..2, 2..5, 5..7]);
        // After the newline, the boundary is at a line start again.
        d.apply(insert(5, "z")).expect("z");
        assert_eq!(d.resolutions(), [AUTO, EDITED, EDITED]);
        assert_eq!(bytes(&d), [0..2, 2..5, 5..8]);
    }

    #[test]
    fn an_insertion_goes_to_the_first_of_several_empty_regions() {
        let mut d = conflict();
        d.apply(Command::Clear { region: RegionIx::new(0) }).expect("clear 0");
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear 1");
        d.apply(insert(0, "x")).expect("x");
        assert_eq!(d.resolutions(), [EDITED, Resolution::Pick(vec![]), AUTO]);
        assert_eq!(bytes(&d), [0..1, 1..1, 1..3]);
    }

    #[test]
    fn an_insertion_at_a_line_start_inside_a_region_stays_in_it() {
        let mut d = conflict();
        d.apply(toggle(1, L)).expect("left");
        d.apply(toggle(1, R)).expect("right");
        d.apply(Command::Clear { region: RegionIx::new(2) }).expect("clear");
        // The empty region 2 sits at 6, past the insertion.
        d.apply(insert(4, "x")).expect("x");
        assert_eq!(text_of(&d), "a\nL\nxR\n");
        assert_eq!(d.resolutions(), [AUTO, EDITED, Resolution::Pick(vec![])]);
        assert_eq!(bytes(&d), [0..2, 2..7, 7..7]);
    }

    #[test]
    fn an_empty_last_region_takes_text_typed_at_the_end() {
        let mut d = doc("a\n", "a\nL\n", "a\nR\n");
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
        d.apply(insert(2, "x")).expect("x");
        assert_eq!(d.resolutions(), [AUTO, EDITED]);
        assert_eq!(bytes(&d), [0..2, 2..3]);
    }

    #[test]
    fn an_insertion_at_a_mid_line_boundary_joins_the_region_before() {
        let mut d = three_lines();
        d.apply(edit(&[(1..2, "")])).expect("join lines");
        assert_eq!(text_of(&d), "Ab\nC\n");
        d.apply(insert(1, "z")).expect("z");
        assert_eq!(text_of(&d), "Azb\nC\n");
        assert_eq!(d.resolutions(), [EDITED, AUTO, AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..4, 4..6]);
    }

    #[test]
    fn typing_into_an_unresolved_conflict_edits_the_text_it_shows() {
        let mut d = conflict();
        assert_eq!(d.apply(insert(3, "x")), applied(vec![]));
        assert_eq!(d.output(), Output::Resolved("a\nLx\nR\nc\n".to_owned()));
        assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
        assert_eq!(d.region_bytes(RegionIx::new(1)), 2..UNRESOLVED_END + 1);
        d.apply(Command::Undo).expect("undo");
        assert_eq!(d.resolutions()[1], Resolution::Unresolved);
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
    }

    #[test]
    fn deleting_a_whole_region_leaves_an_empty_edited_region() {
        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(2..4, "")])), applied(vec![]));
        assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..2, 2..4]);
        d.apply(insert(2, "q")).expect("q");
        assert_eq!(text_of(&d), "A\nqC\n");
        assert_eq!(bytes(&d), [0..2, 2..3, 3..5]);
    }

    #[test]
    fn a_paste_over_a_whole_region_edits_only_that_region() {
        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(2..4, "p\nq\n")])), applied(vec![]));
        assert_eq!(text_of(&d), "A\np\nq\nC\n");
        assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..6, 6..8]);
    }

    /// `a`, then left's `L` picked, in a CRLF file.
    fn crlf_picked() -> MergeDocument {
        let mut d = doc("a\r\nb\r\n", "a\r\nL\r\n", "a\r\nR\r\n");
        d.apply(toggle(1, L)).expect("left");
        d
    }

    #[test]
    fn a_newline_typed_into_a_crlf_file_gets_a_carriage_return() {
        let mut d = crlf_picked();
        assert_eq!(d.apply(insert(4, "\n")), applied(vec![patch(4..4, "\r")]));
        assert_eq!(text_of(&d), "a\r\nL\r\n\r\n");
        assert_eq!(d.region_bytes(RegionIx::new(1)), 3..8);
        assert_eq!(d.apply(Command::Undo), applied(vec![patch(4..6, "")]));
        assert_eq!(text_of(&d), "a\r\nL\r\n");
        assert_eq!(d.apply(Command::Redo), applied(vec![patch(4..4, "\r\n")]));
        assert_eq!(text_of(&d), "a\r\nL\r\n\r\n");
    }

    #[test]
    fn a_paste_into_a_crlf_file_gets_crlf_endings() {
        let mut d = crlf_picked();
        assert_eq!(d.apply(insert(3, "x\ny\n")), applied(vec![patch(4..6, "\r\ny\r")]));
        assert_eq!(text_of(&d), "a\r\nx\r\ny\r\nL\r\n");
        assert_eq!(d.apply(insert(3, "u\r\n")), applied(vec![]));
        assert_eq!(text_of(&d), "a\r\nu\r\nx\r\ny\r\nL\r\n");
    }

    #[test]
    fn a_paste_into_an_lf_file_gets_lf_endings_and_keeps_a_lone_cr() {
        let mut d = conflict();
        assert_eq!(d.apply(insert(2, "x\r\ny\r")), applied(vec![patch(3..4, "")]));
        assert_eq!(text_of(&d), format!("a\nx\ny\r{UNRESOLVED}c\n"));
        assert_eq!(d.region_bytes(RegionIx::new(1)), 2..UNRESOLVED_END + 4);
    }

    #[test]
    fn undoing_a_delete_across_three_regions_restores_them() {
        let mut d = three_lines();
        d.apply(toggle(1, R)).expect("right");
        assert_eq!(d.apply(edit(&[(1..5, "")])), restructured(vec![]));
        assert_eq!(d.output(), Output::Resolved("A\n".to_owned()));
        assert_eq!(
            d.regions(),
            [Region { kind: Kind::OneSide(LEFT), bases: vec![0..3], sides: vec![0..3, 0..3] }]
        );
        assert_eq!(d.resolutions(), [EDITED]);
        assert_eq!(d.apply(Command::Undo), restructured(vec![patch(1..1, "\nb\nC")]));
        assert_eq!(d.regions(), three_lines().regions());
        assert_eq!(d.resolutions(), [AUTO, Resolution::Pick(vec![R]), AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..4, 4..6]);
        assert_eq!(d.apply(Command::Redo), restructured(vec![patch(1..5, "")]));
        assert_eq!(d.resolutions(), [EDITED]);
        assert_eq!(bytes(&d), [0..2]);
    }

    #[test]
    fn a_pick_replaces_an_edit_and_undo_restores_it() {
        let mut d = conflict();
        let edited = "Lx\nR\n";
        d.apply(insert(3, "x")).expect("x");
        assert_eq!(d.apply(toggle(1, L)), applied(vec![patch(2..UNRESOLVED_END + 1, "L\n")]));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
        assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, edited)]));
        assert_eq!(d.resolutions()[1], EDITED);
    }

    #[test]
    fn picks_and_edits_share_one_history() {
        let mut d = conflict();
        d.apply(toggle(1, L)).expect("left");
        d.apply(insert(3, "!")).expect("!");
        assert_eq!(d.apply(toggle(1, R)), applied(vec![patch(2..5, "R\n")]));
        let steps = [
            (Command::Undo, patch(2..4, "L!\n"), EDITED),
            (Command::Undo, patch(3..4, ""), Resolution::Pick(vec![L])),
            (Command::Undo, patch(2..4, UNRESOLVED), Resolution::Unresolved),
            (Command::Redo, patch(2..UNRESOLVED_END, "L\n"), Resolution::Pick(vec![L])),
            (Command::Redo, patch(3..3, "!"), EDITED),
            (Command::Redo, patch(2..5, "R\n"), Resolution::Pick(vec![R])),
        ];
        for (n, (command, patch, resolution)) in steps.into_iter().enumerate() {
            assert_eq!(d.apply(command), applied(vec![patch]), "step {n}");
            assert_eq!(d.resolutions()[1], resolution, "step {n}");
        }
        assert_eq!(text_of(&d), "a\nR\nc\n");
    }

    #[test]
    fn an_edit_drops_the_redo_history() {
        let mut d = conflict();
        d.apply(toggle(1, L)).expect("left");
        d.apply(Command::Undo).expect("undo");
        d.apply(insert(2, "x")).expect("x");
        assert_eq!(d.apply(Command::Redo), applied(vec![]));
        assert_eq!(text_of(&d), format!("a\nx{UNRESOLVED}c\n"));
    }

    #[test]
    fn empty_batches_and_empty_patches_change_nothing_and_record_nothing() {
        let mut d = conflict();
        d.apply(toggle(1, L)).expect("left");
        assert_eq!(d.apply(edit(&[])), applied(vec![]));
        assert_eq!(d.apply(edit(&[(3..3, "")])), applied(vec![]));
        assert_eq!(d.resolutions()[1], Resolution::Pick(vec![L]));
        assert_eq!(d.apply(Command::Undo), applied(vec![patch(2..4, UNRESOLVED)]));
    }

    // Undo grouping

    fn undo_all(d: &mut MergeDocument) -> Vec<Vec<TextPatch>> {
        std::iter::from_fn(|| {
            let applied = d.apply(Command::Undo).expect("undo");
            (!applied.patches.is_empty()).then_some(applied.patches)
        })
        .collect()
    }

    #[test]
    fn typing_abc_is_one_undo_step() {
        let mut d = conflict();
        for (at, c) in [(2, "a"), (3, "b"), (4, "c")] {
            d.apply(insert(at, c)).expect("typed");
        }
        assert_eq!(undo_all(&mut d), [vec![patch(2..5, "")]]);
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
        assert_eq!(d.resolutions()[1], Resolution::Unresolved);
    }

    #[test]
    fn a_newline_breaks_typing_into_three_undo_steps() {
        let mut d = conflict();
        for (at, c) in [(2, "a"), (3, "b"), (4, "\n"), (5, "c")] {
            d.apply(insert(at, c)).expect("typed");
        }
        assert_eq!(
            undo_all(&mut d),
            [vec![patch(5..6, "")], vec![patch(4..5, "")], vec![patch(2..4, "")]]
        );
    }

    #[test]
    fn a_paste_is_one_undo_step() {
        let mut d = conflict();
        d.apply(insert(2, "x\ny\n")).expect("paste");
        assert_eq!(undo_all(&mut d), [vec![patch(2..6, "")]]);
    }

    #[test]
    fn typing_away_from_the_caret_starts_a_new_step() {
        let mut d = conflict();
        d.apply(insert(2, "a")).expect("a");
        d.apply(insert(4, "b")).expect("b");
        assert_eq!(undo_all(&mut d), [vec![patch(4..5, "")], vec![patch(2..3, "")]]);
    }

    #[test]
    fn typing_after_another_command_starts_a_new_step() {
        let mut d = conflict();
        d.apply(insert(2, "a")).expect("a");
        d.apply(toggle(2, B)).expect("base");
        d.apply(Command::Undo).expect("undo base");
        d.apply(insert(3, "b")).expect("b");
        assert_eq!(undo_all(&mut d), [vec![patch(3..4, "")], vec![patch(2..3, "")]]);
    }

    #[test]
    fn typing_after_undo_and_redo_starts_a_new_step() {
        let mut d = conflict();
        d.apply(insert(2, "a")).expect("a");
        d.apply(Command::Undo).expect("undo");
        d.apply(Command::Redo).expect("redo");
        d.apply(insert(3, "b")).expect("b");
        assert_eq!(undo_all(&mut d), [vec![patch(3..4, "")], vec![patch(2..3, "")]]);
    }

    #[test]
    fn two_insertions_in_one_region_lengthen_it_by_both() {
        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(2..2, "x"), (3..3, "yz")])), applied(vec![]));
        assert_eq!(text_of(&d), "A\nxbyz\nC\n");
        assert_eq!(d.resolutions(), [AUTO, EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..2, 2..7, 7..9]);
    }

    #[test]
    fn a_merged_run_is_as_long_as_every_patch_in_it_leaves() {
        // The first patch joins regions 0 and 1; the second inserts into region 1.
        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(1..3, "q"), (3..3, "yz")])), restructured(vec![]));
        assert_eq!(text_of(&d), "Aqyz\nC\n");
        assert_eq!(d.resolutions(), [EDITED, AUTO]);
        assert_eq!(bytes(&d), [0..5, 5..7]);
    }

    #[test]
    fn a_three_cursor_batch_is_one_undo_step() {
        let mut d = three_lines();
        assert_eq!(d.apply(edit(&[(0..0, "x"), (2..2, "x"), (4..4, "x")])), applied(vec![]));
        assert_eq!(text_of(&d), "xA\nxb\nxC\n");
        assert_eq!(d.resolutions(), [EDITED, EDITED, EDITED]);
        assert_eq!(undo_all(&mut d), [vec![patch(0..1, ""), patch(3..4, ""), patch(6..7, "")]]);
        assert_eq!(d.output(), Output::Resolved("A\nb\nC\n".to_owned()));
        assert_eq!(d.resolutions(), [AUTO, AUTO, AUTO]);
    }

    // Edit errors

    #[test]
    fn malformed_batches_fail_and_change_nothing() {
        let mut d = conflict();
        let (start, end) = (3, 2);
        let cases = [
            (
                edit(&[(0..2, ""), (1..3, "")]),
                CommandError::Edit(BatchError::OutOfOrder { index: 1 }),
            ),
            (
                edit(&[(4..4, "x"), (2..2, "y")]),
                CommandError::Edit(BatchError::OutOfOrder { index: 1 }),
            ),
            (
                edit(&[(0..0, "x"), (57..59, "")]),
                CommandError::Edit(BatchError::BadRange { range: 57..59, len: UNRESOLVED_END + 2 }),
            ),
            (
                edit(&[(start..end, "")]),
                CommandError::Edit(BatchError::BadRange {
                    range: start..end,
                    len: UNRESOLVED_END + 2,
                }),
            ),
        ];
        for (command, error) in cases {
            assert_eq!(d.apply(command), Err(error));
        }
        assert_eq!(d.output(), Output::Conflicted(format!("a\n{MARKERS}c\n")));
        assert_eq!(d.apply(Command::Undo), applied(vec![]));
    }

    #[test]
    fn an_edit_inside_a_character_fails() {
        let mut d = doc("é\n", "é\nL\n", "é\nR\n");
        let before = text_of(&d);
        assert_eq!(
            d.apply(insert(1, "x")),
            Err(CommandError::Edit(BatchError::NotCharBoundary { offset: 1 }))
        );
        assert_eq!(
            d.apply(edit(&[(0..1, "")])),
            Err(CommandError::Edit(BatchError::NotCharBoundary { offset: 1 }))
        );
        assert_eq!(text_of(&d), before);
    }

    #[test]
    fn offsets_follow_a_sequence_of_edits() {
        let mut d = three_lines();
        d.apply(insert(2, "x\ry")).expect("lone CR stays");
        d.apply(edit(&[(0..2, "")])).expect("empty region 0");
        assert_eq!(text_of(&d), "x\ryb\nC\n");
        assert_eq!(bytes(&d), [0..0, 0..5, 5..7]);
        let at: Vec<usize> = (0..=7).map(|o| d.region_at_byte(ByteOffset::new(o)).get()).collect();
        assert_eq!(at, [1, 1, 1, 1, 1, 2, 2, 2]);
        let lines: Vec<usize> = (0..=7).map(|o| d.line_of_byte(ByteOffset::new(o)).get()).collect();
        assert_eq!(lines, [0, 0, 0, 0, 0, 1, 1, 2]);
        d.apply(insert(0, "w")).expect("into empty region 0");
        assert_eq!(bytes(&d), [0..1, 1..6, 6..8]);
    }

    // Syntax-aware boundaries (docs/DESIGN.md §B5.8). Left's shared m is at
    // bytes 4..6.
    const DEEP_LEFT: &str = "a\nX\nm\nY\nz\n";

    fn deep_inputs() -> Inputs {
        three("a\np\nq\nz\n", DEEP_LEFT, "a\nZ\nm\nW\nz\n")
    }

    fn region(kind: Kind, base: Range<usize>, left: Range<usize>, right: Range<usize>) -> Region {
        Region { kind, bases: vec![base], sides: vec![left, right] }
    }

    #[test]
    fn syntax_boundaries_apply_only_with_the_option_on() {
        let marked = Marked(vec![(DEEP_LEFT, node(3..5))]);
        let on = MergeOptions {
            refine: Refine::Deep,
            syntax_boundaries: true,
            ..MergeOptions::default()
        };
        let off = MergeOptions { syntax_boundaries: false, ..on.clone() };
        let split = [
            region(Kind::Unchanged, 0..1, 0..1, 0..1),
            region(Kind::Conflict, 1..1, 1..2, 1..2),
            region(Kind::AllSame, 1..1, 2..3, 2..3),
            region(Kind::Conflict, 1..3, 3..4, 3..4),
            region(Kind::Unchanged, 3..4, 4..5, 4..5),
        ];
        let whole = [
            region(Kind::Unchanged, 0..1, 0..1, 0..1),
            region(Kind::Conflict, 1..3, 1..4, 1..4),
            region(Kind::Unchanged, 3..4, 4..5, 4..5),
        ];
        let open = |options, boundaries: Option<&dyn Boundaries>| {
            MergeDocument::new_bounded(deep_inputs(), options, Labels::none(), boundaries)
                .expect("no labels")
                .regions()
                .to_vec()
        };
        assert_eq!(open(on.clone(), None), split, "no grammar");
        assert_eq!(open(off, Some(&marked)), split, "the option off");
        assert_eq!(open(on, Some(&marked)), whole);
    }

    // Output line endings (`docs/DESIGN.md` §E5).

    const ENDINGS: [OutputEnding; 4] =
        [OutputEnding::Keep, OutputEnding::Base, OutputEnding::Lf, OutputEnding::CrLf];

    fn saved(d: &MergeDocument, ending: OutputEnding) -> String {
        d.output_with(ending).into_text()
    }

    /// Base in CRLF; left changes `b` to `B` with LF; right keeps base.
    fn crlf_base_lf_edit() -> MergeDocument {
        doc("a\r\nb\r\nc\r\n", "a\r\nB\nc\r\n", "a\r\nb\r\nc\r\n")
    }

    #[test]
    fn keep_takes_each_regions_bytes_and_the_others_make_one_ending() {
        let d = crlf_base_lf_edit();
        assert_eq!(saved(&d, OutputEnding::Keep), "a\r\nB\nc\r\n");
        assert_eq!(saved(&d, OutputEnding::Base), "a\r\nB\r\nc\r\n");
        assert_eq!(saved(&d, OutputEnding::Lf), "a\nB\nc\n");
        assert_eq!(saved(&d, OutputEnding::CrLf), "a\r\nB\r\nc\r\n");
        assert!(d.output_with(OutputEnding::Lf).is_resolved());
    }

    #[test]
    fn markers_and_sections_of_a_conflict_take_the_ending_too() {
        let output = conflict().output_with(OutputEnding::CrLf);
        assert_eq!(
            output,
            Output::Conflicted(
                "a\r\n<<<<<<< left\r\nL\r\n||||||| base\r\nb\r\n=======\r\nR\r\n\
                 >>>>>>> right\r\nc\r\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_last_line_without_a_newline_stays_without_one() {
        let d = doc("a\nb", "a\nb", "a\nb");
        for ending in ENDINGS {
            assert!(saved(&d, ending).ends_with('b'), "{ending:?}");
        }
        assert_eq!(saved(&d, OutputEnding::CrLf), "a\r\nb");
    }

    /// The sides and bases jj-lib reads back from `output` with `sides` sides.
    fn jj_reads(output: &str, sides: usize) -> (Vec<String>, Vec<String>) {
        let hunks =
            jj_core::conflicts::parse_conflict(output.as_bytes(), sides, DEFAULT_MARKER_LENGTH)
                .expect("jj parses the markers");
        let mut adds = vec![String::new(); sides];
        let mut removes = vec![String::new(); sides - 1];
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).expect("UTF-8");
        for hunk in &hunks {
            if let Some(resolved) = hunk.as_resolved() {
                adds.iter_mut().chain(&mut removes).for_each(|t| t.push_str(&text(resolved)));
            } else {
                adds.iter_mut().zip(hunk.adds()).for_each(|(t, add)| t.push_str(&text(add)));
                removes.iter_mut().zip(hunk.removes()).for_each(|(t, r)| t.push_str(&text(r)));
            }
        }
        (adds, removes)
    }

    fn jj_options() -> MergeOptions {
        MergeOptions { semantics: Semantics::Jj, refine: Refine::Off, ..MergeOptions::default() }
    }

    #[test]
    fn under_jj_a_last_conflict_with_a_side_lacking_its_newline_spreads_one_to_every_section() {
        // jj's rule: every section takes a newline, and the end marker none.
        let d = doc_with("a\nb\n", "a\nL", "a\nR\n", jj_options());
        let Output::Conflicted(output) = d.output() else { panic!("conflicted") };
        assert_eq!(output, "a\n<<<<<<< left\nL\n||||||| base\nb\n\n=======\nR\n\n>>>>>>> right");
        assert_eq!(
            jj_reads(&output, 2),
            (vec!["a\nL".to_owned(), "a\nR\n".to_owned()], vec!["a\nb\n".to_owned()])
        );
    }

    #[test]
    fn under_jj_the_spread_newline_takes_the_markers_crlf_and_spares_an_empty_section() {
        let d = doc_with("a\r\nb", "a\r\n", "a\r\nR\r\n", jj_options());
        let Output::Conflicted(output) = d.output() else { panic!("conflicted") };
        assert_eq!(
            output,
            "a\r\n<<<<<<< left\r\n\r\n||||||| base\r\nb\r\n=======\r\nR\r\n\r\n>>>>>>> right"
        );
        assert_eq!(
            jj_reads(&output, 2),
            (vec!["a\r\n".to_owned(), "a\r\nR\r\n".to_owned()], vec!["a\r\nb".to_owned()])
        );
    }

    #[test]
    fn under_jj_a_conflict_of_three_sides_spreads_the_newline_too() {
        let inputs =
            Inputs::new(vec![text("X"), text("Y\n"), text("Z\n")], vec![text("B\n"), text("C\n")])
                .expect("three sides over two bases");
        let d = MergeDocument::new(inputs, jj_options(), Labels::none()).expect("no labels");
        let Output::Conflicted(output) = d.output() else { panic!("conflicted") };
        assert_eq!(
            output,
            "<<<<<<< conflict\n+++++++ side #1\nX\n------- base #1\nB\n\n\
             +++++++ side #2\nY\n\n------- base #2\nC\n\n+++++++ side #3\nZ\n\n\
             >>>>>>> conflict ends"
        );
        let expected = |texts: &[&str]| texts.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            jj_reads(&output, 3),
            (expected(&["X", "Y\n", "Z\n"]), expected(&["B\n", "C\n"]))
        );
    }

    #[test]
    fn under_git_a_side_lacking_its_newline_takes_one_and_the_end_marker_keeps_its_own() {
        let d = doc("a\nb\n", "a\nL", "a\nR\n");
        assert_eq!(
            d.output(),
            Output::Conflicted(
                "a\n<<<<<<< left\nL\n||||||| base\nb\n=======\nR\n>>>>>>> right\n".to_owned()
            )
        );
    }

    fn conflicted(d: &MergeDocument) -> String {
        match d.output() {
            Output::Conflicted(text) => text,
            Output::Resolved(text) => panic!("expected conflicts, got {text:?}"),
        }
    }

    fn strings<const N: usize>(texts: [&str; N]) -> Vec<String> {
        texts.map(str::to_owned).to_vec()
    }

    #[test]
    fn under_jj_a_conflict_refined_at_its_end_is_written_whole_with_jjs_newline_rule() {
        // Refinement splits the shared `S` off after the conflict. Outside the markers jj
        // would read it into the base too.
        let options = MergeOptions { refine: Refine::Ends, ..jj_options() };
        let d = doc_with("b", "x\nS", "y\nS", options);
        assert_eq!(d.regions().len(), 2, "refined");
        let output = conflicted(&d);
        assert_eq!(output, "<<<<<<< left\nx\nS\n||||||| base\nb\n=======\ny\nS\n>>>>>>> right");
        assert_eq!(jj_reads(&output, 2), (strings(["x\nS", "y\nS"]), strings(["b"])));
    }

    #[test]
    fn under_jj_a_conflict_refined_at_both_ends_is_written_whole() {
        let options = MergeOptions { refine: Refine::Ends, ..jj_options() };
        let (base, left, right) = ("a\nb\nc\n", "a\nS\nx\nT\nc\n", "a\nS\ny\nT\nc\n");
        let d = doc_with(base, left, right, options);
        assert_eq!(d.regions().len(), 5, "refined");
        let output = conflicted(&d);
        assert_eq!(
            output,
            "a\n<<<<<<< left\nS\nx\nT\n||||||| base\nb\n=======\nS\ny\nT\n>>>>>>> right\nc\n"
        );
        assert_eq!(jj_reads(&output, 2), (strings([left, right]), strings([base])));
    }

    #[test]
    fn under_git_a_refined_conflict_keeps_its_shared_lines_outside_the_markers() {
        let options = MergeOptions { refine: Refine::Ends, ..MergeOptions::default() };
        let d = doc_with("a\nb\nc\n", "a\nS\nx\nT\nc\n", "a\nS\ny\nT\nc\n", options);
        assert_eq!(
            conflicted(&d),
            "a\nS\n<<<<<<< left\nx\n||||||| base\nb\n=======\ny\n>>>>>>> right\nT\nc\n"
        );
    }

    #[test]
    fn under_jj_a_deep_refined_conflict_is_written_whole_with_its_picked_pieces_in_every_term() {
        let options = MergeOptions { refine: Refine::Deep, ..jj_options() };
        let mut d = doc_with("a\np\nq\nz\n", "a\nX\nm\nY\nz\n", "a\nZ\nm\nW\nz\n", options);
        // Unchanged a; conflict X|Z; shared m; conflict Y|W over base p, q; unchanged z.
        assert_eq!(d.regions().len(), 5, "refined");
        assert_eq!(
            conflicted(&d),
            "a\n<<<<<<< left\nX\nm\nY\n||||||| base\np\nq\n=======\nZ\nm\nW\n>>>>>>> right\nz\n"
        );
        // A picked conflict piece is resolved text: jj reads it into every term.
        let pick = |region, side| Command::Pick {
            region: RegionIx::new(region),
            sources: vec![Source::Side(side)],
        };
        d.apply(pick(1, 0)).expect("region 1 exists");
        let picked =
            "a\n<<<<<<< left\nX\nm\nY\n||||||| base\nX\np\nq\n=======\nX\nm\nW\n>>>>>>> right\nz\n";
        assert_eq!(conflicted(&d), picked);
        // A pick of a shared piece leaves its text as every side has it: the base keeps its own.
        d.apply(pick(2, 1)).expect("region 2 exists");
        assert_eq!(conflicted(&d), picked);
    }

    #[test]
    fn under_jj_the_endings_of_a_whole_conflict_leave_out_the_base_of_a_picked_piece() {
        let options = MergeOptions { refine: Refine::Deep, ..jj_options() };
        let mut d = doc_with("a\np\r\nq\r\nz\n", "a\nX\nm\nY\nz\n", "a\nZ\nm\nW\nz\n", options);
        assert_eq!(d.regions().len(), 5, "refined");
        // The last conflict piece holds the CRLF base lines; Y replaces them in every term.
        d.apply(Command::Pick { region: RegionIx::new(3), sources: vec![Source::Side(0)] })
            .expect("region 3 exists");
        assert_eq!(
            conflicted(&d),
            "a\n<<<<<<< left\nX\nm\nY\n||||||| base\nY\n=======\nZ\nm\nY\n>>>>>>> right\nz\n"
        );
        assert_eq!(d.output_endings(), LineEndings::Lf);
    }

    #[test]
    fn a_lone_cr_stays() {
        let d = doc("a\rb\n", "a\rb\n", "a\rb\n");
        assert_eq!(saved(&d, OutputEnding::Lf), "a\rb\n");
        assert_eq!(saved(&d, OutputEnding::CrLf), "a\rb\r\n");
    }

    #[test]
    fn an_empty_output_is_empty_under_every_ending() {
        let d = doc("", "", "");
        for ending in ENDINGS {
            assert_eq!(saved(&d, ending), "", "{ending:?}");
        }
    }

    #[test]
    fn base_without_line_breaks_takes_lefts_ending_then_lf() {
        // Base is empty; both sides add the same lines, two CRLF and one LF, so left's
        // dominant ending is CRLF.
        let added = "x\r\nz\r\ny\n";
        let d = doc("", added, added);
        assert_eq!(saved(&d, OutputEnding::Keep), added);
        assert_eq!(saved(&d, OutputEnding::Base), "x\r\nz\r\ny\r\n");
        // Neither base nor left breaks a line; right adds CRLF lines.
        let d = doc("a", "a", "a\r\nb\r\n");
        assert_eq!(saved(&d, OutputEnding::Keep), "a\r\nb\r\n");
        assert_eq!(saved(&d, OutputEnding::Base), "a\nb\n");
    }

    #[test]
    fn the_kept_outputs_endings_follow_picks_and_undo() {
        let mut d = crlf_base_lf_edit();
        assert_eq!(d.output_endings(), LineEndings::Mixed);
        d.apply(pick(1, &[Source::Base(0)])).expect("picks base");
        assert_eq!(d.output_endings(), LineEndings::CrLf);
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(d.output_endings(), LineEndings::Mixed);
        assert_eq!(doc("", "", "").output_endings(), LineEndings::None);
        assert_eq!(conflict().output_endings(), LineEndings::Lf);
    }

    #[test]
    fn an_edit_that_drops_the_cr_of_a_crlf_line_makes_it_lf() {
        let mut d = doc("a\r\nb\r\n", "a\r\nb\r\n", "a\r\nb\r\n");
        let drop = TextPatch { range: 1..2, text: String::new() };
        d.apply(Command::Edit(EditBatch(vec![drop]))).expect("edits");
        assert_eq!(d.text(), "a\nb\r\n");
        assert_eq!(d.output_endings(), LineEndings::Mixed);
        // Typing a CR back before the newline pairs them again.
        let cr = TextPatch { range: 1..1, text: "\r".to_owned() };
        d.apply(Command::Edit(EditBatch(vec![cr]))).expect("edits");
        assert_eq!(d.text(), "a\r\nb\r\n");
        assert_eq!(d.output_endings(), LineEndings::CrLf);
        // Deleting the newline of a CRLF line leaves its CR in the line.
        let newline = TextPatch { range: 2..3, text: String::new() };
        d.apply(Command::Edit(EditBatch(vec![newline]))).expect("edits");
        assert_eq!(d.text(), "a\rb\r\n");
        assert_eq!(d.output_endings(), LineEndings::CrLf);
    }

    #[test]
    fn an_unresolved_conflict_counts_its_base_section_and_markers() {
        // The result shows L and R in LF; the saved base section is CRLF.
        let mut d = doc("a\nb\r\nc\n", "a\nL\nc\n", "a\nR\nc\n");
        assert_eq!(d.text(), "a\nL\nR\nc\n");
        assert_eq!(d.output_endings(), LineEndings::Mixed);
        d.apply(toggle(1, Source::Side(0))).expect("picks left");
        assert_eq!(d.output_endings(), LineEndings::Lf);
        // The merge marker style saves no base section.
        let merge_style =
            MergeOptions { marker_style: MarkerStyle::Merge, ..MergeOptions::default() };
        let d = doc_with("a\nb\r\nc\n", "a\nL\nc\n", "a\nR\nc\n", merge_style.clone());
        assert_eq!(d.output_endings(), LineEndings::Lf);
        // Left deletes the line, right's line has no newline: the result breaks no line, so
        // the markers alone hold an ending, base's first one.
        let crlf = doc_with("b\r\n", "", "R", merge_style.clone());
        assert_eq!((crlf.text(), crlf.output_endings()), ("R".to_owned(), LineEndings::CrLf));
        let lf = doc_with("b\n", "", "R", merge_style);
        assert_eq!(lf.output_endings(), LineEndings::Lf);
        // An LF base section in a CRLF file.
        let d = doc("a\r\nb\nc\r\n", "a\r\nL\r\nc\r\n", "a\r\nR\r\nc\r\n");
        assert_eq!(d.output_endings(), LineEndings::Mixed);
        // A conflict at the start: the markers are LF, as left's first line is.
        let d = doc("b\r\n", "L\n", "R\n");
        assert_eq!(d.text(), "L\nR\n");
        assert_eq!(d.output_endings(), LineEndings::Mixed);
    }

    #[test]
    fn saved_endings_are_the_converted_outputs() {
        let d = crlf_base_lf_edit();
        let expected = [
            (OutputEnding::Keep, LineEndings::Mixed),
            (OutputEnding::Base, LineEndings::CrLf),
            (OutputEnding::Lf, LineEndings::Lf),
            (OutputEnding::CrLf, LineEndings::CrLf),
        ];
        for (ending, endings) in expected {
            assert_eq!(d.saved_endings(ending), endings, "{ending:?}");
        }
        let unbroken = doc("a", "a", "a");
        for ending in ENDINGS {
            assert_eq!(unbroken.saved_endings(ending), LineEndings::None, "{ending:?}");
        }
    }

    // Region lines

    /// Every region's [`MergeDocument::region_lines`], as plain line numbers.
    fn region_lines_of(d: &MergeDocument) -> Vec<Range<usize>> {
        d.region_ixs()
            .map(|r| {
                let lines = d.region_lines(r);
                lines.start.get()..lines.end.get()
            })
            .collect()
    }

    /// The lines of each region by looking up its bytes in the text: the oracle for
    /// [`MergeDocument::region_lines`].
    fn region_lines_by_lookup(d: &MergeDocument) -> Vec<Range<usize>> {
        d.region_ixs()
            .map(|r| {
                let bytes = d.region_bytes(r);
                let line_of = |byte: usize| d.line_of_byte(ByteOffset::new(byte)).get();
                let start = line_of(bytes.start);
                if bytes.is_empty() { start..start } else { start..line_of(bytes.end - 1) + 1 }
            })
            .collect()
    }

    #[test]
    fn region_lines_follow_picks_clears_and_undo() {
        let mut d = conflict();
        // `a\n`, then `L\nR\n` unresolved, then `c\n`.
        assert_eq!(region_lines_of(&d), [0..1, 1..3, 3..4]);
        d.apply(pick(1, &[L])).expect("picks");
        assert_eq!(region_lines_of(&d), [0..1, 1..2, 2..3]);
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clears");
        // An empty region has no lines, at the line it would start on.
        assert_eq!(region_lines_of(&d), [0..1, 1..1, 1..2]);
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(region_lines_of(&d), [0..1, 1..2, 2..3]);
        d.apply(Command::Redo).expect("redoes");
        assert_eq!(region_lines_of(&d), [0..1, 1..1, 1..2]);
    }

    #[test]
    fn region_lines_follow_edits() {
        let mut d = conflict();
        // `a\n` becomes `a\nx\n`: region 0 gains a line and the rest move down one.
        d.apply(edit(&[(1..1, "\nx")])).expect("edits");
        assert_eq!(region_lines_of(&d), [0..2, 2..4, 4..5]);
        // Deleting `c`'s newline leaves an unterminated last line, which counts.
        let end = text_of(&d).len();
        d.apply(edit(&[(end - 1..end, "")])).expect("edits");
        assert_eq!(text_of(&d), "a\nx\nL\nR\nc");
        assert_eq!(region_lines_of(&d), [0..2, 2..4, 4..5]);
        // `a\nx\nL\n` becomes `z`: regions 0 and 1 merge into `zR\n`, on line 0.
        d.apply(edit(&[(0..6, "z")])).expect("edits");
        assert_eq!(text_of(&d), "zR\nc");
        assert_eq!(region_lines_of(&d), [0..1, 1..2]);
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(region_lines_of(&d), [0..2, 2..4, 4..5]);
    }

    #[test]
    fn region_lines_match_a_lookup_of_their_bytes_through_every_command() {
        const LINES: usize = 4000;
        const SEED: u64 = 7;
        let t = crate::testing::generate(LINES, SEED);
        let mut d = doc(&t.base, &t.left, &t.right);
        let check = |d: &MergeDocument, step: &str| {
            assert_eq!(region_lines_of(d), region_lines_by_lookup(d), "after {step}");
        };
        check(&d, "loading");
        let conflicts: Vec<usize> = d
            .region_ixs()
            .filter(|&r| d.region(r).kind == Kind::Conflict)
            .map(RegionIx::get)
            .collect();
        assert!(conflicts.len() >= 2, "the seed gives conflicts to pick");
        d.apply(pick(conflicts[0], &[L, R])).expect("picks");
        check(&d, "a pick of two sources");
        d.apply(Command::Clear { region: RegionIx::new(conflicts[1]) }).expect("clears");
        check(&d, "a clear");
        // Typing a newline inside a line, a deletion across several regions, and an
        // insertion at the very end.
        d.apply(edit(&[(5..5, "\n")])).expect("edits");
        check(&d, "a newline mid-line");
        let len = text_of(&d).len();
        d.apply(edit(&[(len / 3..2 * len / 3, "joined\n")])).expect("edits");
        check(&d, "a deletion across regions");
        let len = text_of(&d).len();
        d.apply(edit(&[(len..len, "tail")])).expect("edits");
        check(&d, "an insertion at the end");
        // One batch: the first patch joins the regions of a span into one, so the second
        // patch's region, further on, moves down the region list.
        let len = text_of(&d).len();
        let (cut, typed) = (len / 6..len / 4, 3 * len / 4);
        d.apply(edit(&[(cut, ""), (typed..typed, "\n\n")])).expect("edits");
        check(&d, "a batch that joins regions before another patch");
        d.apply(Command::PickAll { scope: PickScope::Unresolved, sources: vec![R] })
            .expect("picks all");
        check(&d, "a pick of every unresolved conflict");
        for step in ["undo 1", "undo 2", "undo 3", "undo 4", "undo 5"] {
            d.apply(Command::Undo).expect("undoes");
            check(&d, step);
        }
        d.apply(Command::Redo).expect("redoes");
        check(&d, "redo");
        let len = text_of(&d).len();
        d.apply(edit(&[(0..len, "")])).expect("edits");
        check(&d, "deleting everything");
    }
}
