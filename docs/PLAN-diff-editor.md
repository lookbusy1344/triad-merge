# triad — diff editor plan

Inputs: [SPEC.md](SPEC.md), [PLAN.md](PLAN.md), [DESIGN.md](DESIGN.md). Rules for changes: `AGENTS.md`.

This file holds the open sections of part H. §H3–§H5 are built: spec §6.1 and §7.1, `DESIGN.md` §H3–§H5. Cite it by part and section: §H4 is section 4 here; §A–§F are in DESIGN.md. [PLAN.md](PLAN.md) §1–§3 carry its status and next steps. Each section is one or more commits, lands with its spec change, and follows the ground rules of §A1.

## H1 Goal

triad becomes jj's diff editor: the tool `jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i` and `jj diffedit` run to choose which changes go where. git gets the same feature as native commands that write the index (§H9).

| Command | Support | Proposed scope |
|---|---|---|
| `jj resolve`, `git mergetool` | Done | — |
| `jj diff --tool`, `jj interdiff --tool`, `git difftool` | File diff and directory listing built | File list beside the panes (§H10) |
| `jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i`, `jj diffedit` | Every changed path, one window each | §H7 |
| `git add -p`, `git reset -p`, `git restore -p` | No hook in git | `triad-merge stage`, `unstage`, `discard` (§H9) |

The selection is the core of the feature: per change, per line, and per file, with undo, in triad's merge window.

## H2 jj's diff editor contract

From jj's source at 0.47.1 (`cli/src/merge_tools/external.rs`, `diff_working_copies.rs`) and `docs/config.md`.

- jj names the tool in `ui.diff-editor`, or in `--tool` on the command. It runs `program` with `merge-tools.<tool>.edit-args`, in the user's working directory, with absolute paths. The default is `["$left", "$right"]`. `edit-args = []` refuses the tool for diff editing.
- jj checks out the two trees into a temporary directory named `jj-diff-<random>`: `left` holds the tree before, `right` the tree after. Only the changed paths are checked out, through sparse patterns. Each tree gets a `<name>_state` directory beside it.
- With `$output` in `edit-args` jj also checks out `output`, a copy of `right`. This is the three-pane form. jj makes every file in `left` read-only, and in the three-pane form every file in `right` too. Directories stay writable.
- jj reads the result back from `output`, else from `right`, with a working-copy snapshot: content, added and deleted files, the executable bit, symlinks. Ignored files count by the repository's ignore rules.
- Conflicted files are checked out with conflict markers in the configured style. The snapshot parses markers back in a file that was a conflict.
- `edit-invocation-mode`: `dir` (default) runs the tool once with the three directories. `file-by-file` runs it once per checked-out path, with `$left`, `$right` and `$output` naming that path in each tree. A path absent from a tree names a file that does not exist.
- A non-zero exit aborts the jj command and discards the result. In `file-by-file`, the first non-zero exit stops the loop.
- `JJ-INSTRUCTIONS` is written into `output`, else `right`, unless `ui.diff-instructions = false`. In the three-pane form `right` gets one too. Its text names the command and the commits, such as "You are moving changes from: X into commit: Y". jj deletes the file before the snapshot, so edits to it are lost. It is not a checked-out path, so `file-by-file` never passes it.
- jj gives the tool no labels and no command name beyond that text.

## H3 Selection as a merge

Built: spec §6.1, `DESIGN.md` §H3.

## H4 Step 1: `triad-merge edit`, file by file

Built: spec §6.1 and §7.1, `DESIGN.md` §H4.

## H5 Step 2: whole-file entries

Built: spec §6.1, `DESIGN.md` §H5. Open: in `file-by-file` mode a file that a directory replaced cannot come back, since jj passes the directory's files after it. §H7 sees both and writes the tree in order: removals, then files.

## H6 Step 3: line selection

Built: spec §6.1, `DESIGN.md` §H6.

## H7 Step 4: directory mode

One window for the whole change, with `edit-invocation-mode = "dir"`.

- `triad-merge edit LEFTDIR RIGHTDIR OUTPUTDIR`. `merge-session` pairs the three trees into entries (§H5) in path order, component by component, as the conflicted paths are ordered (spec §8.8). It skips `JJ-INSTRUCTIONS` at the top of each tree and the `_state` directories beside them.
- A file list sits left of the panes: one row per entry, with its path, its kind (added, deleted, mode, binary, symlink) and its state: all kept, some kept, none kept. The list is a uniform list, so 10 000 entries cost no more than 100. Keyboard: next and previous file; next change crosses into the next file. Keep File and Drop File act on the selected rows.
- Each text entry opens as a `MergeDocument` when first shown. A document with no picks is dropped from memory when it leaves the view and rebuilt when shown again.
- `JJ-INSTRUCTIONS` from OUTPUTDIR shows in a collapsible note above the list. It names the command and the commits; the panes keep the titles of §H3.
- Save & Exit writes every entry whose selection differs from right, then exits with 0. Cancel exits with 2 and writes nothing. A failed write shows an alert and leaves the window open; entries already written stay written, and the next save writes the rest.
- The recovery journal keys on the hashes of every entry's inputs and holds each document's command log.
- Spec §9 gains targets: open a 1 000-file change, step between files, save.
- `install --jj` writes `edit-invocation-mode = "dir"` when this lands.

## H8 Step 5: install

Built for `file-by-file`: spec §7.1, `DESIGN.md` §H8. Open: the switch to `dir`, with §H7.

## H9 Step 6: git parity

git has no diff editor hook: `git add -p`, `git reset -p` and `git restore -p` select in the terminal. triad gives git the same selection as native commands, through gix, as `resolve` does (spec §7.4).

```
triad-merge stage [PATH...]      # left: index, right: working tree, output: index
triad-merge unstage [PATH...]    # left: HEAD, right: index, output: index (what stays staged)
triad-merge discard [PATH...]    # left: index, right: working tree, output: working tree (what stays)
```

- The window is §H7's, over the changed paths, or the named ones.
- `stage` and `unstage` write blobs and index entries through gix, as `resolve` stages a resolved save (part D). The working tree is untouched. `discard` writes the working tree with the atomic write.
- In a jj repository these commands exit with 3 and name the jj command to use: jj's own commands select changes and run triad as their editor.
- `git difftool --dir-diff` and `jj diff --tool` in `dir` mode open the same window read-only (§H10).
- Tests: in git repositories built with gix: stage part of a hunk, a line, an added file, a deleted file, a mode change; unstage part of a staged change; discard a line; the index entry's blob and mode checked after each, and the working tree's bytes.

## H10 Step 7, optional: directory diff view

The directory window of §H7 without a result pane: two panes and the file list, for `jj diff --tool`, `jj interdiff --tool` and `git difftool --dir-diff` with `diff-invocation-mode = "dir"`. Edits follow spec §7.1's rules for where they land. This replaces §G6's list window, which opens one diff window per file, with one window per diff. It waits until §H7 has been used.

## H11 Tests

- `merge-core`: §H3's mapping gives `RightOnly` regions whose automatic output is right; dropping every region gives left; §H6's line rule.
- `merge-session`: tree pairing from directories laid out as jj lays them out: `jj-diff-<random>/{left,right,output}`, read-only files, `JJ-INSTRUCTIONS`, `_state` directories. Symlinks, modes and binary files as §H5 lists.
- `merge-cli`: `edit --headless --commands` for each §H5 entry kind, with output bytes, modes and exit codes; Cancel leaves OUTPUT as it was.
- `merge-app`: the selection layout's titles, counts and pick targets; the file list's states and keyboard; save with a failing write.
- Conformance: a fixture builds the commit in jj, internal jj and git repositories through jj-lib and gix, checks out the trees as jj does, runs `edit --headless`, and checks the tree jj would snapshot. The test never runs the jj executable.
- Release checklist: `jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i` and `jj diffedit` with triad as `ui.diff-editor`, by hand, in a jj repository, file by file and in `dir` mode; `stage`, `unstage` and `discard` in a git repository.

## H12 Order

1. §H3, §H4 and §H5: built.
2. §H8 for `file-by-file`: built.
3. §H6: line selection: built.
4. §H7, then §H8's switch to `dir`.
5. §H9.
6. §H10, if wanted.

## H13 Open points

- Pane titles. jj passes no labels. Parent and Change fit `split`, `squash -i` and `commit -i`; `restore -i` and `diffedit` read slightly off. Reading command names out of `JJ-INSTRUCTIONS` would be fragile, so the instructions show as text and the titles stay fixed.
- Whether §H6's line rule needs a mode that keeps a dropped removal beside its replacement, for a replaced line pair split one way and the other. git gui and jj's built-in editor use the rule above.
- Whether `unstage` and `discard` ship with `stage` or follow it.

## H14 Out of scope

- Selecting inside a binary file or a symlink target.
- Rename detection. jj and git hand over paths; a rename is a delete and an add.
- Resolving the conflicts inside a conflicted file during a diff edit; `resolve` does that.
