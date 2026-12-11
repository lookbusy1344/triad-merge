# merge-app

GPUI shell: windows, panes, toolbar, menus and shortcuts. A thin renderer over `merge-view`, reading and writing files through `merge-session`.

Public API: `run`, `init` (key bindings), `open`, `MergeWindow` and `WindowSettings` (the merge window, DESIGN.md §A6.2), `diff_window` (the two-way diff window, DESIGN.md §A6.5), `dir_window` (the directory diff, DESIGN.md §A6.9), `tree_window` and `whole_window` (the diff editor, DESIGN.md §H5, §H7), `stack_window`, `history_window`, `evolog_window` and `absorb_window` (the jj tools, DESIGN.md part I), `resolve_queue`, `open_dialog`, `about`, `measure` (frame measurement under `TRIAD_MEASURE`, DESIGN.md §A6.7).
