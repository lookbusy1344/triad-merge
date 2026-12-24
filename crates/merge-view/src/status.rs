//! The status bar and pane titles (spec §5). Counting visits every region, once per command.

use std::borrow::Cow;
use std::path::Path;

use merge_core::diff::{CaseRule, LineEndingRule, Whitespace};
use merge_core::document::{MergeDocument, OutputEnding, Purpose};
use merge_core::merge3::{HunkLevel, Kind, RIGHT, Refine, SameChange, Semantics, Source};
use merge_core::text::{Encoding, LineEnding, LineEndings, Text};
use merge_core::unusual::{escaped, escaped_owned};
use smallvec::SmallVec;

use crate::marks::{self, Tone};
use crate::rows::PaneSet;

const PANES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    /// Regions not `Unchanged`: whitespace-only changes are not counted (spec §4.2).
    pub differences: usize,
    pub conflicts: usize,
    /// Regions merged word by word, which the user should review (spec §5).
    pub word_merged: usize,
    /// Conflicts still showing their markers.
    pub unresolved: usize,
    /// How many of the differences a selection keeps; none in a merge.
    pub kept: Option<usize>,
    /// Whether the result is executable, in a selection that chooses it.
    pub executable: Option<bool>,
    /// Blocks the result holds twice without a conflict (spec §4.3).
    pub duplicated: usize,
    /// The encoding the result is written in (spec §4.1).
    pub encoding: Encoding,
    /// The inputs do not all share one encoding.
    pub encoding_mismatch: bool,
    /// The ending newlines typed into the result take.
    pub line_ending: LineEnding,
    /// The saved output would hold both `\n` and `\r\n` endings.
    pub mixed_endings: bool,
    pub whitespace: Whitespace,
    /// Whether line endings take part in comparison (spec §4.2).
    pub line_endings: LineEndingRule,
    /// Whether letter case takes part in comparison (spec §4.2).
    pub case: CaseRule,
    /// How many `ignore-pattern` patterns lines drop before comparison (spec §4.2).
    pub patterns: usize,
    /// Whose merge this is, and its rules (spec §4.3).
    pub semantics: Semantics,
    pub same_change: SameChange,
    pub hunk_level: HunkLevel,
    pub refine: Refine,
    /// Whether deep refinement and the word merge keep off the inside of syntax nodes.
    pub syntax_boundaries: bool,
}

/// A setting under which triad merges unlike the VCS whose semantics it follows (spec §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divergence {
    /// A whitespace mode, or line endings ignored, under jj's semantics: jj compares bytes.
    Whitespace,
    /// Case ignored under either semantics: neither git nor jj folds case.
    Case,
    /// `ignore-pattern` under either semantics: neither git nor jj cuts text before comparing.
    Patterns,
    /// `keep` under git's semantics: git resolves a change both sides made.
    SameChangeKept,
    /// The word level under git's semantics: git merges lines only.
    WordLevel,
    /// Deep refinement under either semantics: neither VCS splits a conflict inside.
    DeepRefine,
    /// Syntax boundaries, with deep refinement or the word level: neither VCS reads syntax.
    SyntaxBoundaries,
}

impl Status {
    /// The settings that make this merge differ from its VCS's, in a fixed order.
    pub fn divergences(&self) -> impl Iterator<Item = Divergence> {
        let jj = self.semantics == Semantics::Jj;
        [
            (
                jj && (self.whitespace != Whitespace::None
                    || self.line_endings == LineEndingRule::Ignore),
                Divergence::Whitespace,
            ),
            (self.case == CaseRule::Ignore, Divergence::Case),
            (self.patterns > 0, Divergence::Patterns),
            (!jj && self.same_change == SameChange::Keep, Divergence::SameChangeKept),
            (!jj && self.hunk_level == HunkLevel::Word, Divergence::WordLevel),
            (self.refine == Refine::Deep, Divergence::DeepRefine),
            (
                self.syntax_boundaries
                    && (self.refine == Refine::Deep || self.hunk_level == HunkLevel::Word),
                Divergence::SyntaxBoundaries,
            ),
        ]
        .into_iter()
        .filter_map(|(diverges, divergence)| diverges.then_some(divergence))
    }
}

#[must_use]
/// The counts and modes of `doc`, saved with `ending`.
pub fn status(doc: &MergeDocument, ending: OutputEnding) -> Status {
    let inputs = doc.inputs();
    let selection = matches!(doc.options().purpose, Purpose::Selection { .. });
    // An empty side of a selection may be an absent file, which has no encoding.
    let mut encodings = inputs
        .bases()
        .iter()
        .chain(inputs.sides())
        .filter(|text| !(selection && text.content().is_empty()))
        .map(Text::encoding);
    let first = encodings.next();
    let count = |f: &dyn Fn(usize) -> bool| (0..doc.regions().len()).filter(|&r| f(r)).count();
    Status {
        differences: count(&|r| doc.regions()[r].kind != Kind::Unchanged)
            + usize::from(doc.file_kept().is_some()),
        conflicts: count(&|r| doc.regions()[r].kind == Kind::Conflict),
        word_merged: count(&|r| doc.regions()[r].kind == Kind::WordMerged),
        unresolved: doc.unresolved(),
        kept: selection.then(|| doc.kept()),
        executable: doc.executable(),
        duplicated: doc.held_duplicates().count(),
        encoding: doc.output_encoding(),
        encoding_mismatch: encodings.any(|e| Some(e) != first),
        line_ending: doc.typed_ending(),
        mixed_endings: doc.saved_endings(ending) == LineEndings::Mixed,
        whitespace: doc.options().diff.whitespace,
        line_endings: doc.options().diff.line_endings,
        case: doc.options().diff.case,
        patterns: doc.options().diff.patterns.len(),
        semantics: doc.options().semantics,
        same_change: doc.options().same_change,
        hunk_level: doc.options().hunk_level,
        refine: doc.options().refine,
        syntax_boundaries: doc.options().syntax_boundaries,
    }
}

/// The inputs' file names, which title the panes of inputs without a label.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileNames {
    sides: Vec<String>,
    bases: Vec<String>,
}

impl FileNames {
    /// The names of a three-way merge's files: each path's last component, or the whole
    /// path when it has none.
    #[must_use]
    pub fn three_way(base: &Path, left: &Path, right: &Path) -> Self {
        Self { sides: vec![file_name(left), file_name(right)], bases: vec![file_name(base)] }
    }

    /// The names in the order a language is looked up from: the sides, then the bases.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.sides.iter().chain(&self.bases).map(Path::new)
    }

    fn of(&self, source: Source) -> Option<&str> {
        let name = match source {
            Source::Side(i) => self.sides.get(i),
            Source::Base(i) => self.bases.get(i),
        };
        name.map(String::as_str).filter(|name| !name.is_empty())
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// A pane's heading (spec §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneHeading<'a> {
    pub title: Cow<'a, str>,
    /// The pane's default title, when `title` is something else: a file name or label
    /// does not say which input it is.
    pub role: Option<Cow<'static, str>>,
    /// The tone of the heading's accent: the tone of the pane's bands.
    pub tone: Tone,
}

/// Each pane's heading. The title is its input's label, or its file name, or its role's name,
/// which `name` gives in the windows' language.
#[must_use]
pub fn pane_headings<'a>(
    doc: &'a MergeDocument,
    panes: PaneSet,
    names: &'a FileNames,
    name: impl Fn(Role) -> Cow<'static, str>,
) -> SmallVec<[PaneHeading<'a>; PANES]> {
    let labels = doc.labels();
    panes
        .sources()
        .into_iter()
        .map(|source| {
            let label = match source {
                Source::Side(i) => labels.side(i),
                Source::Base(i) => labels.base(i),
            };
            let role = name(match (Role::of(doc, source), source) {
                (Role::BaseOf(_), Source::Base(i)) => {
                    panes.base_number(i).map_or(Role::Base, Role::BaseOf)
                }
                (role, _) => role,
            });
            // The number in the title of a side is not its place, which the role counts.
            let numbered = matches!(source, Source::Side(i) if labels.copy_number(i).is_some());
            let has_role = doc.inputs().is_three_way() || !numbered;
            // A label or file name comes from outside: its hidden characters show (spec §5).
            let (title, role) = match label.or_else(|| names.of(source)) {
                Some(title) if !title.eq_ignore_ascii_case(&role) => {
                    (escaped(title), has_role.then_some(role))
                }
                Some(title) => (escaped(title), None),
                None => (role, None),
            };
            PaneHeading { title, role, tone: marks::pane_tone(source) }
        })
        .collect()
}

/// The result pane's heading: the output's file name, or the whole path when it has none,
/// with `role`, named by `name`, in a chip; without an output, the role alone.
#[must_use]
pub fn result_heading(
    output: Option<&Path>,
    role: Role,
    name: impl Fn(Role) -> Cow<'static, str>,
) -> PaneHeading<'static> {
    edited_heading(output.map(file_name).map(escaped_owned), name(role))
}

/// The result pane's heading in a selection: `title`, the file's path, with the role in a
/// chip.
#[must_use]
pub fn selection_heading(
    title: &str,
    name: impl Fn(Role) -> Cow<'static, str>,
) -> PaneHeading<'static> {
    edited_heading(Some(escaped_owned(title.into())), name(Role::Selected))
}

fn edited_heading(title: Option<String>, role: Cow<'static, str>) -> PaneHeading<'static> {
    let (title, role) = match title {
        Some(title) if !title.eq_ignore_ascii_case(&role) => (Cow::Owned(title), Some(role)),
        Some(title) => (Cow::Owned(title), None),
        None => (role, None),
    };
    PaneHeading { title, role, tone: Tone::Edited }
}

/// What a pane holds. A front end names it in its own language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The left side of a three-way merge.
    Left,
    /// The right side of a three-way merge.
    Right,
    /// The base of a three-way merge.
    Base,
    /// Side `n` of a merge of more than two sides: the number of its copy, or else the next
    /// free one from 1 ([`merge_core::document::Labels::side_number`]).
    Side(usize),
    /// Base `n`, from 1, of a merge of more than two sides.
    BaseOf(usize),
    /// The merge's output.
    Result,
    /// The file before the changes a selection chooses from.
    Parent,
    /// The file after them.
    Change,
    /// The file with the changes kept.
    Selected,
}

impl Role {
    /// The role of `doc`'s result.
    #[must_use]
    pub fn of_result(doc: &MergeDocument) -> Self {
        match doc.options().purpose {
            Purpose::Merge => Self::Result,
            Purpose::Selection { .. } => Self::Selected,
        }
    }

    /// `source`'s role: Parent and Change in a selection, else Left, Base and Right in a three-way merge, or Side n and Base n with
    /// more sides.
    #[must_use]
    pub fn of(doc: &MergeDocument, source: Source) -> Self {
        if matches!(doc.options().purpose, Purpose::Selection { .. }) {
            return if source == Source::Side(RIGHT) { Self::Change } else { Self::Parent };
        }
        let three_way = doc.inputs().is_three_way();
        match (source, three_way) {
            (Source::Side(0), true) => Self::Left,
            (Source::Side(_), true) => Self::Right,
            (Source::Base(_), true) => Self::Base,
            (Source::Side(i), false) => Self::Side(doc.labels().side_number(i)),
            (Source::Base(i), false) => Self::BaseOf(i + 1),
        }
    }

    /// The role's English name.
    #[must_use]
    pub fn english(self) -> Cow<'static, str> {
        match self {
            Self::Left => Cow::Borrowed("Left"),
            Self::Right => Cow::Borrowed("Right"),
            Self::Base => Cow::Borrowed("Base"),
            Self::Side(n) => Cow::Owned(format!("Side {n}")),
            Self::BaseOf(n) => Cow::Owned(format!("Base {n}")),
            Self::Result => Cow::Borrowed("Result"),
            Self::Parent => Cow::Borrowed("Parent"),
            Self::Change => Cow::Borrowed("Change"),
            Self::Selected => Cow::Borrowed("Selected"),
        }
    }
}

#[cfg(test)]
mod tests {
    use merge_core::diff::DiffOptions;
    use merge_core::document::{Command, EditBatch, FileChange, Labels, MergeOptions, TextPatch};
    use merge_core::index::RegionIx;
    use merge_core::merge3::Inputs;
    use merge_core::pattern::Patterns;
    use merge_core::text::Text;

    use super::*;

    /// Each pane's title, as [`pane_headings`] gives it in English.
    fn pane_titles<'a>(
        doc: &'a MergeDocument,
        panes: PaneSet,
        names: &'a FileNames,
    ) -> SmallVec<[Cow<'a, str>; PANES]> {
        pane_headings(doc, panes, names, Role::english)
            .into_iter()
            .map(|heading| heading.title)
            .collect()
    }

    /// The status of `doc` saved with each line's own ending.
    fn status(doc: &MergeDocument) -> Status {
        super::status(doc, OutputEnding::Keep)
    }

    #[test]
    fn duplicated_counts_the_blocks_the_result_still_holds_twice() {
        let mut d = merge_core::testing::doc(
            "m1\nm2\na\nb\nc\nd\ne\n",
            "a\nb\nc\nd\ne\nm1\nm2\n",
            "a\nb\nc\nm1\nm2\nd\ne\n",
        );
        assert_eq!(status(&d).duplicated, 1);
        d.apply(Command::Pick { region: RegionIx::new(4), sources: vec![] }).expect("picks");
        assert_eq!(status(&d).duplicated, 0, "left's copy cleared");
        assert_eq!(status(&merge_core::testing::doc("a\n", "b\n", "a\n")).duplicated, 0);
    }

    #[test]
    fn mixed_endings_count_only_where_the_save_keeps_them() {
        let d = with(
            b"a\r\nb\r\n",
            b"a\r\nB\n",
            b"a\r\nb\r\n",
            MergeOptions::default(),
            Labels::none(),
        );
        assert!(status(&d).mixed_endings);
        assert!(!super::status(&d, OutputEnding::Lf).mixed_endings);
        let lf = with(b"a\n", b"A\n", b"a\n", MergeOptions::default(), Labels::none());
        assert!(!status(&lf).mixed_endings);
    }

    fn text(s: &[u8]) -> Text {
        Text::decode(s).expect("decodes")
    }

    fn with(
        base: &[u8],
        left: &[u8],
        right: &[u8],
        options: MergeOptions,
        labels: Labels,
    ) -> MergeDocument {
        MergeDocument::new(Inputs::three_way(text(base), text(left), text(right)), options, labels)
            .expect("labels fit")
    }

    fn three(base: &str, left: &str, right: &str) -> MergeDocument {
        with(
            base.as_bytes(),
            left.as_bytes(),
            right.as_bytes(),
            MergeOptions::default(),
            Labels::none(),
        )
    }

    /// Regions: 0 a, 1 B (left only), 2 c, 3 D (right only), 4 e, 5 f (conflict), 6 g.
    /// Result: "a\nB\nc\nD\ne\n" then the conflict.
    fn mixed() -> MergeDocument {
        three("a\nb\nc\nd\ne\nf\ng\n", "a\nB\nc\nd\ne\nF\ng\n", "a\nb\nc\nD\ne\nX\ng\n")
    }

    /// `a b c d e` before, `a B c D e` after, as a selection.
    fn selection(file: FileChange) -> MergeDocument {
        let before = || text(b"a\nb\nc\nd\ne\n");
        let inputs = Inputs::three_way(before(), before(), text(b"a\nB\nc\nD\ne\n"));
        let options =
            MergeOptions { purpose: Purpose::Selection { file }, ..MergeOptions::default() };
        MergeDocument::new(inputs, options, Labels::none()).expect("no labels")
    }

    #[test]
    fn a_selection_counts_the_changes_kept_in_whole_or_in_part() {
        let mut d = selection(FileChange::None);
        let kept = |d: &MergeDocument| (status(d).kept, status(d).differences);
        assert_eq!(kept(&d), (Some(2), 2));
        let drop = Command::Pick { region: RegionIx::new(1), sources: vec![Source::Side(0)] };
        d.apply(drop).expect("picks");
        assert_eq!(kept(&d), (Some(1), 2));
        // `D` typed back to `d` drops the second change; `dd` keeps a part of it.
        let typed = |range, text: &str| {
            Command::Edit(EditBatch(vec![TextPatch { range, text: text.to_owned() }]))
        };
        d.apply(typed(6..7, "d")).expect("edits");
        assert_eq!(kept(&d), (Some(0), 2));
        d.apply(typed(6..7, "dd")).expect("edits");
        assert_eq!(kept(&d), (Some(1), 2));
        assert_eq!(status(&mixed()).kept, None);
    }

    #[test]
    fn a_selection_counts_the_change_to_the_file_itself() {
        let mut d = selection(FileChange::Plain);
        let of = |d: &MergeDocument| {
            let s = status(d);
            (s.kept, s.differences, s.executable)
        };
        assert_eq!(of(&d), (Some(3), 3, Some(false)));
        d.apply(Command::PickFile { source: Source::Side(0) }).expect("picks");
        assert_eq!(of(&d), (Some(2), 3, Some(true)));
        assert_eq!(status(&selection(FileChange::None)).executable, None);
    }

    /// An added file has no encoding before the change.
    #[test]
    fn an_empty_side_of_a_selection_has_no_encoding_to_differ() {
        let utf_16 = || text(b"\xFF\xFEa\0\n\0");
        let purpose = Purpose::Selection { file: FileChange::None };
        let differs = |before: &'static [u8]| {
            let inputs = Inputs::three_way(text(before), text(before), utf_16());
            let options = MergeOptions { purpose, ..MergeOptions::default() };
            let d = MergeDocument::new(inputs, options, Labels::none()).expect("no labels");
            status(&d).encoding_mismatch
        };
        assert!(!differs(b""));
        assert!(differs(b"b\n"));
    }

    #[test]
    fn a_selection_names_its_panes_for_the_change() {
        let d = selection(FileChange::None);
        let names = FileNames::default();
        assert_eq!(pane_titles(&d, PaneSet::LeftRight, &names).as_slice(), ["Parent", "Change"]);
        let result = selection_heading("src/a.rs", Role::english);
        assert_eq!((&*result.title, result.role.as_deref()), ("src/a.rs", Some("Selected")));
        assert_eq!(Role::of_result(&d), Role::Selected);
        assert_eq!(Role::of_result(&mixed()), Role::Result);
    }

    fn counts(doc: &MergeDocument) -> (usize, usize, usize) {
        let s = status(doc);
        (s.differences, s.conflicts, s.unresolved)
    }

    fn mode_of(options: MergeOptions) -> (Semantics, HunkLevel, Vec<Divergence>) {
        let s = status(&with(b"a\n", b"a\n", b"a\n", options, Labels::none()));
        (s.semantics, s.hunk_level, s.divergences().collect())
    }

    #[test]
    fn the_default_merges_are_git_and_jj_without_divergence() {
        assert_eq!(mode_of(MergeOptions::default()), (Semantics::Git, HunkLevel::Line, vec![]));
        let jj = MergeOptions { semantics: Semantics::Jj, ..MergeOptions::default() };
        assert_eq!(mode_of(jj), (Semantics::Jj, HunkLevel::Line, vec![]));
    }

    #[test]
    fn whitespace_modes_diverge_from_jj_only() {
        for whitespace in [Whitespace::Trailing, Whitespace::Amount, Whitespace::All] {
            let diff = DiffOptions { whitespace, ..DiffOptions::default() };
            let jj = MergeOptions {
                semantics: Semantics::Jj,
                diff: diff.clone(),
                ..MergeOptions::default()
            };
            assert_eq!(mode_of(jj).2, [Divergence::Whitespace], "{whitespace:?}");
            let git = MergeOptions { diff, ..MergeOptions::default() };
            assert_eq!(mode_of(git).2, [], "git ignores whitespace by choice: {whitespace:?}");
        }
    }

    #[test]
    fn ignoring_line_endings_diverges_from_jj_only() {
        let diff = DiffOptions { line_endings: LineEndingRule::Ignore, ..DiffOptions::default() };
        let jj = MergeOptions {
            semantics: Semantics::Jj,
            diff: diff.clone(),
            ..MergeOptions::default()
        };
        assert_eq!(mode_of(jj).2, [Divergence::Whitespace]);
        let git = MergeOptions { diff, ..MergeOptions::default() };
        assert_eq!(mode_of(git).2, [], "git merge takes -Xignore-cr-at-eol");
    }

    #[test]
    fn ignoring_case_diverges_from_both() {
        let diff = DiffOptions { case: CaseRule::Ignore, ..DiffOptions::default() };
        let git = MergeOptions { diff: diff.clone(), ..MergeOptions::default() };
        assert_eq!(mode_of(git).2, [Divergence::Case], "git merge-file has no case option");
        let jj = MergeOptions {
            semantics: Semantics::Jj,
            diff: diff.clone(),
            ..MergeOptions::default()
        };
        assert_eq!(mode_of(jj.clone()).2, [Divergence::Case]);
        let spaces = DiffOptions { whitespace: Whitespace::All, ..diff };
        let jj = MergeOptions { diff: spaces, ..jj };
        assert_eq!(mode_of(jj).2, [Divergence::Whitespace, Divergence::Case]);
    }

    #[test]
    fn ignore_patterns_diverge_from_both_and_are_counted() {
        let diff = DiffOptions {
            patterns: Patterns::new(["//.*", r"\d"]).expect("valid"),
            ..DiffOptions::default()
        };
        let git = MergeOptions { diff: diff.clone(), ..MergeOptions::default() };
        assert_eq!(mode_of(git.clone()).2, [Divergence::Patterns]);
        let jj = MergeOptions { semantics: Semantics::Jj, ..git.clone() };
        assert_eq!(mode_of(jj).2, [Divergence::Patterns]);
        let s = status(&with(b"a\n", b"a\n", b"a\n", git, Labels::none()));
        assert_eq!(s.patterns, 2);
        let cased = DiffOptions { case: CaseRule::Ignore, ..diff };
        let both = MergeOptions { diff: cased, ..MergeOptions::default() };
        assert_eq!(mode_of(both).2, [Divergence::Case, Divergence::Patterns]);
    }

    #[test]
    fn keeping_the_same_change_and_word_merging_diverge_from_git_only() {
        let keep = MergeOptions { same_change: SameChange::Keep, ..MergeOptions::default() };
        assert_eq!(mode_of(keep).2, [Divergence::SameChangeKept]);
        let word = MergeOptions { hunk_level: HunkLevel::Word, ..MergeOptions::default() };
        assert_eq!(mode_of(word), (Semantics::Git, HunkLevel::Word, vec![Divergence::WordLevel]));
        let both = MergeOptions {
            same_change: SameChange::Keep,
            hunk_level: HunkLevel::Word,
            ..MergeOptions::default()
        };
        assert_eq!(mode_of(both).2, [Divergence::SameChangeKept, Divergence::WordLevel]);
        let jj = MergeOptions {
            semantics: Semantics::Jj,
            same_change: SameChange::Keep,
            hunk_level: HunkLevel::Word,
            ..MergeOptions::default()
        };
        assert_eq!(mode_of(jj), (Semantics::Jj, HunkLevel::Word, vec![]), "jj has both");
    }

    #[test]
    fn deep_refinement_diverges_from_both() {
        for semantics in [Semantics::Git, Semantics::Jj] {
            let deep = MergeOptions { semantics, refine: Refine::Deep, ..MergeOptions::default() };
            assert_eq!(mode_of(deep).2, [Divergence::DeepRefine], "{semantics:?}");
            let off = MergeOptions { semantics, refine: Refine::Off, ..MergeOptions::default() };
            assert_eq!(mode_of(off).2, [], "{semantics:?}: diff3 style");
        }
    }

    #[test]
    fn syntax_boundaries_diverge_only_with_a_refinement_they_act_on() {
        let on = MergeOptions { syntax_boundaries: true, ..MergeOptions::default() };
        assert_eq!(mode_of(on.clone()).2, [], "nothing for them to act on");
        let deep = MergeOptions { refine: Refine::Deep, ..on.clone() };
        assert_eq!(mode_of(deep).2, [Divergence::DeepRefine, Divergence::SyntaxBoundaries]);
        let word = MergeOptions { semantics: Semantics::Jj, hunk_level: HunkLevel::Word, ..on };
        assert_eq!(mode_of(word.clone()).2, [Divergence::SyntaxBoundaries], "jj word merges");
        let off = MergeOptions { syntax_boundaries: false, ..word };
        assert_eq!(mode_of(off).2, []);
    }

    #[test]
    fn word_merged_regions_are_counted_and_are_not_conflicts() {
        // Region 1 merges by word; region 3 changes words on both sides that clash.
        let options = MergeOptions {
            hunk_level: merge_core::merge3::HunkLevel::Word,
            ..MergeOptions::default()
        };
        let d = with(
            b"a\nx = 1;\nb\nk = 1;\n",
            b"a\ny = 1;\nb\nk = 2;\n",
            b"a\nx = 2;\nb\nk = 3;\n",
            options,
            Labels::none(),
        );
        let s = status(&d);
        assert_eq!((s.differences, s.conflicts, s.word_merged, s.unresolved), (2, 1, 1, 1));
        assert_eq!(status(&mixed()).word_merged, 0);
    }

    #[test]
    fn counts_follow_picks_edits_and_merging_edits() {
        let mut d = mixed();
        assert_eq!(counts(&d), (3, 1, 1));
        d.apply(Command::Toggle { region: RegionIx::new(5), source: Source::Side(1) })
            .expect("pick right");
        assert_eq!(counts(&d), (3, 1, 0));
        d.apply(Command::Undo).expect("undo");
        // Typing into the unchanged region 2 keeps its kind.
        d.apply(Command::Edit(EditBatch(vec![TextPatch { range: 4..4, text: "x".to_owned() }])))
            .expect("type");
        assert_eq!(counts(&d), (3, 1, 1));
        // Deleting "\nxc\nD" joins B, c and D into one left-only region.
        d.apply(Command::Edit(EditBatch(vec![TextPatch { range: 3..8, text: String::new() }])))
            .expect("merging edit");
        assert_eq!(d.regions().len(), 5);
        assert_eq!(counts(&d), (2, 1, 1));
    }

    #[test]
    fn picks_clears_and_edits_change_the_merge_until_undone() {
        let mut d = mixed();
        assert!(!d.changed(), "a new merge");
        d.apply(Command::Toggle { region: RegionIx::new(5), source: Source::Side(0) })
            .expect("pick left");
        assert!(d.changed(), "a pick");
        d.apply(Command::Undo).expect("undo");
        assert!(!d.changed(), "the pick undone");
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
        assert!(d.changed(), "a cleared automatic region");
        d.apply(Command::Undo).expect("undo");
        d.apply(Command::Edit(EditBatch(vec![TextPatch { range: 0..0, text: "x".to_owned() }])))
            .expect("type");
        assert!(d.changed(), "an edit to an unchanged region");
    }

    #[test]
    fn identical_inputs_count_nothing() {
        assert_eq!(counts(&three("a\n", "a\n", "a\n")), (0, 0, 0));
    }

    #[test]
    fn the_encoding_is_bases_and_a_mix_is_flagged() {
        let utf16le = |s: &str| -> Vec<u8> {
            [0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()
        };
        let mixed = with(b"a\n", &utf16le("a\n"), b"a\n", MergeOptions::default(), Labels::none());
        assert_eq!(
            (status(&mixed).encoding, status(&mixed).encoding_mismatch),
            (Encoding::Utf8, true)
        );
        let empty_base =
            with(b"", &utf16le("a\n"), &utf16le("a\n"), MergeOptions::default(), Labels::none());
        assert_eq!(
            (status(&empty_base).encoding, status(&empty_base).encoding_mismatch),
            (Encoding::Utf16LeBom, true)
        );
        let same = three("a\n", "a\n", "a\n");
        assert!(!status(&same).encoding_mismatch);
    }

    #[test]
    fn utf8_inputs_read_as_windows_1252_are_flagged() {
        // Right's FF makes it Windows-1252; base and left are UTF-8 on disk.
        let stray = with(
            b"caf\xC3\xA9\n",
            b"caf\xC3\xA9\n",
            b"\xFF\n",
            MergeOptions::default(),
            Labels::none(),
        );
        assert_eq!(
            (status(&stray).encoding, status(&stray).encoding_mismatch),
            (Encoding::Windows1252, true)
        );
    }

    #[test]
    fn the_line_ending_and_whitespace_mode_are_shown() {
        let options = MergeOptions {
            diff: DiffOptions { whitespace: Whitespace::Amount, ..DiffOptions::default() },
            ..MergeOptions::default()
        };
        let d = with(b"a\r\n", b"a\r\n", b"a\r\n", options, Labels::none());
        assert_eq!(
            (status(&d).line_ending, status(&d).whitespace),
            (LineEnding::CrLf, Whitespace::Amount)
        );
        assert_eq!(status(&three("a\n", "a\n", "a\n")).whitespace, Whitespace::None);
    }

    fn git_names() -> FileNames {
        FileNames::three_way(
            Path::new("/tmp/foo_BASE_1234.c"),
            Path::new("./foo_LOCAL_1234.c"),
            Path::new("foo_REMOTE_1234.c"),
        )
    }

    #[test]
    fn pane_titles_use_file_names_without_labels() {
        let unlabelled = three("a\n", "a\n", "a\n");
        assert_eq!(
            pane_titles(&unlabelled, PaneSet::LeftBaseRight, &git_names()).to_vec(),
            ["foo_LOCAL_1234.c", "foo_BASE_1234.c", "foo_REMOTE_1234.c"]
        );
        assert_eq!(
            pane_titles(&unlabelled, PaneSet::LeftRight, &git_names()).to_vec(),
            ["foo_LOCAL_1234.c", "foo_REMOTE_1234.c"]
        );
    }

    #[test]
    fn a_label_wins_over_a_file_name_and_an_empty_one_does_not() {
        let d = with(
            b"a\n",
            b"a\n",
            b"a\n",
            MergeOptions::default(),
            Labels::three_way("ours", "", "theirs"),
        );
        assert_eq!(
            pane_titles(&d, PaneSet::LeftBaseRight, &git_names()).to_vec(),
            ["ours", "foo_BASE_1234.c", "theirs"]
        );
    }

    #[test]
    fn paths_list_the_sides_then_the_bases() {
        assert_eq!(
            git_names().paths().collect::<Vec<_>>(),
            [
                Path::new("foo_LOCAL_1234.c"),
                Path::new("foo_REMOTE_1234.c"),
                Path::new("foo_BASE_1234.c"),
            ]
        );
        assert_eq!(FileNames::default().paths().count(), 0);
    }

    #[test]
    fn a_path_without_a_file_name_shows_whole() {
        let names = FileNames::three_way(Path::new("/"), Path::new(".."), Path::new(""));
        assert_eq!(
            pane_titles(&three("a\n", "a\n", "a\n"), PaneSet::LeftBaseRight, &names).to_vec(),
            ["..", "/", "Right"]
        );
    }

    #[test]
    fn pane_titles_use_labels_then_defaults() {
        let unlabelled = three("a\n", "a\n", "a\n");
        assert_eq!(
            pane_titles(&unlabelled, PaneSet::LeftBaseRight, &FileNames::default()).to_vec(),
            ["Left", "Base", "Right"]
        );
        let labelled = with(
            b"a\n",
            b"a\n",
            b"a\n",
            MergeOptions::default(),
            Labels::three_way("ours", "anc", "theirs"),
        );
        assert_eq!(
            pane_titles(&labelled, PaneSet::LeftBaseRight, &FileNames::default()).to_vec(),
            ["ours", "anc", "theirs"]
        );
        let empty = with(
            b"a\n",
            b"a\n",
            b"a\n",
            MergeOptions::default(),
            Labels::three_way("", "", "theirs"),
        );
        assert_eq!(
            pane_titles(&empty, PaneSet::LeftBaseRight, &FileNames::default()).to_vec(),
            ["Left", "Base", "theirs"]
        );
    }

    fn roles<'a>(headings: &'a [PaneHeading<'_>]) -> Vec<Option<&'a str>> {
        headings.iter().map(|h| h.role.as_deref()).collect()
    }

    fn tones(headings: &[PaneHeading<'_>]) -> Vec<Tone> {
        headings.iter().map(|h| h.tone).collect()
    }

    #[test]
    fn file_name_titles_carry_their_role() {
        let (d, names) = (three("a\n", "a\n", "a\n"), git_names());
        let headings = pane_headings(&d, PaneSet::LeftBaseRight, &names, Role::english);
        assert_eq!(roles(&headings), [Some("Left"), Some("Base"), Some("Right")]);
        assert_eq!(tones(&headings), [Tone::Left, Tone::Base, Tone::Right]);
        let two = pane_headings(&d, PaneSet::LeftRight, &names, Role::english);
        assert_eq!(roles(&two), [Some("Left"), Some("Right")]);
        assert_eq!(tones(&two), [Tone::Left, Tone::Right]);
    }

    #[test]
    fn a_title_that_names_its_role_has_no_role() {
        let (d, names) = (three("a\n", "a\n", "a\n"), FileNames::default());
        let headings = pane_headings(&d, PaneSet::LeftBaseRight, &names, Role::english);
        assert_eq!(roles(&headings), [None, None, None]);
        let labelled = with(
            b"a\n",
            b"a\n",
            b"a\n",
            MergeOptions::default(),
            Labels::three_way("LEFT", "", "theirs"),
        );
        let headings = pane_headings(&labelled, PaneSet::LeftBaseRight, &names, Role::english);
        assert_eq!(roles(&headings), [None, None, Some("Right")]);
    }

    #[test]
    fn the_caller_names_each_role() {
        let d = three("a\n", "a\n", "a\n");
        let marked = |role: Role| Cow::Owned(format!("<{}>", role.english()));
        let (named, unnamed) = (git_names(), FileNames::default());
        let headings = pane_headings(&d, PaneSet::LeftBaseRight, &named, marked);
        assert_eq!(roles(&headings), [Some("<Left>"), Some("<Base>"), Some("<Right>")]);
        let untitled = pane_headings(&d, PaneSet::LeftRight, &unnamed, marked);
        let titles: Vec<_> = untitled.iter().map(|h| h.title.as_ref()).collect();
        assert_eq!(titles, ["<Left>", "<Right>"]);
        assert_eq!(result_heading(None, Role::Result, marked).title, "<Result>");
        // A file named for the role in the caller's language needs no chip.
        let german = |_: Role| Cow::Borrowed("Ergebnis");
        assert_eq!(
            result_heading(Some(Path::new("out/ergebnis")), Role::Result, german).role,
            None
        );
        assert_eq!(
            result_heading(Some(Path::new("out/Result")), Role::Result, german).role.as_deref(),
            Some("Ergebnis")
        );
    }

    #[test]
    fn hidden_characters_in_a_title_show_as_escapes() {
        // RLO would draw `txt.cba` backwards; the escape shows it is there.
        let labelled = with(
            b"a\n",
            b"a\n",
            b"a\n",
            MergeOptions::default(),
            Labels::three_way("ours\u{202E}", "", "\u{200B}x"),
        );
        let names = FileNames::default();
        let headings = pane_headings(&labelled, PaneSet::LeftBaseRight, &names, Role::english);
        let titles: Vec<_> = headings.iter().map(|h| h.title.as_ref()).collect();
        assert_eq!(titles, [r"ours\u202e", "Base", r"\u200bx"]);
        let heading = result_heading(
            Some(Path::new("/repo/abc\u{202E}txt.exe")),
            Role::Result,
            Role::english,
        );
        assert_eq!(heading.title, r"abc\u202etxt.exe");
    }

    #[test]
    fn the_result_heading_names_the_output_file() {
        let heading =
            result_heading(Some(Path::new("/repo/src/foo.c")), Role::Result, Role::english);
        assert_eq!(heading.title, "foo.c");
        assert_eq!(heading.role.as_deref(), Some("Result"));
        assert_eq!(heading.tone, Tone::Edited);
    }

    #[test]
    fn the_result_heading_without_an_output_is_its_role() {
        let heading = result_heading(None, Role::Result, Role::english);
        assert_eq!(heading.title, "Result");
        assert_eq!(heading.role, None);
        assert_eq!(heading.tone, Tone::Edited);
    }

    #[test]
    fn a_result_file_named_for_its_role_has_no_role() {
        let heading = result_heading(Some(Path::new("out/RESULT")), Role::Result, Role::english);
        assert_eq!(heading.title, "RESULT");
        assert_eq!(heading.role, None);
    }

    #[test]
    fn a_result_path_without_a_file_name_shows_whole() {
        let heading = result_heading(Some(Path::new("..")), Role::Result, Role::english);
        assert_eq!(heading.title, "..");
        assert_eq!(heading.role.as_deref(), Some("Result"));
    }

    #[test]
    fn more_sides_take_the_left_tone_then_the_right() {
        let inputs = Inputs::new(
            vec![text(b"a\n"), text(b"a\n"), text(b"a\n")],
            vec![text(b"a\n"), text(b"a\n")],
        )
        .expect("three sides, two bases");
        let d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        let names = git_names();
        let headings = pane_headings(&d, PaneSet::sides(3), &names, Role::english);
        assert_eq!(roles(&headings), [Some("Side 1"), Some("Side 2"), None]);
        assert_eq!(tones(&headings), [Tone::Left, Tone::Right, Tone::Right]);
    }

    #[test]
    fn more_sides_are_numbered() {
        let inputs = Inputs::new(
            vec![text(b"a\n"), text(b"a\n"), text(b"a\n")],
            vec![text(b"a\n"), text(b"a\n")],
        )
        .expect("three sides, two bases");
        let d =
            MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels");
        assert_eq!(
            pane_titles(&d, PaneSet::sides(3), &FileNames::default()).to_vec(),
            ["Side 1", "Side 2", "Side 3"]
        );
        // Names for three inputs leave the third side to its number.
        assert_eq!(
            pane_titles(&d, PaneSet::sides(3), &git_names()).to_vec(),
            ["foo_LOCAL_1234.c", "foo_REMOTE_1234.c", "Side 3"]
        );
    }
}
