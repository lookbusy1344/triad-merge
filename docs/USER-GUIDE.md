# triad user guide

How to merge, diff and resolve with triad. jj comes first, then git, then plain files. `docs/SPEC.md` sets the exact behaviour; this guide shows the commands.

Keys are macOS keys. On Linux and Windows, ⌘ is Ctrl and ⌥ is Alt.

## Contents

1. [Set up](#1-set-up)
2. [The windows](#2-the-windows)
3. [jj](#3-jj)
4. [git](#4-git)
5. [Files outside a repository](#5-files-outside-a-repository)
6. [Scripts and agents](#6-scripts-and-agents)
7. [Settings](#7-settings)
8. [Exit codes](#8-exit-codes)
9. [Report a problem](#9-report-a-problem)

## 1. Set up

Install triad as the README says, then register it once per VCS:

```sh
triad-merge install --jj     # jj resolve, jj diff --tool triad, jj split --tool triad
triad-merge install --git    # git mergetool, git difftool
```

`install` names the binary it runs from. Rerun it after moving the binary.

triad finds the repository from the working directory. It reads and writes jj and git repositories in-process, so the commands in this guide work without `jj` or `git` installed. A directory with both `.jj` and `.git` is a jj repository.

## 2. The windows

### The merge window

Left and right sit side by side, each showing its changes from base. The editable result sits below. Changes on one side, or the same change on both, apply on their own. A conflict, marked `!`, waits for you; until then the result previews both sides, and a save writes conflict markers there.

![The merge window: left and right inputs above, the result below, with conflict 2 of 20 selected](../images/merge.png)

Resolve a conflict by picking sources, or type in the result. Each region's first row has a pick target per source: `●` picked, `◐` previewed in an unresolved conflict, `○` not picked. Several picks write in the order you click them. The toolbar's Left and Right buttons toggle the same picks in the current region and show pressed while it holds them. Its More menu holds Base, ticked while picked, both sides in either order, and None, which picks nothing.

To keep only some of a side's lines, click their line numbers in the top panes. A picked line's number shows bold in its pane's colour. Shift-click picks the run from the line clicked last; a second click turns a line off. Lines go into the result in the order you click them, so left and right lines can interleave. A line clicked right after the one above it in the same side joins it. A region's pick target replaces the lines with that whole side. Merge → Pick Selected Lines (⇧⌘L) picks the lines a selection in a top pane touches. In the result pane, each block of an unresolved conflict carries an orange `!` in the gutter; click it to keep that block's side alone.

| Action | Mac | Linux / Windows |
|---|---|---|
| Next / previous conflict | ⌘] / ⌘[, or ⌥⌘↓ / ⌥⌘↑ | Ctrl+] / Ctrl+[, or Ctrl+Alt+↓ / Ctrl+Alt+↑ |
| Next / previous difference | ⌘↓ / ⌘↑ | Ctrl+↓ / Ctrl+↑ |
| Go to the other end of a moved block | ⇧⌘M | Ctrl+Shift+M |
| Go to the file list and back (`edit` on directories) | ⇧⌘E | Ctrl+Shift+E |
| Toggle left / base / right in the current region | ⌘1 / ⌘2 / ⌘3 | Ctrl+1 / Ctrl+2 / Ctrl+3 |
| Take left then right / right then left | ⌘4 / ⌘5 | Ctrl+4 / Ctrl+5 |
| Clear the pick | ⌘0 | Ctrl+0 |
| Pick the lines selected in a top pane | ⇧⌘L | Ctrl+Shift+L |
| Undo / redo (picks and edits share one history) | ⌘Z / ⇧⌘Z | Ctrl+Z / Ctrl+Shift+Z |
| Show the base pane / the line origins | ⌘B / ⌘I | Ctrl+B / Ctrl+I |
| Collapse unchanged regions | ⌘U | Ctrl+U |
| Syntax colours / soft wrap / visible whitespace / scroll sync, on or off | ⌘Y / ⌘R / ⌘E / ⌘K | Ctrl+Y / Ctrl+R / Ctrl+E / Ctrl+K |
| Find / go to line | ⌘F / ⌘L | Ctrl+F / Ctrl+L |
| Save, leaving the merge open / save and exit / cancel | ⌘S / ⌘Q / ⌘W | Ctrl+S / Ctrl+Q / Ctrl+W |
| Save a copy elsewhere, leaving the merge open | ⇧⌘S | Ctrl+Shift+S |
| Open the settings file | ⌘, | Ctrl+, |

⌘S saves as you go, conflicts left as markers, and asks nothing. Under `triad-merge resolve` in a jj repository each save is a jj operation, `save PATH in triad`, so the operation log keeps your progress; in git a fully resolved save stages the file. If the repository cannot record a save, the status bar says so and the file stays written. ⌘Q saves and exits; ⌘W closes, asking first when anything changed since the last save.

The toolbar can take one side for every conflict left. The ruler at the right marks each change; click a mark to go there. Closing without a save exits 2; the VCS keeps its conflict. Closing after a save exits with that save's code: 0 when resolved, 1 with markers.

When another program changes the output file while the window is open, a banner says so at once, and the window asks once whether to go on: Keep Editing or Quit. Until you answer, the merge takes no picks or typing. After Keep Editing, Save & Exit replaces the file.

#### Moved and duplicated blocks

A block a side moved from one place to another shows teal at both ends in that side's pane, with a pill on each naming the other end, such as `↓ L40` or `↑ B1`. `B` names a line of base. With the base pane shown, the block's base lines take a pill for each side that moved it. Click the pill, or press ⇧⌘M in a region that holds an end, to go to the other end; going to a base line shows the base pane. The result pane shows no moves: a moved block there is marked with the side it came from, like any other text. When both sides add the same block at different places, by moving it or as new text, the merge holds it twice and reports no conflict. The status bar then counts it, `1 duplicated block`, and the ruler outlines both copies in the conflict colour. Right-click a copy for `Suggested: Drop Duplicate of Line N`, which deletes that copy and keeps the one on line N, in one undo step. Each copy offers it, so you choose which place keeps the block.

### The diff window

Two aligned, editable panes, each with copy to the other side. A block deleted in one place and inserted once in another shows teal at both ends, with an `M` beside it and a pill naming the other end's line, such as `R5 →`; click the `M` or the pill, or press ⇧⌘M with the caret in the block, to go to the other end. Each side has its own undo. A file changed on disk reloads, or asks first when the pane has unsaved edits; the caret and the view stay on their lines. A file that cannot be read keeps the pane's text, with a banner above the panes saying why. triad's own diffs open a conflicted file in the merge window in place of the diff (§3, Diff the working copy). A tool diff, the open dialog and `absorb` show conflict markers as text, under a banner. When your working-copy file gains markers while the diff is open, the banner's Resolve button opens the conflict in the merge window; when you finish there, the diff shows the result. Reloading follows file symlinks too, including the working-tree links from `git difftool -d`; replacing a link updates which file is watched. When one side is a past revision, that side is read-only. Edit → Copy as Patch copies the whole diff as a unified patch, as `git diff` prints it; Copy Difference as Patch copies the difference at the caret alone. View → Unified shows the diff in one read-only pane, each change's deleted lines above its inserted lines, with both sides' line numbers; choose it again to edit side by side. `diff-layout = unified` opens every diff window that way.

![The diff window: two Python files side by side, with moved code in teal and a pill naming the line of its other end](../images/diff.png)

⌘S saves each edited side and keeps the window open; ⌘Q saves and exits; ⌘W closes, asking first about unsaved edits. Under `triad-merge diff PATH`, the `diff` listing and `history` in a jj repository, each save is snapshotted at once, so jj sees it without another command. If jj cannot take the snapshot, a banner says why and the file stays saved. When jj or git runs triad as its diff tool, that command takes the files in.

### The directory list

Given two directories, `diff` lists the files that differ, counted in its header. An icon shows how each file changed: added, modified, deleted or moved; a copy shows the added icon. Hover the icon to name the change. The file name comes first, then its directory. Enter or a click opens a file in the diff window; closing that window lists the files again. Binary files are listed and do not open. A file renamed or moved, alone or with edits that keep half its bytes, is listed once, ends with `from old.rs`, and opens against its old file, as `jj diff` pairs renames. A new file that keeps half the bytes of a modified file ends with `copied from a.rs` and opens against that file's old side, as `jj diff` finds copies.

<img src="../images/dirs.png" width="521" alt="The directory list: twelve changed files, each with an icon for how it changed, two renames and a copy naming their source">

### Line origins

Line origins (⌘I) show the commit, author and jj change that wrote each line, in both windows.

### Text encodings

UTF-8 and UTF-16, LE or BE, read with or without a BOM, and a save keeps the file's BOM or its lack of one. A BOM sets the encoding. Without one, a file with NUL bytes in its first 8000 bytes is UTF-16 when it has a line feed there and no NUL character; the byte order with more line feeds wins. UTF-16 without a BOM and with no line feed in its first 8000 bytes does not open, and CJK UTF-16 without a BOM or a line break there shows garbled. Otherwise valid UTF-8 is UTF-8 and anything else is Windows-1252, which maps every byte to a character and back, so Latin-1 files merge to the bytes git and jj give. A file in another legacy encoding, such as Shift-JIS, shows garbled, and its bytes come back unchanged where no one edits them. A save refuses a character the file's encoding cannot hold, such as `ł` in a Windows-1252 file, names it and its line, and writes nothing. Any other file with a NUL byte in its first 8000 bytes is binary and does not open.

### Unusual characters

Both windows show each character that draws nothing, or changes how the text around it draws, as a grey badge with its code point, such as `U+202E`. These are control characters, bidirectional controls, zero-width characters, tag characters and similar; spec §5 lists them. A bidirectional control reorders nothing, so text that hides a Trojan Source trick reads in its true order. A space other than an ordinary space, such as a no-break space, draws on the same grey. A badge is one character: the caret steps over it in one move, and copying copies the character. `fixtures/demo/README.md` has a merge to try.

## 3. jj

Sections without a mark work the same in git (§4). Those marked *jj-enabled* rest on what jj records: conflicts in commits, the operation log, the evolog and the commits that wrote each line. git has no form of them.

### From jj's own commands

`triad-merge install --jj` makes triad jj's merge editor (`ui.merge-editor`) and adds it as the diff tool `triad`. jj then calls triad itself:

```sh
jj resolve                          # each conflicted file in @, in turn
jj resolve src/lib.rs               # one file
jj resolve -r xyz src/lib.rs        # a conflict in another commit; jj rewrites it and rebases the descendants
jj resolve --list                   # the conflicted files, without opening triad
jj diff --tool triad                # the files @ changed, in a list; each opens in the diff window
jj diff --tool triad src/lib.rs
jj diff --tool triad -r xyz         # what commit xyz changed
jj diff --tool triad --from main --to xyz src/lib.rs   # any two revisions
```

Under `jj resolve`, a save with conflicts left exits 1. jj reads the saved markers back and keeps the rest of the conflict in the commit. Cancel (exit 2) leaves the conflict as it was.

`install --jj` sets `diff-invocation-mode = "dir"`, so jj passes two directories holding the changed files and triad lists them (§2). `jj diff --tool` passes temporary copies. When a right-side file is the working copy, triad opens the working-copy file instead, so edits there persist. Every other copy opens read-only under a banner, since jj deletes it after the diff: to edit a file, run `triad-merge diff PATH`. This needs `diff-do-chdir = false`, which `install --jj` writes.

### Choose which changes go where

`jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i` and `jj diffedit` run a diff editor to choose changes. After `install --jj`, `--tool triad` makes it triad:

```sh
jj split --tool triad               # the kept changes stay in this commit, the dropped ones go into a new one
jj squash -i --tool triad           # move the kept changes into the parent
triad-merge install --jj --diff-editor      # use triad without --tool
```

Without `--diff-editor`, `install --jj` leaves `ui.diff-editor` as it is. To go back to jj's own editor, run `jj config unset --user ui.diff-editor`.

One window opens for the whole change, with the changed files in a list at the left. Every change starts kept. The note above the list says what jj does with your choice; click it to read the rest.

![The window under jj split: the changed files in a list, one of them kept in part, with the parent, the change and the selected result beside it](../images/edit.png)

- Press the circle beside a change in the Parent pane (⌘1) to drop it, or in the Change pane (⌘3) to keep it again. The Selected pane shows the file jj gets, and you can edit it.
- The circle beside a file drops it or keeps it whole, and the one over the list does so for every file. It is full while a file is kept whole, half filled in part, and empty when the file is dropped.
- ⌘↓ and ⌘↑ go to the next and previous change, from file to file. In the list, ↑ ↓ show a file, Space presses its circle and Enter goes to the panes; ⇧⌘E goes back to the list.
- Save & Exit (⌘Q) writes every file and lets jj go on. Cancel (⌘W) stops the jj command, which then changes nothing. After a crash, run the command again and triad offers your choices back.

To split one change, click line numbers. Bold numbers are the lines in the Selected pane. Click a bold number in the Change pane to drop that added line; click a number in the Parent pane to bring that removed line back. Shift-click gives every line since your last click the same state, and ⇧⌘L turns the selected lines off or on. The circles show half filled while a change is kept in part. Removed lines you bring back go above the added lines you keep; edit the Selected pane if you want another order.

An added or deleted text file works the same way. Drop all of an added file's text and the file is left out; drop a deletion and the file comes back. When a file became executable, or stopped being so, the toolbar has a button for that change.

A binary file, a symbolic link, an empty file, or a change of mode or encoding alone has no lines to choose. Two rows, Parent and Change, stand in place of the panes: select the one you want with a click or ↑ ↓.

A file that holds conflict markers opens under a banner. jj reads the markers back, so keep or drop each conflict whole.

Name files to see only those: `jj split --tool triad src/a.rs src/b.rs`. When a directory has replaced a file, drop the directory's files to bring the file back.

The `triad-merge` commands below do the same work and more, without the `jj` binary.

### Resolve conflicts in the working copy

```sh
triad-merge resolve           # the first conflicted file, then the next after each save
triad-merge resolve src/lib.rs
```

A conflict of more than two sides shows each side in a pane of its own. Sides count as jj shows them: jj drops pairs of terms that cancel. The conflict badge in the toolbar names the sides the current conflict keeps: `Conflict 3 of 10 · 2 of 3 sides · 5 unresolved`.

Each save is its own jj operation, `save PATH in triad`; `jj undo` reverts it. A save with conflicts left exits 1 and keeps them in the commit as a conflict with fewer hunks. Build on it and come back later:

```sh
triad-merge resolve a.rs      # resolve two of three conflicts and save
jj new                        # work on top
jj edit xyz                   # back to the conflicted commit
triad-merge resolve a.rs      # finish
```

Each save in a commit with descendants rebases them, as any jj rewrite does. A descendant of a partly resolved commit can show more than two sides for a conflict: jj [rebases a conflicted file](https://docs.jj-vcs.dev/latest/technical/conflicts/) by combining whole versions of it, and triad shows each version in a pane of its own. Resolving in the ancestor clears it in every descendant.

Without a window: `triad-merge resolve --headless src/lib.rs` writes the automatic merge, with markers for the conflicts.

### Diff the working copy

```sh
triad-merge diff src/lib.rs        # against @-; edits save to the working copy
triad-merge diff                   # the changed files against @-, in a list
triad-merge diff --rev 'trunk()'   # the changed files against trunk()
```

`triad-merge diff` with no file snapshots the working copy first, as jj's commands do, then lists the files that differ. Each opens against the revision; edits save to the working copy.

When `@` is a merge, the left side is the file in the merge of the parents' trees, as `jj diff` shows it.

A conflicted file opens in the merge window, never as conflict markers. When the working-copy file holds the conflict, the merge window resolves it, as `triad-merge resolve` does. When the left side holds a conflict jj stores and the working-copy file has none, a read-only merge window shows the conflict, each region filled as the file resolves it. This holds for `diff PATH`, `--rev`, `--op` and the list. **Show as diff** in the merge window's banner shows the diff it stands in for, markers included, in the same window; **Show as merge** switches back. Each view keeps its place, and the merge keeps your picks.

### Diff against older revisions

`--rev` takes any revset, with your revset aliases. A revset of several commits reads from the merge of their trees.

```sh
triad-merge diff src/lib.rs --rev 'trunk()'
triad-merge diff src/lib.rs --rev xyz
triad-merge diff src/lib.rs --rev '@--'
```

The left side is read-only; the right is the working-copy file, and edits save there. A file absent at the revision shows empty, its title ending in "(no file)".

To compare two revisions, neither the working copy, use `jj diff --tool triad --from abc --to xyz` (§3, "From jj's own commands").

### Diff against an earlier state of the working copy (jj-enabled)

jj snapshots the working copy at every jj command, and its operation log keeps each snapshot. Code you overwrote between two commits is still there.

```sh
triad-merge history src/lib.rs                  # a window on each version of the file, newest first
triad-merge history src/lib.rs --limit 20       # the newest 20; stops reading the log there
triad-merge history src/lib.rs --list           # print the list instead
triad-merge diff src/lib.rs --op f5a69619   # one version against the working copy
```

`history` opens a window listing each version, under the operation where it first appeared. Click one, or select it with ↑ and ↓ and press Enter, to see what it changed: the version before it on the left, this one on the right, both read-only. Its compare button at the row's end, or Space, opens it against the working-copy file instead: the version on the left, the file on the right. Copy lines back and save to restore them. If the file is in conflict now, the compare button opens its conflict in the merge window, as `triad-merge resolve` does. A version that holds a conflict opens in a read-only merge window (§3, Compare a change with an earlier version of itself). One diff window is open at a time. When it closes, the list loads again and a save shows as a new version at the top. Closing the history window, or Escape or ⌘W, exits 0.

<img src="../images/history.png" width="601" alt="The history window: seven versions of src/upload.py, newest first, each with its operation, local time, description and a compare icon button">

The windows show times as `jj log` does: local time, `2026-11-13 15:35:02`. `--list` prints the same list with each time in its own offset:

```
15eaadca 2026-11-13T15:35:02+00:00 snapshot working copy
f5a69619 2026-11-13T15:35:02+00:00 snapshot working copy
f09f484b 2026-11-13T15:35:02+00:00 add workspace 'default' (absent)
```

`(absent)`, `(conflict)` and `(other)` mark an operation where the path held no file, a conflict, or a symlink or directory. `diff --op` opens one version without the window; `--op` takes what `jj --at-op` takes: an ID prefix, `@`, `@-`. The history is as fine as jj's snapshots: one per jj command, or more with jj's file watcher.

### Compare a change with an earlier version of itself (jj-enabled)

jj keeps each version of a change in its evolog: every snapshot, describe, rebase and squash. `diff --since` shows what changed in a change since an earlier version, with a rebase taken out: triad rebases the earlier version onto the change's parents first, as `jj interdiff` does.

```sh
triad-merge evolog                           # a window of the versions of @'s change
triad-merge evolog -r xyz --list --limit 5   # print the newest 5 of change xyz
triad-merge diff --since 0123abcd            # a window of the files @'s change edited since
triad-merge diff src/lib.rs --since 0123abcd # one file, in the diff window
triad-merge diff --since 0123abcd -r xyz --inspect --json
triad-merge evolog -r '@-'                   # the change below @
triad-merge diff --since 0123abcd -r '@-'    # the change below @ since version 0123abcd
```

`evolog -r`, `diff --since` and its `-r` each take a revset that names one commit, with your revset aliases. A revset that names no commit, or several, is an error. `--since` also takes the commit ID of a hidden version, as `evolog` lists it.

`evolog` opens a window that lists each version: its commit, the time and description of the operation that wrote it, and `(conflict)` when the version holds one. The top row is the current version, marked `@` when the change is the working copy's, else `current`. A version with no file change since, such as one a `jj describe` replaced, shows muted with `(no changes)` once triad has checked. Select a version, with a click or ↑ and ↓, and the lower half lists the files the change edited since it, as `diff --since COMMIT` does; a version that differs in nothing says `No difference from the current version.` there. Press Enter to move to the files, then Enter or a click opens one in the diff window, the earlier version on the left; Escape goes back to the versions. One diff window is open at a time; another file brings it forward. Closing the evolog window, or Escape or ⌘W, exits 0.

<img src="../images/evolog.png" width="521" alt="The evolog window: nine versions of a change, newest first, the top one marked @; below them the three files the change edited since the selected version">

The directory window of `diff --since` is titled `CHANGE since SHORT`. A file opens in the diff window with the earlier version, rebased, on the left and the change on the right. Both sides are read-only: the comparison is of two commits, not of files on disk.

A conflicted version opens in a read-only merge window, in the evolog, `diff --since` or `history`. When the later version holds the conflict, the window shows it unresolved. When the earlier version holds it and the later one resolved it, each region is filled as the later version resolved it; a region whose surrounding lines the later version also changed stays marked, and the banner says so. **Show as diff** and **Show as merge** switch the window between the merge and the diff of the two versions; ⌘W in either returns to the list.

`evolog --list` prints the same list, one line per version, with the operation's ID after the commit and each time in its own offset:

```
5c0e9a3b 6f1d0a27 2026-11-22T10:04:11+01:00 rebase commit
0123abcd 3a9c55e1 2026-11-22T09:58:40+01:00 snapshot working copy
```

The `--inspect` listing exits 0 when nothing differs, as after a rebase alone, and 1 when files differ. A file the rebase leaves conflicted opens in the merge window. Its diff, under **Show as diff**, shows jj's conflict markers in `snapshot` style, each side whole, whatever `ui.conflict-marker-style` says.

### Reuse an earlier resolution (jj-enabled)

When a change returns to a conflict it held before, as `jj restore --from` an earlier version does, the resolution you gave then is in the change's evolog. `--reuse` takes it.

```sh
triad-merge resolve src/lib.rs --reuse --headless             # take each earlier resolution, then save
triad-merge resolve src/lib.rs --reuse --headless --dry-run   # say how many it would take; write nothing
triad-merge resolve src/lib.rs -r xyz --reuse --headless      # in commit xyz
```

It prints `reused 2 earlier resolutions`, then saves as `resolve --headless` does. A conflict with no earlier resolution stays. `--commands` runs after the reuse. A conflict a rebase made after you resolved it holds your resolution as one side, so it matches nothing: pick that side.

### Resolve conflicts in any commit (jj-enabled)

jj records conflicts in commits, so a rebase never stops halfway. triad resolves them where they sit, without `jj edit`.

```sh
triad-merge stack                     # a window of the conflicted mutable commits, newest first
triad-merge stack 'trunk()..@'        # any revset
triad-merge stack --list              # print the list instead
triad-merge resolve src/lib.rs -r xyz # resolve in commit xyz; @ stays where it is
triad-merge resolve src/lib.rs -r '@-'
triad-merge resolve src/lib.rs -r 'description(wip) & mine()'
```

`stack` opens a window that lists each commit's change ID and summary, then its conflicted paths. A divergent change, whose ID two commits share, shows its commit ID too. The working-copy commit carries jj's `@`, on lime, when it is listed. Hover over a commit to see its full IDs, its date and its whole description. `(inherited)` marks a path whose parent holds a conflict there too: resolve the parent, listed below it, first and the child often clears with it. A muted inherited path is untouched: the commit holds it as its parent does, so resolving the parent resolves it. Open an inherited path and a banner across the merge window names the listed commit where its conflict arises, and each conflict the parent holds too shows greyed side colours, grey marks and an `inherited` pill in place of orange (`color-inherited`); a resolution saved in the child first will likely conflict again once that commit is resolved. `--json` gives that commit as each path's `origin`, and `untouched` for a muted path. Click a path, or select it with ↑ and ↓ and press Enter, to open its conflict in the merge window, as `resolve -r` does. One merge window is open at a time. Each save lists the commits again and says what it did. With a merge window open, Preview Save shows what saving its result would do to each descendant's conflicts. Like any jj command it snapshots the working copy first; it changes nothing else. Closing the stack window, or Escape or ⌘W, ends the run: 0 when no conflicted commit is left, 1 otherwise. With nothing conflicted, `stack` opens no window and exits 0.

<img src="../images/stack.png" width="421" alt="The stack window: four conflicted commits, each with its conflicted files">

`stack --list` prints the same list and exits the same way.

`-r` takes any revset that names one commit, with your revset aliases, as `stack` does, and snapshots the working copy first. A revset that names no commit, or several, is an error.

Each save to `-r` rewrites the commit and rebases its descendants, as any jj rewrite does. The headless report lists each descendant with its conflicted paths before and after:

```sh
triad-merge resolve src/lib.rs -r xyz --headless --dry-run   # what the automatic merge would do; changes nothing
triad-merge resolve src/lib.rs -r xyz --headless
```

```
resolved src/lib.rs in xyz
  pqr: src/lib.rs -> none
```

In the window, Save and Save & Exit first work out what the save would do, changing nothing. When it changes the conflicts of any descendant, it asks first, and lists each such descendant as above: Save writes, Keep Editing writes nothing. The result stays locked through preview, confirmation and save. Keep Editing unlocks it and resumes its journal.

jj refuses a write to an immutable commit, and so does triad, with your `revset-aliases`. A save is also refused when the conflict in the commit changed after triad read it, or after triad's last save, for example by a `jj rebase` while the window was open; nothing is written, and you open it again. A save also stops when the repository changed after its preview, for example by another jj command; save again to see a fresh preview. If the working copy cannot be updated after a save into a commit, the save stands and triad asks you to fix the cause, such as a read-only folder, and then offers Update Working Copy, which does what `jj workspace update-stale` does. If you edited files while the working copy was stale, triad leaves the update to `jj workspace update-stale`, which records your edits first. From the command line, triad tells you to run `jj workspace update-stale`.

### Absorb working-copy edits into the commits that wrote the lines (jj-enabled)

Fix lines across a stack of commits in `@`, then send each hunk to the commit that last changed the lines it replaces.

```sh
triad-merge absorb                  # a window of the hunks and the commits they go into
triad-merge absorb src/ --into @-   # only these paths, only these commits
triad-merge absorb --list           # print the list instead
```

`absorb` opens a window listing each hunk, its lines and the commit it goes into or why it stays, beside `@` and the commits a hunk may go into, newest first. Click a hunk: an outline marks the commit it goes into now. Click another commit to send it there, or `@` to keep it; the next hunk is then selected. From the keys: ↑ and ↓ select a hunk, Enter moves to the commits, ↑ and ↓ pick one, Enter sends the hunk there and Escape comes back without a change. Each commit shows how many hunks go into it. To see a hunk in its file, click the diff icon at the end of its row, double-click it or press Space: the diff window opens on that hunk, with the file in `@-` on the left and in `@` on the right, both read-only. Close it to come back with your choices as they were. Apply writes the choices, closes the window and prints in the terminal how many hunks went into how many commits and how many stay in `@`. If that leaves a commit with a new conflict, the window stays open with a warning that names the commit and its files, and lists what is left: resolve the conflict with `triad-merge stack`, or click Undo to put every hunk back in `@` and choose again. Undo works until something else changes the repository or its files. `jj undo` in the terminal reverts the last absorb too. Apply refuses when the repository moved on since the list: Refresh and choose again. Closing the window, ⌘W, or Escape in the hunks exits 0. With nothing to absorb, `absorb` opens no window and exits 0.

<img src="../images/absorb.png" width="835" alt="The absorb window: a rewritten Python function and an added one, both going into the commit that wrote their file, beside @ and the commits, with the selected hunk's commit outlined">

`absorb --list` prints the list; it writes only with `--apply`:

```
at operation 6c1e0e2b
1 lib.rs left 0..1 right 0..1 -> womuzyvr 9843b8e4
2 notes.txt left 2..3 right 2..3 -> qpnysvsn 14ede62f
3 notes.txt left 9..10 right 9..11 stays: would conflict in qpnysvsn
```

The first line names the operation the listing read. Each further line is a hunk: its number, the path, the lines it replaces and the lines it holds now (from 0, end excluded), then the commit it goes into, or `stays:` and why. Steer it, then apply:

```sh
triad-merge absorb src/                      # only these paths
triad-merge absorb --into 'trunk()..@'       # only these commits (default mutable())
triad-merge absorb --keep 2                  # hunk 2 stays in @
triad-merge absorb --move 1=xyz              # hunk 1 into xyz, a mutable ancestor
triad-merge absorb --move 1='@--'            # hunk 1 into the grandparent of @
triad-merge absorb --apply                   # write, as listed
triad-merge absorb --keep 2 --apply --listed-at 6c1e0e2b   # write with choices
```

`--into` takes any revset. The `REV` of `--move` is a revset that names one commit. Both use your revset aliases. Hunk numbers hold only for the listing that printed them. `--move` and `--keep` with `--apply` need `--listed-at`, the listing's operation, and triad refuses when the repository has moved past it: an edit or a jj command since the listing. List again and choose again.

```
absorbed 1 hunks into 1 commits
  xyz: none -> none
```

After the count come the commits the hunks went into and their descendants, each with its conflicted paths before and after.

A hunk stays when it spans lines from two commits, or when it is an insertion at the seam between two commits' lines. A deletion over two commits' lines stays too, where `jj absorb` splits it and leaves both commits conflicted. A hunk also stays when a commit outside `--into` wrote its lines, and when it touches lines a later commit wrote or removed: sent into its commit, with the hunks before it that go there, it would conflict there. Here triad differs from `jj absorb`, which moves the hunk and leaves the commit conflicted. triad keeps it and says so: `stays: would conflict in CHANGE`. `--move N=CHANGE` sends it anyway, conflict and all. New files stay. Conflicted paths are listed as `skipped`. With `--apply` each target takes its hunks, the descendants rebase, and the working copy keeps the rest; an empty working copy without a description is replaced by a new one. It is one operation, `absorb in triad`, which `jj undo` reverts.

### Merge semantics

In a jj repository triad merges as jj does: jj's diff, `merge.same-change` and `merge.hunk-level` from your jj config. `--merge-semantics git` is refused there.

## 4. git

The jj-enabled features of §3 have no git form: conflicts in commits (`stack`, `resolve -r`), the operation log (`history`, `diff --op`), the evolog (`evolog`, `diff --since`, `resolve --reuse`) and `absorb`. In a git repository each says `COMMAND needs a jj repository` and exits 3. Everything else works the same in git.

### From git's own commands

`triad-merge install --git` sets `merge.tool` and `diff.tool` to triad in git's global config, with `mergetool.triad.trustExitCode`, so git reads triad's exit code:

```sh
git mergetool                       # each conflicted file, after a merge, rebase, cherry-pick or stash pop
git mergetool src/lib.rs
git difftool                        # working tree against the index, one window per file
git difftool --staged               # index against HEAD
git difftool HEAD~1 -- src/lib.rs   # working tree against a revision
git difftool main feature -- src/lib.rs   # two revisions
git difftool -y                     # without git's prompt per file
git difftool -d                     # every changed file in one list; each opens in the diff window
git difftool -d HEAD~1              # against a revision
```

Under `git mergetool`, a resolved save exits 0 and git stages the file. A save with conflicts left exits 1; git counts the file unresolved and restores its own copy, and triad offers to restore the session on the next run. Cancel exits 2.

`git difftool` passes the real working-tree file on the right, so edits there persist. The left side is a temporary copy and read-only. When neither side is the working tree, as with `--staged` or two revisions, the right side is a temporary copy too, which git deletes after the diff: it opens read-only under a banner. `git difftool -R` puts the working-tree file on the read-only left. `git difftool -d` links each working-tree file into its right directory, or copies it and copies it back with `--no-symlinks`, so edits there persist too; a file of another revision opens read-only.

In a jj repository use jj's commands: `git mergetool` there exits 3, since triad merges with jj's rules only.

### Resolve conflicts

```sh
triad-merge resolve           # the same, from git's index, without the git binary
triad-merge resolve src/lib.rs
triad-merge resolve --headless src/lib.rs
```

Each resolved save stages the current file, as `git add` does. A save with conflicts left writes markers to the file and restores the original index stages, including after a resolved save, so the next `resolve` opens what is left.

triad reads git's `merge.conflictStyle` for the markers it writes.

### Diff the working tree

```sh
triad-merge diff src/lib.rs   # against the index when the file has staged changes, else HEAD
triad-merge diff               # the changed files against HEAD, staged or not, in a list
triad-merge diff --rev main    # the changed files against main
```

The list leaves untracked files out, as `git diff` does. Each file opens against the revision; edits save to the working tree.

### Choose what to stage

```sh
triad-merge stage                  # tracked files: choose what goes into the index
triad-merge stage src new.txt      # only these paths, untracked files included
triad-merge unstage                # choose what stays in the index
triad-merge discard                # choose what stays in your files
```

They do the work of `git add -p`, `git reset -p` and `git restore -p` in the window of [Choose which changes go where](#choose-which-changes-go-where): the changed files in a list, circles to keep or drop a change or a file, and line numbers for single lines. Every change starts kept.

- `stage` puts the kept changes into the index. Your files stay as they are.
- `unstage` keeps the kept changes staged and takes the dropped ones out of the index. Your files stay as they are.
- `discard` removes the dropped changes from your files. git keeps no copy of them.

Save & Exit (⌘Q) writes the selection. Save (⌘S) writes it and leaves the window open. When a file has changed before Save, the command names it and keeps the window open. `discard` checks each replacement just before it takes effect. If it detects a new edit, the file stays as edited and any files already written keep their new contents. Close the window and run the command again to select from the current versions. After a crash, what you saved stays, but choices made after the last Save are lost.

The note over the list names each path left out and why. A file in conflict is one; run `triad-merge resolve` first. So are a submodule or other repository, a file past `max-file-size-mib`, a named pipe, socket or device and, with `core.symlinks` off, a symbolic link.

In a jj repository, use `jj split`, `jj squash -i` and `jj restore -i` with `--tool triad`.

### Diff against older revisions

`--rev` takes git's revision syntax.

```sh
triad-merge diff src/lib.rs --rev HEAD~3
triad-merge diff src/lib.rs --rev main
triad-merge diff src/lib.rs --rev v0.1.0
```

The left side is read-only and the working-tree file is on the right. To compare two revisions, use `git difftool main feature -- src/lib.rs`.

### Merge semantics

In a git repository triad merges as `git merge-file` does, byte for byte.

## 5. Files outside a repository

```sh
triad-merge                                       # the open dialog: Merge and Diff tabs
triad-merge BASE LEFT RIGHT -o OUTPUT             # the merge window
triad-merge BASE LEFT RIGHT OUTPUT                # the same, as git passes it
triad-merge diff LEFT RIGHT                       # the diff window; each side saves to its own file
triad-merge diff LEFT RIGHT --readonly-left
triad-merge diff LEFT_DIR RIGHT_DIR               # the files that differ; each opens in the diff window
triad-merge edit LEFT RIGHT OUTPUT                # choose which changes of RIGHT go into OUTPUT
triad-merge edit LEFT_DIR RIGHT_DIR OUTPUT_DIR    # the same for every file that differs; OUTPUT_DIR must exist
```

`edit` opens the window of [Choose which changes go where](#choose-which-changes-go-where). OUTPUT gets RIGHT without the changes you drop.

`fixtures/demo` holds inputs to try (`fixtures/demo/README.md`):

```sh
triad-merge fixtures/demo/{base,left,right}.txt /tmp/out.txt   # 980 lines, 20 conflicts
triad-merge diff fixtures/demo/dirs/{left,right}               # the directory list
```

Outside a repository triad merges as git does. `--merge-semantics jj` merges as jj does. The two can differ: this triple leaves one conflict as jj merges and none as git does.

```sh
cd "$(mktemp -d)"
printf 'a\nb\nc\na\nb\nc\na\nb\nc\n' > b; printf 'a\nb\n a\na\nb\n c\n' > l; printf 'a \nb\nc\na\nb\n c\n' > r
triad-merge inspect --merge-semantics jj b l r    # exit 1
triad-merge inspect --merge-semantics git b l r   # exit 0
```

## 6. Scripts and agents

Every command has a form without a window.

```sh
triad-merge --headless BASE LEFT RIGHT -o OUTPUT                   # the automatic merge, markers for conflicts
triad-merge --headless BASE LEFT RIGHT -o OUTPUT --commands FILE   # then FILE's picks and edits
triad-merge edit --headless LEFT RIGHT OUTPUT --commands FILE      # RIGHT without the changes FILE drops, as jj's diff editor; files or directories
triad-merge stage PATH --headless --commands FILE                  # git: PATH's changes into the index without those FILE drops; unstage and discard alike
triad-merge inspect --json BASE LEFT RIGHT                         # the merge's regions
triad-merge diff --inspect --json LEFT RIGHT                       # the diff's regions
triad-merge diff --inspect --unified LEFT RIGHT                    # the diff as a patch, 3 lines of context; --unified=N for N; > a file keeps each line's bytes, so git apply takes it
triad-merge diff --inspect --json LEFT_DIR RIGHT_DIR               # the files that differ between two directories
triad-merge diff --inspect --json [--rev REV]                      # the working copy's changed files
triad-merge resolve PATH -r REV --headless --commands FILE --dry-run   # jj: picks applied in a commit, reported, not written
triad-merge resolve PATH --reuse --headless --dry-run               # jj: how many earlier resolutions the evolog holds, not written
triad-merge diff --since OLD --inspect --json                      # jj: the files the change edited since version OLD
triad-merge stack --list
triad-merge stack --json
triad-merge history PATH --list
triad-merge history PATH --json
triad-merge evolog --list
triad-merge evolog --json
triad-merge absorb --list
triad-merge absorb --json
```

`--commands` takes JSON Lines, one command per line, each naming a region by its index in `inspect`'s output. `docs/json-schema.md` defines the commands and every JSON output.

Under `edit` on directories, `stage`, `unstage` and `discard`, each line names its file too. This one drops a change by picking the Parent pane's side:

```json
{"path":"src/a.rs","command":{"Pick":{"region":1,"sources":[{"Side":0}]}}}
```

A file no line names keeps its changes, so `stage --headless` without `--commands` stages every change it lists. `unstage` and `discard` then write nothing.

Everything triad prints, reports and errors alike, writes each unusual character as a JSON escape, `\u202e`, so a path or commit description cannot rewrite the terminal.

## 7. Settings

The config file is `~/.config/triad/config.triad` on macOS and Linux (under `$XDG_CONFIG_HOME` if set) and `%APPDATA%\triad\config.triad` on Windows; `TRIAD_CONFIG` names another. One `key = value` per line. Settings… (⌘,) opens it. Six keys are also flags that override the file for one run: `--diff-algorithm`, `--ignore-whitespace`, `--merge-semantics`, `--same-change`, `--hunk-level` and `--max-file-size-mib`. The diff window takes the first two; every command takes the last.

```sh
triad-merge show-config --default --docs   # every key, its default and what it does
triad-merge show-config                    # the settings in effect
```

The bold letters that start a jj change or commit ID are enough to name it: `triad-merge evolog -r xy`. They are the ones `jj log` highlights, set by jj's `revsets.short-prefixes`.

`color-change-id`, `color-commit-id` and `color-operation-id` set the backgrounds behind IDs in the windows, one colour or a pair: `color-change-id = light:#fff3b0,dark:#4d4000`.

Bind a key with `keybind = CHORD=ACTION`, for example `keybind = cmd+j=next-conflict`.

triad reads at most 256 MiB from one file, pipe or file in a repository. A larger file exits with 3 and names the limit; the output stays as it was. Raise the limit in the config file:

```
max-file-size-mib = 1024
```

or for one run:

```sh
triad-merge diff --max-file-size-mib=1024 left.log right.log
```

Inputs can be pipes, so shell process substitution works:

```sh
triad-merge diff <(jj file show -r @- src/main.rs) <(jj file show -r @ src/main.rs)
```

The windows follow the system's language. `ui-language = ja` holds them to Japanese; the others are `en`, `es`, `zh-CN`, `zh-TW`, `ko`, `de`, `fr`, `pt-BR`, `uk`, `pl`, `nl`, `sv` and `ru`. The command line stays in English.

## 8. Exit codes

| Code | Merge, `resolve` | `edit`, `stage`, `unstage`, `discard` | `diff --inspect` | `stack` | Other commands |
|---|---|---|---|---|---|
| 0 | All resolved | Written | Equal | No conflicted commit | Done |
| 1 | Conflicts left | — | Different | Conflicted commits listed or left | — |
| 2 | Cancelled | Cancelled | — | — | — |
| 3 | Error, or a jj-enabled command in git | Error, or `stage`, `unstage` or `discard` in a jj repository | Error | Error | Error |

A report or patch that stdout cannot take, on a full disk say, exits with 3 and says why on stderr. A reader that stops early, such as `triad-merge diff --inspect --unified a b | head -1`, leaves the command's own code.

## 9. Report a problem

Rerun with `TRIAD_LOG=debug`. Send the command, what you expected, `triad-merge --version`, your OS version, the day's log, and the input files if you can share them. Logs sit in `~/Library/Caches/triad/logs/` on macOS, `~/.cache/triad/logs/` on Linux and `%LOCALAPPDATA%\triad\cache\logs` on Windows. The log names files and paths and holds none of their text.
