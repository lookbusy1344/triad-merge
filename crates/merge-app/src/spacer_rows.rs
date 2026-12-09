//! The spacer rows that level a pane with the others (spec §5), handed to the editor as a
//! fixed `SpacerProvider`.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{EditorState, RopeExt as _, Spacer, SpacerProvider};
use gpui_kit::{App, Context, Entity};
use merge_view::spacer::LineSpacer;

/// A fixed list of spacers, sorted by line.
struct FixedSpacers(Vec<Spacer>);

impl SpacerProvider for FixedSpacers {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        let start = self.0.partition_point(|spacer| spacer.line() < lines.start);
        let end = self.0.partition_point(|spacer| spacer.line() < lines.end);
        self.0[start..end].to_vec()
    }
}

/// The editor's spacers for `rows` in a text of `line_count` lines; a line at or past the end
/// means rows below the last line. Rows on one line make one spacer, as the editor fills a
/// line's spacer rows with its notes in order.
fn spacers(rows: &[LineSpacer], line_count: usize) -> Vec<Spacer> {
    let last = line_count.saturating_sub(1);
    let mut sorted: Vec<LineSpacer> = rows
        .iter()
        .map(|spacer| LineSpacer { line: spacer.line.min(line_count), ..*spacer })
        .collect();
    sorted.sort_by_key(|spacer| spacer.line);
    let mut merged: Vec<LineSpacer> = Vec::with_capacity(sorted.len());
    for spacer in sorted {
        match merged.last_mut() {
            Some(at) if at.line == spacer.line => at.rows += spacer.rows,
            _ => merged.push(spacer),
        }
    }
    merged
        .into_iter()
        .filter(|spacer| spacer.rows > 0)
        .map(
            |LineSpacer { line, rows }| {
                if line < line_count {
                    Spacer::above(line, rows)
                } else {
                    Spacer::below(last, rows)
                }
            },
        )
        .collect()
}

/// Give `state` the spacer rows `rows`, a line at or past the end meaning rows below the last
/// line. They replace the rows given before and show from the next layout.
pub(crate) fn provide(state: &mut EditorState, rows: &[LineSpacer], cx: &mut Context<EditorState>) {
    let line_count = state.text().lines_len();
    let provider: Rc<dyn SpacerProvider> = Rc::new(FixedSpacers(spacers(rows, line_count)));
    state.set_spacer_provider(Some(provider), cx);
}

/// Give `editor` the spacer rows `rows`, as [`provide`] does, and place them in its display
/// map at once: a scroll set before the next layout counts them.
pub(crate) fn set(editor: &Entity<EditorState>, rows: &[LineSpacer], cx: &mut App) {
    editor.update(cx, |state, cx| provide(state, rows, cx));
    EditorState::ask_spacers(editor, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(rows: &[(usize, usize)], line_count: usize) -> Vec<(usize, usize, bool)> {
        let rows: Vec<_> = rows.iter().map(|&(line, rows)| LineSpacer { line, rows }).collect();
        spacers(&rows, line_count)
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
