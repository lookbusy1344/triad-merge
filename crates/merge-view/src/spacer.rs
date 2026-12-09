//! Spacer rows: blank display rows an editor sets above a buffer line to level a pane with
//! the others (spec §5).

use merge_core::index::RegionIx;

/// The spacer rows a fold row takes, in either window.
pub const FOLD_ROWS: usize = 1;

/// `rows` spacer rows above buffer line `line`. A line at or past the end of the text means
/// rows below the last line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSpacer {
    pub line: usize,
    pub rows: usize,
}

/// The spacer rows that level `region`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegionSpacer {
    pub region: RegionIx,
    pub spacer: LineSpacer,
}
