# triad — diff editor plan

Inputs: [SPEC.md](SPEC.md), [PLAN.md](PLAN.md), [DESIGN.md](DESIGN.md). Rules for changes: `AGENTS.md`.

This file holds the open sections of part H. §H3–§H9 are built: spec §6.1, §7.1 and §7.6, `DESIGN.md` §H3–§H9. Cite it by part and section. §H4 is section 4 here. §A–§F are in DESIGN.md. [PLAN.md](PLAN.md) §1–§3 hold its status and next steps. Each section is one or more commits and includes its spec change. Apply the rules in §A1.

## H1 Goal

triad becomes the diff editor of jj. `jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i` and `jj diffedit` run this tool to choose the destination of each change. git gets the same feature as native commands that write the index (§H9).

| Command | Support | Proposed scope |
|---|---|---|
| `jj resolve`, `git mergetool` | Done | — |
| `jj diff --tool`, `jj interdiff --tool`, `git difftool` | File diff and directory listing built | File list beside the panes (§H10) |
| `jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i`, `jj diffedit` | Done: every changed path, in one window | — |
| `git add -p`, `git reset -p`, `git restore -p` | Done: `triad-merge stage`, `unstage`, `discard` | — |

The selection is the core of the feature: for each change, each line and each file, with undo, in the merge window of triad.

## H2 jj's diff editor contract

This section comes from the source of jj at 0.48.0 (`cli/src/merge_tools/external.rs`, `diff_working_copies.rs`) and from `docs/config.md`.

- jj names the tool in `ui.diff-editor`, or in `--tool` on the command. It runs `program` with `merge-tools.<tool>.edit-args`, in the working directory of the user, with absolute paths. The default is `["$left", "$right"]`. With `edit-args = []`, jj does not use the tool as a diff editor.
- jj checks out the two trees into a temporary directory with the name `jj-diff-<random>`. `left` holds the tree before the change, and `right` holds the tree after it. jj checks out only the changed paths, through sparse patterns. Each tree gets a `<name>_state` directory next to it.
- If `edit-args` contains `$output`, jj also checks out `output`, a copy of `right`. This is the three-pane form. jj makes all files in `left` read-only. In the three-pane form, it also makes all files in `right` read-only. Directories stay writable.
- jj reads the result from `output`, or from `right` if there is no `output`. It reads it with a working-copy snapshot: content, added and deleted files, the executable bit and symlinks. The ignore rules of the repository apply to ignored files.
- jj checks out files with conflicts with conflict markers in the configured style. The snapshot parses the markers in a file that was a conflict.
- `edit-invocation-mode`: `dir` (the default) runs the tool one time with the three directories. `file-by-file` runs it one time for each checked-out path. `$left`, `$right` and `$output` then name that path in each tree. If a tree does not have the path, the name is of a file that does not exist.
- A non-zero exit stops the jj command and discards the result. In `file-by-file`, the first non-zero exit stops the loop.
- jj writes `JJ-INSTRUCTIONS` into `output`, or into `right` if there is no `output`. It does not write it if `ui.diff-instructions = false`. In the three-pane form, `right` also gets one. Its text names the command and the commits, such as "You are moving changes from: X into commit: Y". jj deletes the file before the snapshot, so edits to it are lost. It is not a checked-out path, so `file-by-file` never gives it to the tool.
- jj gives the tool no labels. It gives no command name other than in that text.

## H3 Selection as a merge

Built: spec §6.1, `DESIGN.md` §H3.

## H4 Step 1: `triad-merge edit`, file by file

Built: spec §6.1 and §7.1, `DESIGN.md` §H4.

## H5 Step 2: whole-file entries

Built: spec §6.1, `DESIGN.md` §H5. Open: in `file-by-file` mode, a file that a directory replaced cannot return, because jj gives the files of the directory after it. `dir` mode does not have this limit (`DESIGN.md` §H7).

## H6 Step 3: line selection

Built: spec §6.1, `DESIGN.md` §H6.

## H7 Step 4: directory mode

One window for the whole change, with `edit-invocation-mode = "dir"`.

Built: spec §6.1 and §6.2, `DESIGN.md` §H7.

## H8 Step 5: install

Built: spec §7.1, `DESIGN.md` §H8.

## H9 Step 6: git parity

Built: spec §7.6, `DESIGN.md` §H9.

## H10 Step 7, optional: directory diff view

This is the directory window of §H7 without a result pane. It has two panes and the file list. It is for `jj diff --tool`, `jj interdiff --tool` and `git difftool --dir-diff` with `diff-invocation-mode = "dir"`. The rules of spec §7.1 tell where the edits go. The list window of §G6 opens one diff window for each file. This step replaces it with one window for each diff. It waits until users have used §H7.

## H11 Tests

- `merge-core`: the mapping of §H3 gives `RightOnly` regions with right as their automatic output. A drop of all regions gives left. The line rule of §H6.
- `merge-session`: the pairs of trees from directories in the layout of jj: `jj-diff-<random>/{left,right,output}`, read-only files, `JJ-INSTRUCTIONS`, `_state` directories. Symlinks, modes and binary files, as §H5 lists them.
- `merge-cli`: `edit --headless --commands` for each kind of §H5 entry, with output bytes, modes and exit codes. Cancel does not change OUTPUT.
- `merge-app`: the titles, counts and pick targets of the selection layout. The states and keyboard of the file list. A save when the write fails.
- Conformance: a fixture builds the commit in jj, internal jj and git repositories through jj-lib and gix. It checks out the trees as jj does, and runs `edit --headless`. Then it checks the tree that jj makes a snapshot of. The test never runs the jj executable.
- Release checklist: by hand, in a jj repository, file by file and in `dir` mode: `jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i` and `jj diffedit` with triad as `ui.diff-editor`. In a git repository: `stage`, `unstage` and `discard`.

## H12 Order

1. §H3, §H4 and §H5: built.
2. §H8: built.
3. §H6: line selection: built.
4. §H7: built.
5. §H9: built.
6. §H10, if the owner wants it.

## H13 Open points

- Pane titles. jj gives no labels. Parent and Change are correct for `split`, `squash -i` and `commit -i`. For `restore -i` and `diffedit`, they are not fully correct. To read command names from `JJ-INSTRUCTIONS` is fragile. Thus the instructions show as text, and the titles do not change.
- The line rule of §H6 possibly must have a mode that keeps a dropped removal next to its replacement. This is for a replaced line pair that the user splits in two directions. git gui and the built-in editor of jj use the rule above.

## H14 Out of scope

- A selection in a binary file or in a symlink target.
- Rename detection. jj and git give paths. A rename is a delete and an add.
- Resolution of the conflicts in a file with conflicts during a diff edit. `resolve` does that.
