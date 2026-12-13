# merge-view

View model: aligned rows for each pane, scroll mapping between panes, navigation, highlight spans, status and line origins. Pure Rust, no GPUI.

Public API: `rows::RowMap`, `scroll`, `nav`, `highlight`, `marks`, `status`, `tabs`, `search`, `fold` and `merge_fold` for collapsed regions, `local_time`, `diff` and `unified` for the two-way window, `heights` for wrapped and folded rows, `spacer` and `placeholder` rows, `chunks` and `runs` for the top panes' syntax colours, `moves`, `line_pick` and `selection` in the top panes, `ruler`, `blink`, `left_edge` (the sticky left edge), and `origin::Origins`, which gives each pane row and result line the commit that last changed it (spec §7.3), with `commit_runs`. It depends on `vcs` for the origin types only.
