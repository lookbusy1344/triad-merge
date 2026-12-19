//! View model: aligned rows for each pane, scroll mapping between panes, navigation, highlight spans, status and line origins. Pure Rust, no GPUI.

pub mod blink;
pub mod chunks;
pub mod diff;
pub mod fold;
pub mod heights;
pub mod highlight;
pub mod left_edge;
pub mod line_pick;
pub mod local_time;
pub mod lookalikes;
pub mod marks;
pub mod merge_fold;
pub mod moves;
pub mod nav;
pub mod origin;
pub mod placeholder;
pub mod rows;
pub mod ruler;
pub mod runs;
pub mod scroll;
pub mod search;
pub mod selection;
pub mod spacer;
pub mod status;
pub mod tabs;
pub mod unified;
