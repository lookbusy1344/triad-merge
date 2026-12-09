//! The spacer rows that level a pane with the others (spec §5), handed to the editor as a
//! fixed `SpacerProvider`.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{EditorState, RopeExt as _, Spacer, SpacerProvider};
use gpui_kit::{App, Context, Entity};

/// A fixed list of spacers, sorted by line.
struct FixedSpacers(Vec<Spacer>);

impl SpacerProvider for FixedSpacers {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        let start = self.0.partition_point(|spacer| spacer.line() < lines.start);
        let end = self.0.partition_point(|spacer| spacer.line() < lines.end);
        self.0[start..end].to_vec()
    }
}

/// The spacers for `rows`, each a buffer line and a count of rows above it, in a text of
/// `line_count` lines; a line at or past the end means rows below the last line. Rows on one
/// line make one spacer, as the editor fills a line's spacer rows with its notes in order.
fn spacers(rows: &[(usize, usize)], line_count: usize) -> Vec<Spacer> {
    let last = line_count.saturating_sub(1);
    let mut sorted: Vec<(usize, usize)> =
        rows.iter().map(|&(line, count)| (line.min(line_count), count)).collect();
    sorted.sort_by_key(|&(line, _)| line);
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(sorted.len());
    for (line, count) in sorted {
        match merged.last_mut() {
            Some((at, total)) if *at == line => *total += count,
            _ => merged.push((line, count)),
        }
    }
    merged
        .into_iter()
        .filter(|&(_, count)| count > 0)
        .map(|(line, count)| {
            if line < line_count { Spacer::above(line, count) } else { Spacer::below(last, count) }
        })
        .collect()
}

/// Give `state` the spacer rows `rows`: each a buffer line and a count of rows above it, a
/// line at or past the end meaning rows below the last line. They replace the rows given
/// before and show from the next layout.
pub(crate) fn provide(
    state: &mut EditorState,
    rows: &[(usize, usize)],
    cx: &mut Context<EditorState>,
) {
    let line_count = state.text().lines_len();
    let provider: Rc<dyn SpacerProvider> = Rc::new(FixedSpacers(spacers(rows, line_count)));
    state.set_spacer_provider(Some(provider), cx);
}

/// Give `editor` the spacer rows `rows`, as [`provide`] does, and place them in its display
/// map at once: a scroll set before the next layout counts them.
pub(crate) fn set(editor: &Entity<EditorState>, rows: &[(usize, usize)], cx: &mut App) {
    editor.update(cx, |state, cx| provide(state, rows, cx));
    EditorState::ask_spacers(editor, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(rows: &[(usize, usize)], line_count: usize) -> Vec<(usize, usize, bool)> {
        spacers(rows, line_count)
            .iter()
            .map(|spacer| (spacer.line(), spacer.rows(), spacer.is_above()))
            .collect()
    }

    #[test]
    fn rows_above_a_line_stand_above_it() {
        assert_eq!(placed(&[(0, 2), (3, 1)], 5), [(0, 2, true), (3, 1, true)]);
    }

    #[test]
    fn rows_at_or_past_the_end_stand_below_the_last_line() {
        assert_eq!(placed(&[(5, 1)], 5), [(4, 1, false)]);
        assert_eq!(placed(&[(9, 2)], 5), [(4, 2, false)]);
    }

    #[test]
    fn rows_on_one_line_make_one_spacer() {
        assert_eq!(placed(&[(2, 1), (2, 3)], 5), [(2, 4, true)]);
        // Two lines past the end both mean below the last line.
        assert_eq!(placed(&[(5, 1), (7, 2)], 5), [(4, 3, false)]);
    }

    #[test]
    fn a_count_of_zero_adds_no_spacer() {
        assert_eq!(placed(&[(1, 0)], 5), []);
    }

    #[test]
    fn spacers_come_in_line_order() {
        assert_eq!(placed(&[(3, 1), (1, 1), (3, 2)], 5), [(1, 1, true), (3, 3, true)]);
    }
}
