# merge-app

The GPUI shell: windows, panes, toolbar, menus and shortcuts. It draws what `merge-view` gives it. It reads and writes files through `merge-session`.

Public API:

- `run`, `init` (key bindings) and `open`.
- `MergeWindow` and `WindowSettings`: the merge window (DESIGN.md §A6.2).
- `diff_window`: the two-way diff window (DESIGN.md §A6.5).
- `dir_window`: the directory diff (DESIGN.md §A6.9).
- `tree_window` and `whole_window`: the diff editor (DESIGN.md §H5, §H7).
- `stack_window`, `history_window`, `evolog_window`, `absorb_window` and `split_window`: the jj tools (DESIGN.md part I). `route_view` holds the files, panes and keys that absorb and split share.
- `conflict_view`: a conflict in a diff opens as a merge (spec §7.5.4).
- `origin_column`: line origins in both windows.
- `settings_banner`: the bad lines of the config file.
- `decorations`: the frame that triad draws under client-side decorations.
- `resolve_queue`, `open_dialog` and `about`.
- `measure`: frame measurement under `TRIAD_MEASURE` (DESIGN.md §A6.7).
