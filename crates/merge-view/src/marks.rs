//! Each region's mark in the result gutter (spec §5, §6.5): a label and a tone, so colour is
//! never the only signal. Unchanged regions with their automatic text have none.

use std::ops::Range;
use std::sync::LazyLock;

use merge_core::document::{MergeDocument, Resolution};
use merge_core::index::{Line, RegionIx};
use merge_core::merge3::{Kind, Source};

use merge_core::inherited::Inherited;

use crate::cancelled::Cancelled;

/// The colour family of a mark, which also colours its band in the result pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Left,
    Right,
    /// Side 3 of a merge of more than two sides.
    Side3,
    /// Side 4 of a merge of more than three sides.
    Side4,
    Base,
    /// Text from more than one input.
    Both,
    /// A moved block: [`Tone::Both`]'s colour, with a fainter band, since a move is context,
    /// not a change to act on.
    Moved,
    Conflict,
    Edited,
    /// The region contributes no text.
    Cleared,
    /// Merged word by word: text from more than one side within its lines.
    WordMerged,
    /// An unresolved conflict a parent commit holds too: [`Tone::Conflict`]'s marks and
    /// borders, in a quieter colour, since resolving the parent resolves it.
    Inherited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub label: &'static str,
    pub tone: Tone,
}

impl Mark {
    /// Whether a press on the mark acts: on an unresolved block's `!`, it picks the block
    /// (spec §5, Gutters).
    #[must_use]
    pub fn takes_press(self) -> bool {
        self == UNRESOLVED || self == INHERITED
    }
}

const LEFT: Mark = Mark { label: "L", tone: Tone::Left };
const RIGHT: Mark = Mark { label: "R", tone: Tone::Right };
const BASE: Mark = Mark { label: "B", tone: Tone::Base };
/// Every side made the same change.
const SAME: Mark = Mark { label: "=", tone: Tone::Both };
const SEVERAL: Mark = Mark { label: "+", tone: Tone::Both };
const UNRESOLVED: Mark = Mark { label: "!", tone: Tone::Conflict };
/// An unresolved conflict a parent holds too: [`UNRESOLVED`]'s label in the inherited tone.
const INHERITED: Mark = Mark { label: "!", tone: Tone::Inherited };
const EDITED: Mark = Mark { label: "E", tone: Tone::Edited };
const CLEARED: Mark = Mark { label: "-", tone: Tone::Cleared };
const WORD_MERGED: Mark = Mark { label: "W", tone: Tone::WordMerged };

/// The most digits that the mark column of the gutter has space for.
const MARK_DIGITS: u32 = 2;
/// The labels of the sides of a merge with more than two: the number of the side.
static SIDE_NUMBERS: LazyLock<Vec<String>> =
    LazyLock::new(|| (0..10_usize.pow(MARK_DIGITS)).map(|number| number.to_string()).collect());

/// A run of the result pane's text: its bytes, the tone behind them, and the gutter mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Band {
    pub bytes: Range<usize>,
    pub tone: Tone,
    pub mark: Mark,
    /// A block of an unresolved conflict after its first one: a faint line sets it apart from
    /// the block above it.
    pub divided: bool,
    /// A block of an unresolved conflict a parent holds too: its tone blends toward the
    /// inherited colour.
    pub inherited: bool,
}

/// The result pane's bands, in order, skipping regions without text. A picked or unresolved
/// region gets one band per source, in that source's tone; an unresolved one marks each with
/// [`UNRESOLVED`], or with [`INHERITED`] when `inherited` holds it, and [`frames`] gives the one
/// frame round them. Other regions get one band. Moves do not show: the result says which input
/// each line came from, and the top panes show moves.
#[must_use]
pub fn bands(doc: &MergeDocument, inherited: &Inherited) -> Vec<Band> {
    doc.region_ixs()
        .flat_map(|region| {
            let unresolved = *doc.resolution(region) == Resolution::Unresolved;
            let held = unresolved && inherited.contains(region);
            let flag = unresolved_mark(held);
            let blocks = doc.blocks(region);
            let whole = blocks.is_empty().then(|| {
                mark(doc, region, inherited).map(|mark| Band {
                    bytes: doc.region_bytes(region),
                    tone: mark.tone,
                    mark,
                    divided: false,
                    inherited: false,
                })
            });
            let first = blocks.iter().find(|(_, bytes)| !bytes.is_empty());
            let start = first.map(|(_, bytes)| bytes.start);
            let parts = blocks.into_iter().map(move |(source, bytes)| {
                let own = source_mark(doc, source);
                Band {
                    divided: unresolved && start != Some(bytes.start),
                    bytes,
                    tone: own.tone,
                    mark: if unresolved { flag } else { own },
                    inherited: held,
                }
            });
            whole.flatten().into_iter().chain(parts)
        })
        .filter(|band| !band.bytes.is_empty())
        .collect()
}

/// The frame of each unresolved conflict with text in the result, in order: the bytes of all its
/// blocks, and the conflict tone or, when `inherited` holds the conflict, the inherited tone.
#[must_use]
pub fn frames(doc: &MergeDocument, inherited: &Inherited) -> Vec<(Range<usize>, Tone)> {
    doc.region_ixs()
        .filter(|&region| *doc.resolution(region) == Resolution::Unresolved)
        .map(|region| (doc.region_bytes(region), unresolved_mark(inherited.contains(region)).tone))
        .filter(|(bytes, _)| !bytes.is_empty())
        .collect()
}

/// The unresolved conflict block holding result `line`: its region and source. A click on
/// the block's `!` picks that source (spec §5, Gutters). None for a line outside an
/// unresolved conflict, or past the last line.
#[must_use]
pub fn unresolved_block_at(doc: &MergeDocument, line: Line) -> Option<(RegionIx, Source)> {
    if line.get() >= doc.line_count() {
        return None;
    }
    let start = doc.byte_of_line(line);
    let region = doc.region_at_byte(start);
    if *doc.resolution(region) != Resolution::Unresolved {
        return None;
    }
    doc.blocks(region)
        .into_iter()
        .find(|(_, bytes)| bytes.contains(&start.get()))
        .map(|(source, _)| (region, source))
}

/// The look of a result placeholder: the band's tone, the gutter mark and the border tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceholderMark {
    pub tone: Tone,
    pub mark: Mark,
    pub border: Option<Tone>,
}

/// How a placeholder for `sources`' deletion in `region` looks: as the block those sources
/// would fill. In an unresolved conflict, the first source's tone with [`UNRESOLVED`] and a
/// conflict border. In a pick or an automatic region, the source's own mark, the same-change
/// mark for every side's automatic deletion, or the several-sources mark. With no sources,
/// the cleared mark.
///
/// # Panics
///
/// If the region does not exist.
#[must_use]
pub fn placeholder_mark(
    doc: &MergeDocument,
    region: RegionIx,
    sources: &[Source],
    inherited: &Inherited,
) -> PlaceholderMark {
    let flag = unresolved_mark(inherited.contains(region));
    let first = sources.first().map(|&s| source_mark(doc, s));
    let unresolved = *doc.resolution(region) == Resolution::Unresolved;
    let same =
        *doc.resolution(region) == Resolution::Auto && doc.region(region).kind == Kind::AllSame;
    let (tone, mark, border) = match (first, sources.len()) {
        (None, _) => (Tone::Cleared, CLEARED, None),
        (Some(own), _) if unresolved => (own.tone, flag, Some(flag.tone)),
        (Some(own), 1) => (own.tone, own, None),
        (Some(_), _) if same => (Tone::Both, SAME, None),
        (Some(_), _) => (Tone::Both, SEVERAL, None),
    };
    PlaceholderMark { tone, mark, border }
}

/// The mark of `region`; an unresolved conflict that `inherited` holds takes [`INHERITED`].
///
/// # Panics
///
/// If the region does not exist.
#[must_use]
pub fn mark(doc: &MergeDocument, region: RegionIx, inherited: &Inherited) -> Option<Mark> {
    let flag = unresolved_mark(inherited.contains(region));
    match doc.resolution(region) {
        Resolution::Auto => match doc.region(region).kind {
            Kind::Unchanged => None,
            Kind::OneSide(i) => Some(source_mark(doc, Source::Side(i))),
            Kind::AllSame => Some(SAME),
            Kind::WordMerged => Some(WORD_MERGED),
            Kind::Conflict => Some(flag),
        },
        Resolution::Pick(sources) => Some(match sources.as_slice() {
            [] => CLEARED,
            [source] => source_mark(doc, *source),
            _ => SEVERAL,
        }),
        Resolution::Lines(selection) => Some(match selection.as_slice() {
            [first, rest @ ..] if rest.iter().all(|p| p.source == first.source) => {
                source_mark(doc, first.source)
            }
            _ => SEVERAL,
        }),
        Resolution::Edited => Some(EDITED),
        Resolution::Unresolved => Some(flag),
    }
}

/// The mark of an unresolved conflict: [`INHERITED`] when a parent holds it too.
const fn unresolved_mark(inherited: bool) -> Mark {
    if inherited { INHERITED } else { UNRESOLVED }
}

/// The tone of `source`'s rows in a region of `kind` in the input panes, which show the
/// inputs and not the resolution. A side takes its own tone where it changed; the base takes
/// the base tone wherever any side changed.
#[must_use]
pub fn input_tone(kind: Kind, source: Source) -> Option<Tone> {
    match (kind, source) {
        (Kind::Unchanged, _) => None,
        (_, Source::Base(_)) => Some(Tone::Base),
        (Kind::OneSide(changed), Source::Side(i)) if changed != i => None,
        (_, Source::Side(i)) => Some(side_tone(i)),
    }
}

/// The mark in the input panes' gutters: conflicts only, since each pane's tone already
/// shows which sides changed; [`INHERITED`] for one a parent holds too.
#[must_use]
pub fn input_mark(kind: Kind, inherited: bool) -> Option<Mark> {
    (kind == Kind::Conflict).then_some(unresolved_mark(inherited))
}

/// How a region shows in one input pane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputLook {
    /// The tone of the band behind its rows.
    pub tone: Option<Tone>,
    /// The mark in the gutter.
    pub mark: Option<Mark>,
}

/// The look of `region`, of `kind`, in the pane of `source`. A side that jj cancels in a
/// conflict shows as a side that did not change.
#[must_use]
pub fn input_look(
    kind: Kind,
    source: Source,
    region: RegionIx,
    inherited: &Inherited,
    cancelled: &Cancelled,
) -> InputLook {
    if cancelled.contains(region, source) {
        return InputLook::default();
    }
    InputLook { tone: input_tone(kind, source), mark: input_mark(kind, inherited.contains(region)) }
}

/// The tone of a pane's heading: the tone its bands take.
#[must_use]
pub fn pane_tone(source: Source) -> Tone {
    match source {
        Source::Base(_) => Tone::Base,
        Source::Side(i) => side_tone(i),
    }
}

/// The tones of the sides, in order. A merge of more sides starts again from the first.
const SIDE_TONES: [Tone; 4] = [Tone::Left, Tone::Right, Tone::Side3, Tone::Side4];

fn side_tone(side: usize) -> Tone {
    SIDE_TONES[side % SIDE_TONES.len()]
}

/// The mark of a block from `source`. In a merge of more than two sides, a side takes its
/// [`merge_core::document::Labels::side_number`].
fn source_mark(doc: &MergeDocument, source: Source) -> Mark {
    match (source, doc.inputs().is_three_way()) {
        (Source::Base(_), _) => BASE,
        (Source::Side(0), true) => LEFT,
        (Source::Side(_), true) => RIGHT,
        (Source::Side(i), false) => {
            let number = doc.labels().side_number(i);
            let label = SIDE_NUMBERS.get(number).map_or(SEVERAL.label, String::as_str);
            Mark { label, tone: side_tone(i) }
        }
    }
}

#[cfg(test)]
mod tests {
    use merge_core::document::{Command, EditBatch, Labels, MergeOptions, TextPatch};
    use merge_core::merge3::Inputs;
    use merge_core::testing::{text, three};

    use super::*;
    use crate::status::Role;

    #[test]
    fn only_an_unresolved_blocks_mark_takes_a_press() {
        // Spec §5, Gutters: a press on a block's `!` picks it; one on any other mark does nothing.
        assert!(UNRESOLVED.takes_press());
        for mark in [LEFT, RIGHT, BASE, SAME, SEVERAL, EDITED, CLEARED, WORD_MERGED] {
            assert!(!mark.takes_press(), "{mark:?}");
        }
        assert!(!Mark { label: "0", tone: Tone::Left }.takes_press());
    }

    fn doc(inputs: Inputs) -> MergeDocument {
        MergeDocument::new(inputs, MergeOptions::default(), Labels::none()).expect("no labels")
    }

    /// Regions: 0 a, 1 B (left only), 2 c, 3 D (right only), 4 e, 5 F (both same), 6 g,
    /// 7 h (conflict), 8 i.
    fn mixed() -> MergeDocument {
        doc(Inputs::three_way(
            text("a\nb\nc\nd\ne\nf\ng\nh\ni\n"),
            text("a\nB\nc\nd\ne\nF\ng\nH\ni\n"),
            text("a\nb\nc\nD\ne\nF\ng\nX\ni\n"),
        ))
    }

    fn toggle(doc: &mut MergeDocument, region: RegionIx, source: Source) {
        doc.apply(Command::Toggle { region, source }).expect("region and source exist");
    }

    /// `mixed` with its conflict, region 7, held by a parent.
    fn inherited_mixed() -> (MergeDocument, Inherited) {
        let d = mixed();
        let parent = Inputs::three_way(
            text("a\nb\nc\nd\ne\nf\ng\nh\ni\n"),
            text("a\nb\nc\nd\ne\nf\ng\nH\ni\n"),
            text("a\nb\nc\nd\ne\nf\ng\nX\ni\n"),
        );
        let inherited = Inherited::find(&d, &[parent]);
        assert!(inherited.contains(RegionIx::new(7)));
        (d, inherited)
    }

    #[test]
    fn an_inherited_conflict_takes_the_inherited_mark_and_border() {
        let (d, inherited) = inherited_mixed();
        assert_eq!(mark(&d, RegionIx::new(7), &inherited), Some(INHERITED));
        assert_eq!(INHERITED.label, UNRESOLVED.label);
        assert!(INHERITED.takes_press());
        // `mixed`'s result: H then X for the conflict at bytes 14..18.
        let flagged =
            |bytes, tone, divided| Band { bytes, tone, mark: INHERITED, divided, inherited: true };
        assert_eq!(
            bands(&d, &inherited)[3..],
            [flagged(14..16, Tone::Left, false), flagged(16..18, Tone::Right, true)]
        );
        assert_eq!(frames(&d, &inherited), [(14..18, Tone::Inherited)]);
        assert_eq!(input_mark(Kind::Conflict, true), Some(INHERITED));
        assert_eq!(input_mark(Kind::OneSide(0), true), None);
        // Other regions keep their marks.
        assert_eq!(mark(&d, RegionIx::new(1), &inherited), Some(LEFT));
    }

    #[test]
    fn a_picked_inherited_conflict_shows_its_pick() {
        let (mut d, inherited) = inherited_mixed();
        toggle(&mut d, RegionIx::new(7), Source::Side(1));
        assert_eq!(mark(&d, RegionIx::new(7), &inherited), Some(RIGHT));
        // The pick's band is right's own: X at bytes 14..16.
        assert_eq!(bands(&d, &inherited)[3..], [band(14..16, Tone::Right, RIGHT)]);
    }

    #[test]
    fn an_inherited_conflicts_placeholder_takes_the_inherited_look() {
        // Left deletes the conflicted line, right changes it; the parent holds the same.
        let inputs = || three("a\nb\nc\n", "a\nc\n", "a\nB\nc\n");
        let d = doc(inputs());
        let inherited = Inherited::find(&d, &[inputs()]);
        assert_eq!(
            placeholder_mark(&d, RegionIx::new(1), &[Source::Side(0)], &inherited),
            PlaceholderMark { tone: Tone::Left, mark: INHERITED, border: Some(Tone::Inherited) }
        );
    }

    #[test]
    fn a_word_merged_region_shows_its_own_mark_until_picked() {
        let options = MergeOptions {
            hunk_level: merge_core::merge3::HunkLevel::Word,
            ..MergeOptions::default()
        };
        let inputs = three("x = 1;\n", "y = 1;\n", "x = 2;\n");
        let mut d = MergeDocument::new(inputs, options, Labels::none()).expect("no labels");
        assert_eq!(mark(&d, RegionIx::new(0), &Inherited::NONE), Some(WORD_MERGED));
        assert_eq!(WORD_MERGED.tone, Tone::WordMerged);
        assert_eq!(
            bands(&d, &Inherited::NONE),
            [band(0..7, Tone::WordMerged, WORD_MERGED)],
            "one band over the merged text"
        );
        toggle(&mut d, RegionIx::new(0), Source::Side(0));
        assert_eq!(mark(&d, RegionIx::new(0), &Inherited::NONE), Some(LEFT));
        d.apply(Command::Undo).expect("undoes");
        assert_eq!(mark(&d, RegionIx::new(0), &Inherited::NONE), Some(WORD_MERGED));
        assert_eq!(input_mark(Kind::WordMerged, false), None);
    }

    #[test]
    fn automatic_regions_show_their_kind() {
        let d = mixed();
        let marks: Vec<Option<Mark>> =
            d.region_ixs().map(|r| mark(&d, r, &Inherited::NONE)).collect();
        assert_eq!(
            marks,
            vec![
                None,
                Some(LEFT),
                None,
                Some(RIGHT),
                None,
                Some(SAME),
                None,
                Some(UNRESOLVED),
                None
            ]
        );
    }

    fn band(bytes: Range<usize>, tone: Tone, mark: Mark) -> Band {
        Band { bytes, tone, mark, divided: false, inherited: false }
    }

    fn unresolved(bytes: Range<usize>, tone: Tone, divided: bool) -> Band {
        Band { divided, ..band(bytes, tone, UNRESOLVED) }
    }

    // `mixed`'s result: a B c D e F g, then H X for the conflict, then i, two bytes each.

    #[test]
    fn an_unresolved_conflict_shows_each_side_in_its_tone_with_the_unresolved_mark() {
        assert_eq!(
            bands(&mixed(), &Inherited::NONE),
            [
                band(2..4, Tone::Left, LEFT),
                band(6..8, Tone::Right, RIGHT),
                band(10..12, Tone::Both, SAME),
                unresolved(14..16, Tone::Left, false),
                unresolved(16..18, Tone::Right, true),
            ]
        );
    }

    #[test]
    fn one_frame_goes_round_all_the_blocks_of_an_unresolved_conflict() {
        let mut d = mixed();
        assert_eq!(frames(&d, &Inherited::NONE), [(14..18, Tone::Conflict)]);
        toggle(&mut d, RegionIx::new(7), Source::Side(1));
        assert_eq!(frames(&d, &Inherited::NONE), []);
    }

    #[test]
    fn a_pick_of_several_sources_shows_each_in_its_own_tone_and_order() {
        let mut d = mixed();
        d.apply(Command::Pick {
            region: RegionIx::new(7),
            sources: vec![Source::Side(1), Source::Side(0)],
        })
        .expect("right then left");
        assert_eq!(
            bands(&d, &Inherited::NONE)[3..],
            [band(14..16, Tone::Right, RIGHT), band(16..18, Tone::Left, LEFT)]
        );
        d.apply(Command::Pick { region: RegionIx::new(7), sources: vec![Source::Base(0)] })
            .expect("base");
        assert_eq!(bands(&d, &Inherited::NONE)[3..], [band(14..16, Tone::Base, BASE)]);
    }

    #[test]
    fn a_moved_block_in_the_result_keeps_its_regions_band_and_mark() {
        // Left moves `m1 m2` below `a b c`, between new `n` and `o`: region 2, result bytes
        // 6–16, is left's text, whatever moved within it.
        let d = doc(three("m1\nm2\na\nb\nc\n", "a\nb\nc\nn\nm1\nm2\no\n", "m1\nm2\na\nb\nc\n"));
        assert_eq!(bands(&d, &Inherited::NONE), [band(6..16, Tone::Left, LEFT)]);
    }

    #[test]
    fn cleared_regions_have_no_band_and_edited_ones_one() {
        let mut d = mixed();
        d.apply(Command::Clear { region: RegionIx::new(7) }).expect("clear");
        assert_eq!(bands(&d, &Inherited::NONE).len(), 3);
        d.apply(Command::Undo).expect("undo");
        // Type after the conflict's H: the region becomes one edited band.
        d.apply(Command::Edit(EditBatch(vec![TextPatch { range: 15..15, text: "x".to_owned() }])))
            .expect("type");
        assert_eq!(bands(&d, &Inherited::NONE)[3..], [band(14..19, Tone::Edited, EDITED)]);
    }

    #[test]
    fn input_panes_tone_only_the_sides_that_changed() {
        let d = mixed();
        let tones = |region: RegionIx| {
            let kind = d.region(region).kind;
            [Source::Side(0), Source::Base(0), Source::Side(1)].map(|s| input_tone(kind, s))
        };
        let (l, b, r) = (Some(Tone::Left), Some(Tone::Base), Some(Tone::Right));
        assert_eq!(tones(RegionIx::new(0)), [None, None, None]);
        assert_eq!(tones(RegionIx::new(1)), [l, b, None]);
        assert_eq!(tones(RegionIx::new(3)), [None, b, r]);
        assert_eq!(tones(RegionIx::new(5)), [l, b, r]);
        assert_eq!(tones(RegionIx::new(7)), [l, b, r]);
    }

    #[test]
    fn input_tones_ignore_resolutions() {
        let mut d = mixed();
        toggle(&mut d, RegionIx::new(7), Source::Side(1));
        assert_eq!(input_tone(d.regions()[7].kind, Source::Side(0)), Some(Tone::Left));
        assert_eq!(input_tone(d.regions()[7].kind, Source::Side(1)), Some(Tone::Right));
    }

    #[test]
    fn each_of_four_sides_has_its_own_tone_and_the_fifth_has_the_first_again() {
        let four = [Tone::Left, Tone::Right, Tone::Side3, Tone::Side4];
        for (side, tone) in four.into_iter().chain(four).enumerate() {
            assert_eq!(input_tone(Kind::Conflict, Source::Side(side)), Some(tone), "{side}");
            assert_eq!(pane_tone(Source::Side(side)), tone, "{side}");
        }
        assert_eq!(input_tone(Kind::OneSide(2), Source::Side(2)), Some(Tone::Side3));
        assert_eq!(input_tone(Kind::OneSide(2), Source::Side(1)), None);
        assert_eq!(input_tone(Kind::OneSide(2), Source::Side(0)), None);
        assert_eq!(input_tone(Kind::Conflict, Source::Base(1)), Some(Tone::Base));
    }

    #[test]
    fn only_conflicts_get_an_input_mark() {
        let d = mixed();
        let marks: Vec<Option<Mark>> =
            d.regions().iter().map(|r| input_mark(r.kind, false)).collect();
        let mut expected = vec![None; 9];
        expected[7] = Some(UNRESOLVED);
        assert_eq!(marks, expected);
    }

    // `mixed`'s result lines: 0 a, 1 B, 2 c, 3 D, 4 e, 5 F, 6 g, 7 H, 8 X, 9 i.

    #[test]
    fn each_line_of_an_unresolved_conflict_names_its_blocks_source() {
        let d = mixed();
        let at = |line| unresolved_block_at(&d, Line::new(line));
        assert_eq!(at(7), Some((RegionIx::new(7), Source::Side(0))));
        assert_eq!(at(8), Some((RegionIx::new(7), Source::Side(1))));
    }

    #[test]
    fn lines_outside_an_unresolved_conflict_name_no_block() {
        let d = mixed();
        let at = |line| unresolved_block_at(&d, Line::new(line));
        // Unchanged, left only, right only, same change, the line after a conflict, the
        // line after the last and one well past it.
        for line in [0, 1, 3, 5, 6, 9, 10, 11] {
            assert_eq!(at(line), None, "line {line}");
        }
    }

    #[test]
    fn every_line_of_a_multi_line_block_names_its_source() {
        // Left writes three lines, right one: the conflict is result lines 1–4.
        let d = doc(three("a\nx\nz\n", "a\nL1\nL2\nL3\nz\n", "a\nR\nz\n"));
        let at = |line| unresolved_block_at(&d, Line::new(line));
        let (region, left, right) = (RegionIx::new(1), Source::Side(0), Source::Side(1));
        assert_eq!(
            [0, 1, 2, 3, 4, 5].map(at),
            [
                None,
                Some((region, left)),
                Some((region, left)),
                Some((region, left)),
                Some((region, right)),
                None
            ]
        );
    }

    #[test]
    fn a_resolved_or_edited_conflict_names_no_block() {
        let mut d = mixed();
        toggle(&mut d, RegionIx::new(7), Source::Side(0));
        toggle(&mut d, RegionIx::new(7), Source::Side(1));
        assert_eq!(unresolved_block_at(&d, Line::new(7)), None, "picked left then right");
        d.apply(Command::Undo).expect("undo");
        d.apply(Command::Undo).expect("undo");
        assert_eq!(
            unresolved_block_at(&d, Line::new(8)),
            Some((RegionIx::new(7), Source::Side(1)))
        );
        d.apply(Command::Edit(EditBatch(vec![TextPatch { range: 15..15, text: "x".to_owned() }])))
            .expect("type");
        assert_eq!(unresolved_block_at(&d, Line::new(7)), None, "edited");
    }

    #[test]
    fn a_wider_merge_names_each_sides_block() {
        let d = doc(Inputs::new(
            vec![text("a\nL\n"), text("a\nM\n"), text("a\nR\n")],
            vec![text("a\nb\n"), text("a\nb\n")],
        )
        .expect("three sides, two bases"));
        let at = |line| unresolved_block_at(&d, Line::new(line));
        let region = RegionIx::new(1);
        assert_eq!([1, 2, 3].map(at), [0, 1, 2].map(|side| Some((region, Source::Side(side)))));
    }

    #[test]
    fn picks_show_their_source_in_three_way_merges() {
        let mut d = mixed();
        toggle(&mut d, RegionIx::new(7), Source::Side(1));
        assert_eq!(mark(&d, RegionIx::new(7), &Inherited::NONE), Some(RIGHT));
        toggle(&mut d, RegionIx::new(7), Source::Side(1));
        toggle(&mut d, RegionIx::new(7), Source::Side(0));
        assert_eq!(mark(&d, RegionIx::new(7), &Inherited::NONE), Some(LEFT));
        toggle(&mut d, RegionIx::new(7), Source::Side(0));
        toggle(&mut d, RegionIx::new(7), Source::Base(0));
        assert_eq!(mark(&d, RegionIx::new(7), &Inherited::NONE), Some(BASE));
        toggle(&mut d, RegionIx::new(7), Source::Side(0));
        assert_eq!(mark(&d, RegionIx::new(7), &Inherited::NONE), Some(SEVERAL));
        // An unchanged region with a pick gets a mark too.
        toggle(&mut d, RegionIx::new(0), Source::Side(1));
        assert_eq!(mark(&d, RegionIx::new(0), &Inherited::NONE), Some(RIGHT));
    }

    #[test]
    fn picked_lines_show_their_source_or_several() {
        let mut d = doc(three("a\nb1\nb2\nb3\n", "a\nL1\nL2\nL3\n", "a\nR1\nR2\nR3\n"));
        let conflict = RegionIx::new(1);
        let lines = |d: &mut MergeDocument, source, lines| {
            d.apply(Command::ToggleLines { region: conflict, source, lines })
                .expect("the lines exist");
        };
        lines(&mut d, Source::Side(0), 0..1);
        lines(&mut d, Source::Base(0), 1..2);
        lines(&mut d, Source::Base(0), 1..2);
        assert_eq!(mark(&d, conflict, &Inherited::NONE), Some(LEFT), "one run of left");
        lines(&mut d, Source::Side(0), 2..3);
        assert_eq!(mark(&d, conflict, &Inherited::NONE), Some(LEFT), "two runs of left");
        lines(&mut d, Source::Side(1), 0..1);
        assert_eq!(mark(&d, conflict, &Inherited::NONE), Some(SEVERAL));
    }

    #[test]
    fn removing_the_only_pick_clears_the_region() {
        let mut d = mixed();
        // An automatic left-only region picks left, so the first toggle removes it.
        toggle(&mut d, RegionIx::new(1), Source::Side(0));
        assert_eq!(mark(&d, RegionIx::new(1), &Inherited::NONE), Some(CLEARED));
        toggle(&mut d, RegionIx::new(1), Source::Side(0));
        assert_eq!(mark(&d, RegionIx::new(1), &Inherited::NONE), Some(LEFT));
        toggle(&mut d, RegionIx::new(1), Source::Side(0));
        assert_eq!(mark(&d, RegionIx::new(1), &Inherited::NONE), Some(CLEARED));
        d.apply(Command::Clear { region: RegionIx::new(7) }).expect("region 7");
        assert_eq!(mark(&d, RegionIx::new(7), &Inherited::NONE), Some(CLEARED));
    }

    #[test]
    fn edits_show_as_edited_and_undo_restores_the_mark() {
        let mut d = mixed();
        // Region 1 holds "B\n" at bytes 2..4.
        d.apply(Command::Edit(EditBatch(vec![TextPatch { range: 3..3, text: "x".to_owned() }])))
            .expect("type");
        assert_eq!(mark(&d, RegionIx::new(1), &Inherited::NONE), Some(EDITED));
        d.apply(Command::Undo).expect("undo");
        assert_eq!(mark(&d, RegionIx::new(1), &Inherited::NONE), Some(LEFT));
    }

    #[test]
    fn sides_of_wider_merges_are_numbered() {
        let mut d = doc(Inputs::new(
            vec![text("a\n"), text("b\n"), text("c\n")],
            vec![text("x\n"), text("x\n")],
        )
        .expect("three sides, two bases"));
        assert_eq!(d.regions()[0].kind, Kind::Conflict);
        toggle(&mut d, RegionIx::new(0), Source::Side(2));
        assert_eq!(
            mark(&d, RegionIx::new(0), &Inherited::NONE),
            Some(Mark { label: "3", tone: Tone::Side3 })
        );
        toggle(&mut d, RegionIx::new(0), Source::Side(2));
        toggle(&mut d, RegionIx::new(0), Source::Side(0));
        assert_eq!(
            mark(&d, RegionIx::new(0), &Inherited::NONE),
            Some(Mark { label: "1", tone: Tone::Left })
        );
        toggle(&mut d, RegionIx::new(0), Source::Side(0));
        toggle(&mut d, RegionIx::new(0), Source::Base(1));
        assert_eq!(mark(&d, RegionIx::new(0), &Inherited::NONE), Some(BASE));
    }

    /// `+` tells of text from several sides, so side 10 has its own number too.
    #[test]
    fn a_side_with_two_digits_has_its_number() {
        let sides = (0..11).map(|n| text(&format!("{n}\n"))).collect();
        let mut d = doc(Inputs::new(sides, vec![text("x\n"); 10]).expect("eleven sides"));
        for (side, label, tone) in
            [(8, "9", Tone::Left), (9, "10", Tone::Right), (10, "11", Tone::Side3)]
        {
            toggle(&mut d, RegionIx::new(0), Source::Side(side));
            assert_eq!(mark(&d, RegionIx::new(0), &Inherited::NONE), Some(Mark { label, tone }));
            toggle(&mut d, RegionIx::new(0), Source::Side(side));
        }
    }

    /// Spec §7.5.7: copy `/1` has mark `1`, so the sides that no copy gives take the next free
    /// numbers. The headings give the same ones.
    #[test]
    fn a_side_without_a_copy_takes_a_number_that_no_copy_has() {
        let mut d = doc(Inputs::new(
            vec![text("a\n"), text("b\n"), text("c\n")],
            vec![text("x\n"), text("x\n")],
        )
        .expect("three sides, two bases"));
        d.number_copies(vec![None, None, Some(1)]);
        let labels = [0, 1, 2].map(|side| {
            toggle(&mut d, RegionIx::new(0), Source::Side(side));
            let label = mark(&d, RegionIx::new(0), &Inherited::NONE).map(|mark| mark.label);
            toggle(&mut d, RegionIx::new(0), Source::Side(side));
            label
        });
        assert_eq!(labels, [Some("2"), Some("3"), Some("1")]);
        let roles = [0, 1, 2].map(|side| Role::of(&d, Source::Side(side)));
        assert_eq!(roles, [Role::Side(2), Role::Side(3), Role::Side(1)]);
    }

    fn placeholder(tone: Tone, mark: Mark, border: Option<Tone>) -> PlaceholderMark {
        PlaceholderMark { tone, mark, border }
    }

    const L: Source = Source::Side(0);
    const R: Source = Source::Side(1);

    /// Left deletes b, c; right changes them. Region 1 is the conflict.
    fn left_deletes() -> MergeDocument {
        doc(three("a\nb\nc\nz\n", "a\nz\n", "a\nB\nC\nz\n"))
    }

    #[test]
    fn an_unresolved_placeholder_looks_like_a_conflict_block_in_its_sides_tone() {
        let d = left_deletes();
        assert_eq!(
            placeholder_mark(&d, RegionIx::new(1), &[L], &Inherited::NONE),
            placeholder(Tone::Left, UNRESOLVED, Some(Tone::Conflict))
        );
        let d = doc(three("a\nb\nz\n", "a\nB\nz\n", "a\nz\n"));
        assert_eq!(
            placeholder_mark(&d, RegionIx::new(1), &[R], &Inherited::NONE),
            placeholder(Tone::Right, UNRESOLVED, Some(Tone::Conflict))
        );
    }

    #[test]
    fn a_picked_placeholder_takes_its_sources_mark() {
        let mut d = left_deletes();
        d.apply(Command::Pick { region: RegionIx::new(1), sources: vec![R, L] }).expect("pick");
        assert_eq!(
            placeholder_mark(&d, RegionIx::new(1), &[L], &Inherited::NONE),
            placeholder(Tone::Left, LEFT, None)
        );
    }

    #[test]
    fn an_automatic_placeholder_takes_its_kinds_mark() {
        let one = doc(three("a\nb\nz\n", "a\nb\nz\n", "a\nz\n"));
        assert_eq!(
            placeholder_mark(&one, RegionIx::new(1), &[R], &Inherited::NONE),
            placeholder(Tone::Right, RIGHT, None)
        );
        let both = doc(three("a\nb\nz\n", "a\nz\n", "a\nz\n"));
        assert_eq!(
            placeholder_mark(&both, RegionIx::new(1), &[L, R], &Inherited::NONE),
            placeholder(Tone::Both, SAME, None)
        );
    }

    #[test]
    fn a_placeholder_for_several_picked_sources_takes_the_several_mark() {
        let mut both = doc(three("a\nb\nz\n", "a\nz\n", "a\nz\n"));
        both.apply(Command::Pick { region: RegionIx::new(1), sources: vec![R, L] }).expect("pick");
        assert_eq!(
            placeholder_mark(&both, RegionIx::new(1), &[R, L], &Inherited::NONE),
            placeholder(Tone::Both, SEVERAL, None)
        );
    }

    #[test]
    fn an_empty_pick_placeholder_is_cleared() {
        let mut d = left_deletes();
        d.apply(Command::Clear { region: RegionIx::new(1) }).expect("clear");
        assert_eq!(
            placeholder_mark(&d, RegionIx::new(1), &[], &Inherited::NONE),
            placeholder(Tone::Cleared, CLEARED, None)
        );
    }
}
