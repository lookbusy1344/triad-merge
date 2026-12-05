//! Text patches and edit batches, shared by the merge result and the two-way diff buffers.

use std::ops::Range;

use ropey::Rope;
use serde::{Deserialize, Serialize};

use crate::text::LineEnding;

/// Replace `range` of a text, in byte offsets before the change, with `text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextPatch {
    pub range: Range<usize>,
    pub text: String,
}

/// One user action's patches: sorted, non-overlapping, with offsets in the text before any of
/// them. Insertions at the same offset land in batch order.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EditBatch(pub Vec<TextPatch>);

/// A batch that does not fit the text it edits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BatchError {
    #[error("edit {index} starts before the edit ahead of it ends")]
    OutOfOrder { index: usize },
    #[error("edit range {range:?} does not fit a text of {len} bytes")]
    BadRange { range: Range<usize>, len: usize },
    #[error("byte {offset} is inside a character")]
    NotCharBoundary { offset: usize },
}

/// A checked batch with its line breaks given the typed ending (spec §4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prepared {
    /// The batch as the text must hold it, with offsets in the text before the user's edit.
    pub patches: Vec<TextPatch>,
    /// The fixes to the text the user's edit left, with offsets in that text.
    pub corrections: Vec<TextPatch>,
    /// One insertion without a newline, which may join the undo step before it.
    pub typing: bool,
}

/// Check `batch` against `text`, drop patches that change nothing, and give inserted line
/// breaks the `ending`. `None` when nothing is left.
pub(crate) fn prepare(
    text: &Rope,
    EditBatch(patches): EditBatch,
    ending: LineEnding,
) -> Result<Option<Prepared>, BatchError> {
    check(text, &patches)?;
    let user: Vec<TextPatch> =
        patches.into_iter().filter(|p| !p.range.is_empty() || !p.text.is_empty()).collect();
    if user.is_empty() {
        return Ok(None);
    }
    let starts = starts_after(user.iter().map(|p| (p.range.clone(), p.text.len())));
    let (patches, corrections): (Vec<TextPatch>, Vec<Option<TextPatch>>) = user
        .into_iter()
        .zip(starts)
        .map(|(TextPatch { range, text }, start)| match ending_fix(&text, ending) {
            None => (TextPatch { range, text }, None),
            Some(fix) => {
                let fixed = [&text[..fix.range.start], &fix.text, &text[fix.range.end..]].concat();
                let correction =
                    TextPatch { range: start + fix.range.start..start + fix.range.end, ..fix };
                (TextPatch { range, text: fixed }, Some(correction))
            }
        })
        .unzip();
    let corrections = corrections.into_iter().flatten().collect();
    let typing = match patches.as_slice() {
        [p] => p.range.is_empty() && !p.text.contains('\n'),
        _ => false,
    };
    Ok(Some(Prepared { patches, corrections, typing }))
}

fn check(text: &Rope, patches: &[TextPatch]) -> Result<(), BatchError> {
    let len = text.len_bytes();
    let is_char_boundary = |offset| text.char_to_byte(text.byte_to_char(offset)) == offset;
    patches
        .iter()
        .enumerate()
        .try_fold(0, |previous_end, (index, p)| {
            let range = p.range.clone();
            if range.start > range.end || range.end > len {
                Err(BatchError::BadRange { range, len })
            } else if range.start < previous_end {
                Err(BatchError::OutOfOrder { index })
            } else if let Some(offset) =
                [range.start, range.end].into_iter().find(|&o| !is_char_boundary(o))
            {
                Err(BatchError::NotCharBoundary { offset })
            } else {
                Ok(range.end)
            }
        })
        .map(drop)
}

/// Make sorted `patches`, with offsets in `text` before any of them.
pub(crate) fn apply(text: &mut Rope, patches: &[TextPatch]) {
    for p in patches.iter().rev() {
        let start = text.byte_to_char(p.range.start);
        let end = text.byte_to_char(p.range.end);
        text.remove(start..end);
        text.insert(start, &p.text);
    }
}

/// The patches that take the text after sorted `patches` back to `text`.
pub(crate) fn inverse(patches: &[TextPatch], text: &Rope) -> Vec<TextPatch> {
    let starts = starts_after(patches.iter().map(|p| (p.range.clone(), p.text.len())));
    patches
        .iter()
        .zip(starts)
        .map(|(p, start)| TextPatch {
            range: start..start + p.text.len(),
            text: text.byte_slice(p.range.clone()).to_string(),
        })
        .collect()
}

/// When `undo` only removes one insertion, the insertion's end: where typing would go on.
pub(crate) fn caret_after(undo: &[TextPatch]) -> Option<usize> {
    match undo {
        [p] if p.text.is_empty() && !p.range.is_empty() => Some(p.range.end),
        _ => None,
    }
}

/// Where each of a sorted run of replacements starts once all are made. Each replaces `range`
/// with `len` units.
pub(crate) fn starts_after(
    replacements: impl IntoIterator<Item = (Range<usize>, usize)>,
) -> Vec<usize> {
    replacements
        .into_iter()
        .scan((0, 0), |(old_end, new_end), (range, len)| {
            let start = *new_end + (range.start - *old_end);
            (*old_end, *new_end) = (range.end, start + len);
            Some(start)
        })
        .collect()
}

/// One patch, with offsets in `text`, that gives each line break in it the `ending`: it spans
/// the first line break that needs a fix to the last. `None` when none does. A lone `\r` is not
/// a line break.
fn ending_fix(text: &str, ending: LineEnding) -> Option<TextPatch> {
    let insert = match ending {
        LineEnding::CrLf => "\r",
        LineEnding::Lf => "",
    };
    let (count, span) = fixes(text, ending).fold((0, None), |(count, span), fix| {
        let start = span.map_or(fix.start, |span: Range<usize>| span.start);
        (count + 1, Some(start..fix.end))
    });
    let span = span?;
    let mut out = String::with_capacity(span.len() + count * insert.len());
    let end = fixes(text, ending).take(count).fold(span.start, |at, fix| {
        out.push_str(&text[at..fix.start]);
        out.push_str(insert);
        fix.end
    });
    out.push_str(&text[end..span.end]);
    Some(TextPatch { range: span, text: out })
}

/// The ranges of `text` that a line break's fix replaces, in order: the point before a bare
/// `\n` for CRLF, the `\r` of a `\r\n` for LF.
fn fixes(text: &str, ending: LineEnding) -> impl Iterator<Item = Range<usize>> {
    text.match_indices('\n').filter_map(move |(i, _)| match (ending, text[..i].ends_with('\r')) {
        (LineEnding::CrLf, false) => Some(i..i),
        (LineEnding::Lf, true) => Some(i - 1..i),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(range: Range<usize>, text: &str) -> TextPatch {
        TextPatch { range, text: text.to_owned() }
    }

    fn prepared(text: &str, patches: &[TextPatch], ending: LineEnding) -> Prepared {
        prepare(&Rope::from_str(text), EditBatch(patches.to_vec()), ending)
            .expect("the batch fits")
            .expect("the batch changes the text")
    }

    #[test]
    fn a_paste_with_many_wrong_endings_gets_one_correction() {
        let lines = "x\n".repeat(1000);
        let p = prepared("ab", &[patch(1..1, &lines)], LineEnding::CrLf);
        let crlf = "x\r\n".repeat(1000);
        assert_eq!(p.patches, [patch(1..1, &crlf)]);
        // From the first `\n` to the last, which the correction leaves in place.
        assert_eq!(p.corrections, [patch(2..2 * 1000, &crlf[1..crlf.len() - 1])]);
    }

    #[test]
    fn each_patch_with_wrong_endings_gets_its_own_correction() {
        let p = prepared(
            "abcd",
            &[patch(1..1, "p\nq"), patch(2..3, "r"), patch(3..3, "\ns\n")],
            LineEnding::CrLf,
        );
        assert_eq!(p.patches, [patch(1..1, "p\r\nq"), patch(2..3, "r"), patch(3..3, "\r\ns\r\n")]);
        // After the user's edit the text is `a p\nq b r \ns\n d`.
        assert_eq!(p.corrections, [patch(2..2, "\r"), patch(6..8, "\r\ns\r")]);
    }

    #[test]
    fn crlf_in_an_lf_file_loses_its_carriage_returns_and_a_lone_cr_stays() {
        let p = prepared("", &[patch(0..0, "\rx\r\ny\r\n")], LineEnding::Lf);
        assert_eq!(p.patches, [patch(0..0, "\rx\ny\n")]);
        assert_eq!(p.corrections, [patch(2..6, "\ny")]);
    }

    #[test]
    fn a_paste_with_the_right_endings_needs_no_correction() {
        let p = prepared("", &[patch(0..0, "x\r\ny\r\n")], LineEnding::CrLf);
        assert_eq!(p.patches, [patch(0..0, "x\r\ny\r\n")]);
        assert_eq!(p.corrections, []);
        assert!(!p.typing, "a newline ends a typing run");
    }

    #[test]
    fn the_caret_follows_only_an_undo_that_removes_one_insertion() {
        assert_eq!(caret_after(&[patch(2..5, "")]), Some(5), "removes an insertion");
        assert_eq!(caret_after(&[patch(2..5, "x")]), None, "restores replaced text");
        assert_eq!(caret_after(&[patch(2..2, "x")]), None, "restores deleted text");
        assert_eq!(caret_after(&[patch(2..2, "")]), None, "changes nothing");
        assert_eq!(caret_after(&[patch(0..1, ""), patch(3..4, "")]), None, "two patches");
        assert_eq!(caret_after(&[]), None, "no patches");
    }
}
