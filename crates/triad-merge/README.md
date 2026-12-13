# triad-merge

The binaries: `triad-merge`, and `triad-merge-gui` for Windows (spec §6.1).

- `triad-merge` sends headless commands to `merge-cli` and GUI runs to `merge-app`. `merge-cli` does not link GPUI.
- `triad-merge-gui` is the Windows GUI-subsystem entry point. It takes the same command line and runs the window forms itself (DESIGN.md §A4.13).
