# merge-view

The view model: aligned rows for each pane, the scroll map between panes, navigation, highlight spans, status and line origins. It is pure Rust, with no GPUI. It uses `vcs` only for the origin types.

Public API:

- `rows::RowMap`, `scroll`, `nav`, `highlight`, `marks`, `status`, `tabs`, `search` and `local_time`.
- `fold` and `merge_fold`: collapsed regions.
- `diff` and `unified`: the two-way window.
- `heights`: wrapped and folded rows.
- `spacer` and `placeholder` rows.
- `chunks` and `runs`: the syntax colours of the top panes.
- `lookalikes::Lookalikes`: the lookalike characters to mark in a text (spec §5).
- `moves`, `line_pick` and `selection`: in the top panes.
- `ruler`, `blink` and `left_edge` (the sticky left edge).
- `origin::Origins`: gives each pane row and result line the commit that last changed it (spec §7.3). `commit_runs` goes with it.
