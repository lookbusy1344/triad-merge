use super::*;
use crate::boundaries::{Marked, node};
use crate::diff::{CaseRule, LineEndingRule, Whitespace};
use crate::testing::{text, three};

mod edits;
mod endings;
mod markers;
mod merge;
mod picks;
mod regions;
mod undo;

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

fn patch(range: Range<usize>, text: &str) -> TextPatch {
    TextPatch { range, text: text.to_owned() }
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

fn pick_all(scope: PickScope, sources: &[Source]) -> Command {
    Command::PickAll { scope, sources: sources.to_vec() }
}

/// Conflicts at regions 1, 3 and 5; unchanged lines between them.
fn three_conflicts() -> MergeDocument {
    doc("a\nb\nc\nd\ne\nf\ng\n", "a\nB1\nc\nD1\ne\nF1\ng\n", "a\nB2\nc\nD2\ne\nF2\ng\n")
}

/// Whether left, base and right are in `region`'s pick, in that order.
fn picked(d: &MergeDocument, region: usize) -> [bool; 3] {
    [L, B, R].map(|source| d.is_picked(RegionIx::new(region), source))
}

fn merge_style() -> MergeOptions {
    MergeOptions { marker_style: MarkerStyle::Merge, ..MergeOptions::default() }
}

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

fn region(kind: Kind, base: Range<usize>, left: Range<usize>, right: Range<usize>) -> Region {
    Region { kind, bases: vec![base], sides: vec![left, right] }
}

fn conflicted(d: &MergeDocument) -> String {
    match d.output() {
        Output::Conflicted(text) => text,
        Output::Resolved(text) => panic!("expected conflicts, got {text:?}"),
    }
}
