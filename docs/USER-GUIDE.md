# triad user guide

This guide tells you how to merge, diff and resolve with triad. It shows Jujutsu (jj) first, then git, then plain files. `docs/SPEC.md` gives the exact behaviour. This guide shows the commands.

- **You use git.** Read §1, §2 and §4. You do not have to know jj.
- **You know git, and jj is new to you.** Read [jj for git users](#jj-for-git-users) before the rest of §3.
- **You use jj.** Read §1, §2 and §3.

The keys in this guide are macOS keys. On Linux and Windows, ⌘ is Ctrl and ⌥ is Alt.

## Contents

1. [Set up](#1-set-up)
2. [The windows](#2-the-windows)
3. [Jujutsu (jj)](#3-jujutsu-jj)
   - Terms: [Commits, changes and their IDs](#commits-changes-and-their-ids), [jj for git users](#jj-for-git-users)
   - Tools of jj: [From jj's own commands](#from-jjs-own-commands), [Select changes](#select-changes)
   - Conflicts: [in the working copy](#resolve-conflicts-in-the-working-copy), [of three or more parents](#resolve-a-merge-of-three-or-more-parents-jj-only), [in mutable commits](#resolve-conflicts-in-mutable-commits-jj-only), [reuse a resolution](#reuse-an-earlier-resolution-jj-only)
   - Diffs: [the working copy](#diff-the-working-copy), [older revisions](#diff-against-older-revisions), [the last change to a file](#diff-against-the-version-before-the-last-change), [the operation log](#diff-against-an-earlier-state-of-the-working-copy-jj-only), [the evolog](#compare-a-change-with-an-earlier-version-of-itself-jj-only)
   - Commits: [split](#split-into-commits), [absorb](#absorb-working-copy-edits-into-the-commits-that-wrote-the-lines-jj-only), [converge](#converge-a-divergent-change-jj-only)
4. [git](#4-git)
   - Conflicts: [resolve a merge, rebase or cherry-pick](#resolve-conflicts), [git mergetool and difftool](#from-gits-own-commands)
   - Diffs: [the working tree](#diff-the-working-tree), [older revisions](#diff-against-older-revisions-1)
   - Commits: [stage, unstage and discard](#choose-what-to-stage), [split](#split-the-working-copy-into-commits)
5. [Files outside a repository](#5-files-outside-a-repository)
6. [Scripts and agents](#6-scripts-and-agents)
7. [Settings](#7-settings)
8. [Exit codes](#8-exit-codes)
9. [Report a problem](#9-report-a-problem)

## 1. Set up

1. Install triad as the README tells you.
2. Register triad one time for each VCS:

```sh
triad-merge install --jj     # jj resolve, jj diff --tool triad, jj split --tool triad
triad-merge install --git    # git mergetool, git difftool
```

`install` writes the path of the binary that it runs from. If you move the binary, run `install` again.

triad finds the repository from the working directory. It reads and writes jj and git repositories in its own process. Thus the `triad-merge` commands in this guide operate without `jj` or `git` on the computer. A directory that contains both `.jj` and `.git` is a jj repository.

## 2. The windows

The windows are the same in jj and in git. This guide uses these terms for them:

| Term | Meaning |
|---|---|
| Side | One of the versions that a merge combines. A merge has a left side and a right side. In jj it can have more |
| Base | The version that the sides come from |
| Region | A block of lines in a merge that changed, or that did not change. A conflict is a region |
| Source | A side or the base, when you choose the text of a region |
| Pick | To choose a source for a region. The result then has its text |
| Hunk | A block of changed lines in a diff, as in `git diff` |

### The merge window

The left and right panes are side by side. Each pane shows the changes of its side from the base. The result pane is below them, and you can edit it.

triad applies a change on one side automatically. It also applies a change that is the same on both sides. If the sides change the same lines in different ways, there is a conflict, and you choose.

A conflict has the mark `!`, and stays until you resolve it. Until then, the result shows a preview of both sides. If you save, triad writes conflict markers at that location.

![The merge window: left and right inputs above, the result below, with conflict 2 of 20 selected](../images/merge.png)

To resolve a conflict, pick sources or type in the result. The first row of each region has a pick target for each source:

- `●`: picked.
- `◐`: shown as a preview in an unresolved conflict.
- `○`: not picked.

If you pick more than one source, triad writes them in the sequence of your clicks. The Left and Right buttons on the toolbar add or remove the same picks in the current region. A button shows as pushed while the region contains its pick. The More menu of the toolbar contains these items:

- Base. A tick shows while Base is picked.
- The two sides, left first or right first.
- None, which picks no source.

To keep only some lines of a side, click their line numbers in the top panes. The number of a picked line shows in bold, in the colour of its pane. Shift-click picks all lines from the line of your last click. A second click on a line removes its pick. triad adds the lines to the result in the sequence of your clicks. Thus left lines and right lines can mix. If you click a line immediately after the line above it on the same side, triad joins the two lines.

The pick target of a region replaces the picked lines with all of that side. Merge → Pick Selected Lines (⇧⌘L) picks the lines that a selection in a top pane touches. In the result pane, each block of an unresolved conflict has an orange `!` in the gutter. Click the `!` to keep only the side of that block.

| Action | Mac | Linux / Windows |
|---|---|---|
| Next / previous conflict | ⌘] / ⌘[, or ⌥⌘↓ / ⌥⌘↑ | Ctrl+] / Ctrl+[, or Ctrl+Alt+↓ / Ctrl+Alt+↑ |
| Next / previous difference | ⌘↓ / ⌘↑ | Ctrl+↓ / Ctrl+↑ |
| Go to the other end of a moved block | ⇧⌘M | Ctrl+Shift+M |
| Go to the file list and back (`edit` on directories) | ⇧⌘E | Ctrl+Shift+E |
| Add or remove left / base / right in the current region | ⌘1 / ⌘2 / ⌘3 | Ctrl+1 / Ctrl+2 / Ctrl+3 |
| Take left then right / right then left | ⌘4 / ⌘5 | Ctrl+4 / Ctrl+5 |
| Clear the pick | ⌘0 | Ctrl+0 |
| Pick the lines selected in a top pane | ⇧⌘L | Ctrl+Shift+L |
| Undo / redo (picks and edits share one history) | ⌘Z / ⇧⌘Z | Ctrl+Z / Ctrl+Shift+Z |
| Show the base pane / the line origins | ⌘B / ⌘I | Ctrl+B / Ctrl+I |
| Collapse unchanged regions | ⌘U | Ctrl+U |
| Set syntax colours / soft wrap / visible whitespace / scroll sync on or off | ⌘Y / ⌘R / ⌘E / ⌘K | Ctrl+Y / Ctrl+R / Ctrl+E / Ctrl+K |
| Find / go to line | ⌘F / ⌘L | Ctrl+F / Ctrl+L |
| Save and keep the merge open / save and exit / cancel | ⌘S / ⌘Q / ⌘W | Ctrl+S / Ctrl+Q / Ctrl+W |
| Go to the message of a failure / close it | F6 / Escape | F6 / Escape |
| Save a copy to a different file, and keep the merge open | ⇧⌘S | Ctrl+Shift+S |
| Open the settings file | ⌘, | Ctrl+, |

The toolbar can take one side for all the conflicts that are left. The ruler on the right has a mark for each change. Click a mark to go to that change.

#### Save and close

- **Save** (⌘S) saves your work, asks no questions and keeps the window open. The file keeps the unresolved conflicts as markers.
- **Save & Exit** (⌘Q) saves and closes the window.
- **Close** (⌘W) closes the window. If something changed after the last save, it asks first.

The Save and Save & Exit buttons are at the right end of the toolbar.

| You close the window | Exit code |
|---|---|
| After a save, with all conflicts resolved | 0 |
| After a save, with markers left | 1 |
| Without a save. The VCS keeps its conflict | 2 |

Under `triad-merge resolve` in a jj repository, each save is a jj operation with the name `save PATH in triad`. Thus the operation log keeps your progress. In git, a save with all conflicts resolved stages the file. If the repository cannot record a save, the status bar tells you, and the file stays written.

If a different program changes the output file while the window is open, a banner tells you immediately. The window then asks one time if you want to continue: Keep Editing or Quit. Until you answer, the merge accepts no picks and no typed text. After Keep Editing, Save & Exit replaces the file.

#### Moved and duplicated blocks

If a side moved a block to a different location, the block shows in teal at both ends in the pane of that side. Each end has a pill that gives the other end, for example `↓ L40` or `↑ B1`. `B` identifies a line of the base. If the base pane is visible, the base lines of the block have a pill for each side that moved it.

To go to the other end, click the pill. Alternatively, press ⇧⌘M in a region that contains an end. If the other end is a base line, triad shows the base pane. The result pane shows no moves. In the result pane, a moved block has the mark of its source side, as all other text has.

Both sides can add the same block at different locations, as a move or as new text. Then the merge contains the block two times and reports no conflict. The status bar counts the block, for example `1 duplicated block`. The ruler shows an outline in the conflict colour around the two copies.

To delete one copy, right-click it and select `Suggested: Drop Duplicate of Line N`. This command deletes that copy and keeps the copy on line N, in one undo step. Each copy has this command. Thus you choose the location that keeps the block.

### The diff window

The diff window has two aligned panes. You can edit the two panes, and each pane can copy text to the other side. Each side has its own undo history. If one side is a past revision, that side is read-only.

A block that is deleted at one location and inserted one time at a different location shows in teal at both ends. Each end has an `M` and a pill that gives the line of the other end, for example `R5 →`. To go to the other end, click the `M` or the pill. Alternatively, put the caret in the block and press ⇧⌘M.

![The diff window: two Python files side by side, with moved code in teal and a pill naming the line of its other end](../images/diff.png)

**Save.** ⌘S saves each edited side and keeps the window open. ⌘Q saves and exits. ⌘W closes the window, and asks first about unsaved edits.

In a jj repository, triad records a jj snapshot of each save immediately. This applies under `triad-merge diff PATH`, the `diff` list and `history`. Thus jj sees the save without one more command. If jj cannot record the snapshot, a warning in the status bar gives the reason, and the file stays saved. Click a warning in the status bar to read and copy all of its text. If jj or git runs triad as its diff tool, that command reads the files.

**Layout.** View → Unified shows the diff in one read-only pane. In each change, the deleted lines are above the inserted lines. The pane shows the line numbers of both sides. To edit side by side again, select View → Unified again. With `diff-layout = unified`, all diff windows open in the unified layout.

**Patches.** Edit → Copy as Patch copies all of the diff as a unified patch, in the format of `git diff`. Copy Difference as Patch copies only the difference at the caret.

**Conflicted files.** The diffs of triad open a conflicted file in the merge window, not in the diff window ([Diff the working copy](#diff-the-working-copy)). A tool diff, the open dialog and `absorb` show conflict markers as text, below a banner. If your working-copy file gets markers while the diff is open, click Resolve in the banner. The conflict opens in the merge window. When you finish there, the diff shows the result.

**Files that change on disk.** If a file changes on disk, the pane loads it again. If the pane has unsaved edits, it asks first. A save also asks first if the file holds a text that you have not seen. Keep Mine keeps your edits, and the next save replaces the file. The caret and the view stay on their lines. If triad cannot read the file, the pane keeps its text, and a warning in the status bar gives the reason. triad also follows file symlinks, for example the working-tree links of `git difftool -d`. If a link is replaced, triad watches the new target file.

### The directory list

If you give two directories, `diff` shows a list of the files that are different. The title bar shows the number of files. An icon shows how each file changed: added, modified, deleted or moved. A copy has the added icon. Put the pointer on the icon to see the name of the change. The list shows the file name first, then its directory.

Press Enter or click a file to open it in the diff window. An image opens in the image window. When you close that window, the list shows again. The list includes binary files, but they do not open.

A renamed or moved file shows one time in the list, with `from old.rs` at the end. This also applies if the file has edits but keeps half of its bytes. The file opens against its old file, as `jj diff` pairs renames. A new file can keep half of the bytes of a modified file. It then has `copied from a.rs` at the end, and opens against the old side of that file, as `jj diff` finds copies.

<img src="../images/dirs.png" width="520" alt="The directory list: twelve changed files, each with an icon for how it changed, two renames and a copy naming their source">

### The image window

If both files are images, `diff` shows them side by side in the image window. triad reads PNG, JPEG, GIF, WebP, BMP, TIFF and ICO files. The window is read-only. Each pane gives the format, the size in pixels and the size in bytes. An image larger than its pane shrinks to fit. A checkerboard shows the transparent pixels. An animated GIF or WebP shows its first frame. A photo shows upright, as its EXIF orientation tells.

The directory list also opens images in this window. This applies under `jj diff --tool triad`, `git difftool -d` and the `diff` list of triad. An image against a file of a different kind is binary, and does not open. To close the window, press Escape.

### Line origins

Line origins (⌘I) show the commit, the author and the jj change that wrote each line. They are available in the merge window and the diff window. [Commits, changes and their IDs](#commits-changes-and-their-ids) tells what a change is. Each change has its own colour. The line under an ID shows the block of lines that the change wrote. In a jj repository, the lines of your current change show `@` on a lime background. The heading of a pane that shows your current change has the same `@`. Put the pointer on an ID to see the change ID, the commit ID, the author, the time and the whole description. Right-click an ID to copy the change ID or the commit ID in full.

When a change is divergent, each copy shows its number after the change ID, for example `kxqvmn/0` and `kxqvmn/1`. The copies have the same colour, and their hover cards show `(divergent)`. A commit that jj hides has no number, thus it shows its commit ID. The menu copies the change ID with its number, which jj accepts as a revision. To replace the copies with one commit, use `converge`.

![Line origins in the diff window: each pane shows change IDs on coloured chips next to the line numbers. The changed lines of the working copy and its heading show @ on a lime background](../images/blame.png)

To open a window with the line origins, use `--blame`:

```sh
triad-merge diff --blame src/lib.rs          # the ID that the revision-id setting gives
triad-merge diff --blame=commit src/lib.rs   # commit IDs
triad-merge resolve --blame=change           # jj change IDs
```

`--blame` also operates with a merge, `stack`, `history` and `converge`. git always shows commit IDs. To show the line origins each time, set `show-origin-column = true`.

### Text encodings

triad reads UTF-8 and UTF-16, LE or BE, with or without a BOM. A BOM sets the encoding. A save keeps the BOM if the file has one.

Without a BOM, triad checks the first 8000 bytes for a NUL byte.

- If triad finds a NUL byte, it checks for UTF-16. The byte order with more UTF-16 line feeds in these bytes sets the encoding. These bytes must contain no UTF-16 NUL character, and the full file must decode in that byte order. If either check fails, or if the line feed counts are equal, triad treats the file as binary. Binary files do not open.
- If triad finds no NUL byte in these bytes, it reads valid UTF-8 as UTF-8. Otherwise, it reads the file as Windows-1252. This can show incorrect characters in CJK UTF-16 text without a line break in these bytes.

Windows-1252 maps each byte to a character and back. Thus Latin-1 files merge to the same bytes that git and jj give. A file in a different legacy encoding, for example Shift-JIS, shows incorrect characters. Its bytes stay the same where nobody edits them.

If the encoding of the file cannot contain a character, a save refuses that character. An example is `ł` in a Windows-1252 file. The save gives the character and its line, and writes nothing.

### Unusual characters

Some characters draw nothing, or change how the text around them draws. The two windows show each of these characters as a grey badge with its code point, for example `U+202E`. They include control characters, bidirectional controls, zero-width characters and tag characters. Spec §5 gives the full list.

A bidirectional control does not change the order of the text. Thus text that hides a Trojan Source trick shows in its true order. A space that is not an ordinary space, for example a no-break space, also shows on grey. A badge is one character. The caret moves over it in one step, and a copy copies the character. `fixtures/demo/README.md` has a merge that you can try.

### Lookalike characters

Some characters look like ASCII characters, for example the Cyrillic `а` in `is_аdmin`, the en dash and the curly quotes. Each pane, the editors included, marks such a character with an amber frame and fill.

- A lookalike letter or digit is marked when its word also holds ASCII. A word in another script, such as `проверка`, shows plain.
- A dash or a quotation mark is marked only in code, in a language that triad knows. Comments and strings in code are marked too. Markdown, HTML and plain text count as prose, so their punctuation shows plain.

Point at a mark to see the name of the character and its ASCII: `U+0430 CYRILLIC SMALL LETTER A, not ASCII a`. `mark-lookalikes = false` stops the marks, and `color-lookalike` sets their colour. `fixtures/demo/README.md` has a merge that you can try.

## 3. Jujutsu (jj)

Some headings in this section end with **(jj only)**. These features use data that git does not record: conflicts in commits, change IDs, the operation log, the evolog, and rewrites that rebase descendants.

All the other features also operate in git. [§4](#4-git) gives the git commands and the differences.

### Commits, changes and their IDs

A **commit** is a snapshot of the files, with a description, an author and its parents. A commit never changes, in jj or in git. When you edit, describe or rebase a commit, jj writes a new commit and hides the old one. This is a **rewrite**.

A **change** is what stays the same through these rewrites. It is one piece of work, and each rewrite gives it a new commit. Thus jj has two IDs:

| | Commit ID | Change ID |
|---|---|---|
| Identifies | One exact snapshot | One piece of work, through all its rewrites |
| After a rewrite | The new commit has a new ID | The ID stays the same |
| Characters | `0` to `9` and `a` to `f` | `k` to `z` |
| Example | `0123abcd` | `xyzkmnop` |
| In git | The same ID: it is the SHA hash of the git commit | git has no equivalent |

The two IDs have no character in common. Thus you can always tell a commit ID from a change ID, also when you see only one letter. jj and triad can too, so each command that accepts a revision accepts both.

For example, you change the description of a commit two times. The change ID stays, and each version has its own commit ID:

```text
Change ID   Commit ID   Description
xyzkmnop    3c4d5e6f    Add the parser and its tests    visible: the current version
xyzkmnop    1a2b3c4d    Add the parser                  hidden: an earlier version
xyzkmnop    0123abcd    wip                             hidden: an earlier version
```

Use a change ID to name your work, because it stays correct after a rewrite. Use a commit ID to name one exact version, such as an earlier one. You can shorten an ID to its first characters, if no other ID of the same type starts with them. `jj log` shows these characters in bold.

This guide also uses these terms:

| Term | Meaning |
|---|---|
| `@` | The working-copy commit: the commit that holds your current edits. `@-` is its parent |
| Working copy | The files on disk. jj records them in `@` at each jj command |
| Visible commit | A commit that `jj log -r 'all()'` shows. It is usually the current version of its change |
| Hidden commit | A commit that a rewrite replaced, or that you abandoned. jj keeps it, and its commit ID still finds it |
| Evolog | The versions of one change, visible and hidden |
| Divergent change | A change with two or more visible commits. They all have the same change ID ([Converge a divergent change](#converge-a-divergent-change-jj-only)) |
| Descendants | The commits on top of a commit. When a commit is rewritten, jj rebases its descendants onto the new one |
| Mutable, immutable | jj refuses to rewrite an immutable commit, such as a commit of the main branch that you pushed. You can rewrite a mutable commit |
| Operation | One step that changed the repository, such as a commit, a rebase or a save in triad. `jj undo` reverts the last one |
| Operation log | The list of all operations (`jj op log`) |
| Revset | An expression that selects commits, such as `@-`, `xyz` or `trunk()..@` |

An operation has an ID too. It uses the characters of a commit ID, so the two look the same. Only `--op` and `jj --at-op` accept an operation ID.

In the examples, `xyz` is a change ID, `0123abcd` is a commit ID and `f5a69619` is an operation ID.

### jj for git users

jj stores its commits in a git repository, so you can use it with the same remotes. It is different from git in four ways that this guide uses:

- **Your edits are always in a commit.** That commit is `@`. jj has no index, and no uncommitted changes: each jj command first records your files in `@`.
- **You can change old commits.** jj rebases the commits on top for you.
- **A conflict does not stop a command.** A rebase or a merge always completes, and records the conflict in the commit. You can resolve it immediately or later. There is no `--continue`.
- **You can undo each step.** `jj undo` reverts the last operation, also a rebase or a save in triad.

| In git | In jj |
|---|---|
| `HEAD` | `@-`, the parent of `@`. `@` holds the edits that git calls uncommitted |
| `git commit -m MSG` | `jj commit -m MSG`. It describes `@`, and starts an empty `@` on top |
| `git commit --amend` | `jj squash` moves the edits in `@` into its parent. `jj describe -r @-` changes the description of the parent |
| `git switch X` | `jj new X` starts new work on top of X. `jj edit X` makes X the working-copy commit, so you can change X |
| `git stash` | `jj new @-` starts new work beside `@`. Your edits stay in their commit |
| `git merge X` | `jj new @- X` |
| `git rebase main` | `jj rebase -o main` |
| `git add -p` | [Select changes](#select-changes) or [Split into commits](#split-into-commits) |
| `git commit --fixup`, then `git rebase -i --autosquash` | [`triad-merge absorb`](#absorb-working-copy-edits-into-the-commits-that-wrote-the-lines-jj-only) |
| `git reflog` | `jj op log` for the repository, `jj evolog` for one change |
| Branch | Bookmark. It does not move when you make a new commit. It moves when jj rewrites its commit |

`jj git init` in a git repository adds jj to it. triad then uses jj there, and `triad-merge stage`, `unstage` and `discard` refuse to run, because jj has no index.

### From jj's own commands

`triad-merge install --jj` sets triad as the merge editor of jj (`ui.merge-editor`). It also adds triad as the diff tool `triad`. jj then starts triad itself:

```sh
jj resolve                          # each conflicted file in @, in turn, with two sides at most
jj resolve src/lib.rs               # one file
jj resolve -r xyz src/lib.rs        # a conflict in a different commit; jj rewrites it and rebases the descendants
jj resolve --list                   # the conflicted files, without triad
jj diff --tool triad                # the files that @ changed, in a list; each opens in the diff window
jj diff --tool triad src/lib.rs
jj diff --tool triad -r xyz         # the files that change xyz edits
jj diff --tool triad --from main --to xyz src/lib.rs   # two revisions
```

**Conflicts.** Under `jj resolve`, a save with conflicts left exits with code 1. jj reads the saved markers back, and keeps the conflict that is left in the commit. Cancel (exit 2) does not change the conflict.

`jj resolve` supports two sides at most, with each merge tool. It refuses a file whose conflict has more sides, before it starts triad. For such a file, use `triad-merge resolve` ([Resolve a merge of three or more parents](#resolve-a-merge-of-three-or-more-parents-jj-only)).

**Diffs.** jj gives triad two directories that contain the changed files, and triad shows them in a list ([The directory list](#the-directory-list)). These files are temporary copies, with one exception: if a file on the right side is the working copy, triad opens the file on disk. Your edits to that file stay. All other copies open read-only below a banner, because jj deletes them after the diff. To edit a file, run `triad-merge diff PATH`.

`install --jj` writes the two settings that this must have: `diff-invocation-mode = "dir"` and `diff-do-chdir = false`.

The `triad-merge` commands in the sections below do the same work and more, without the `jj` binary.

### Select changes

`jj split`, `jj squash -i`, `jj commit -i`, `jj restore -i` and `jj diffedit` run a diff editor. After `install --jj`, use `--tool triad` to open Select changes. You then choose the changes that the command uses.

```sh
jj split --tool triad                       # the kept changes stay in this commit, the dropped changes go into a new commit
jj split --tool triad src/a.rs src/b.rs     # show only these files
jj squash -i --tool triad                   # move the kept changes into the parent
triad-merge install --jj --diff-editor      # use triad without --tool
```

Without `--diff-editor`, `install --jj` does not change `ui.diff-editor`. To use the editor of jj again, run `jj config unset --user ui.diff-editor`.

`jj split` makes two commits. To divide `@` between more commits in one pass, use [Split into commits](#split-into-commits).

![Select changes under jj split: the changed files in a list, one of them kept in part, with the parent, the change and the selected result beside it](../images/edit.png)

One window opens for all of the change. The changed files are in a list on the left. The note above the list tells you what jj does with your choice. Click the note to read all of it.

At the start, all changes are kept:

- **Drop or keep a change.** To drop a change, click the circle adjacent to it in the Parent pane (⌘1). To keep it again, click its circle in the Change pane (⌘3).
- **Drop or keep a file.** Click the circle adjacent to the file. The circle above the list does this for all files.
- **Read the circles.** A full circle is kept, an empty circle is dropped, and a half-full circle is kept in part.
- **See the result.** The Selected pane shows the file that jj gets. You can edit that pane.
- **Use the keys.** ⌘↓ and ⌘↑ go to the next and the previous change, also across files. In the list, ↑ and ↓ show a file, Space pushes the circle of the file, and Enter goes to the panes. ⇧⌘E goes back to the list.

To finish, use one of these buttons:

- **Save & Exit** (⌘Q) writes all files, and jj then continues.
- **Save** (⌘S) writes them and keeps the window open.
- **Cancel** (⌘W) stops the jj command, and the command changes nothing.

After a crash, run the command again. triad then offers your choices again.

#### Keep a part of one change

Click line numbers to choose lines. The bold numbers are the lines in the Selected pane.

- To drop an added line, click its bold number in the Change pane.
- To put a removed line back, click its number in the Parent pane.
- Shift-click gives the same state to all lines since your last click. ⇧⌘L changes the state of the selected lines.

Removed lines that you put back go above the added lines that you keep. If you want a different order, edit the Selected pane.

#### Files that are different from usual

- **Added or deleted text file.** It operates in the same way. If you drop all text of an added file, the file is not included. If you drop a deletion, the file comes back.
- **Executable bit.** If this bit changed, the toolbar has a button for that change.
- **No lines to choose.** Some files have two rows in place of the panes: Parent and Change. These are binary files, symbolic links, empty files, and files with only a change of mode or encoding. Click the row that you want, or select it with ↑ and ↓.
- **Conflict markers.** The file opens below a banner. jj reads the markers back, so keep or drop each conflict whole.
- **A directory that replaced a file.** To bring back the file, drop the files of the directory.

To try this on a disposable repository, run `cd "$(script/gen-jj-repo split-functions)"` from the triad source (`docs/test-repos.md`).

### Resolve conflicts in the working copy

```sh
triad-merge resolve                         # the first conflicted file, then the next after each save
triad-merge resolve src/lib.rs              # one file
triad-merge resolve --headless src/lib.rs   # no window: write the automatic merge, with markers for the conflicts
```

These commands open conflicts of any number of sides.

Each save is a separate jj operation, `save PATH in triad`, and `jj undo` reverts it. You can save before all conflicts are resolved. The exit code is then 1, and the commit keeps the conflicts that are left. You can make new commits on it, and come back later:

```sh
triad-merge resolve a.rs      # resolve two of three conflicts and save
jj new                        # work on top
jj edit xyz                   # back to the conflicted commit
triad-merge resolve a.rs      # finish
```

**Descendants.** Each save rebases the descendants of the commit, as each jj rewrite does. A descendant of a partly resolved commit can show more than two sides for a conflict. The reason is that jj [rebases a conflicted file](https://docs.jj-vcs.dev/latest/technical/conflicts/) as a combination of whole versions of the file. triad shows each version in a separate pane. If you resolve the conflict in the ancestor, triad also removes it from all descendants.

**Deleted files.** If one side deleted the file, the pane of that side is empty. To delete the file, pick that side for each conflict, or remove all the text of the result. triad then deletes the file when you save. If the file of a different side is also empty, triad cannot know which side you want. It refuses the conflict, and you keep or delete the file by hand.

### Resolve a merge of three or more parents (jj only)

A jj commit can have any number of parents. If three parents change the same lines, the file has a conflict with three sides.

**`jj resolve` cannot open such a conflict.** It gives a merge tool two sides and their base, never more. This limit is in jj, not in triad. It is the same with each other merge tool, and with `:builtin`, the merge editor of jj. jj 0.48 prints:

```
Caused by: The conflict at "orders.py" has 3 sides. At most 2 sides are supported.
```

The one exception in jj is `jj resolve --tool :editor`. It opens the file in your text editor, and you edit the conflict markers by hand.

**`triad-merge resolve` can.** It reads the conflict from the repository, and shows all the sides:

```sh
jj new one two three                # a merge commit with three parents
jj resolve --list                   # the conflicted files, each with its number of sides
triad-merge resolve orders.py       # one file
triad-merge resolve                 # or the first conflicted file, then the next after each save
```

The number of sides belongs to each file, not to the merge. If only two of the three parents change a file, its conflict has two sides, and `jj resolve PATH` opens it. `jj resolve` without a path stops at the first file that has more than two sides, and does not open the files after it. `triad-merge resolve` opens files of both types.

![A merge of three parents: side 1, side 2 and side 3 next to each other, each with the change ID and description of its parent, over the result. The badge shows conflict 1 of 2 with 3 of 3 sides](../images/sides.png)

To resolve the merge:

1. Go to a conflict with ⌘] (Ctrl+]). The badge in the toolbar gives the sides that the conflict keeps: `Conflict 1 of 2 · 3 of 3 sides · 2 unresolved`.
2. Click the pick target (`◐`) of the side that you want. To keep more than one side, click their targets in the sequence that you want. You can also click line numbers to pick lines, or type in the result.
3. Do the same for each conflict, then click Save & Exit (⌘Q). triad writes the result into the merge commit.

The window is different from a merge of two sides in these ways:

- **Sides.** Each side has its own pane, in the order of the parents. The title gives the change ID and the description of the parent. Sides 1 to 4 each have a colour, and the result shows the text of a side in the colour of that side. From side 5, the four colours repeat. The Left button (⌘1) picks side 1, and the Right button (⌘3) picks side 2. For the other sides, use the pick targets.
- **Sides that cancel.** triad counts the sides as jj shows them: jj removes pairs of terms that cancel. Thus one conflict in a file can keep fewer sides than the file has, such as `2 of 3 sides`. A side that jj removes from a conflict has no colour and no `!` there.
- **Strips.** The window opens at most five panes, or fewer in a narrow window. The other sides are narrow strips with their number. To open a strip, click it. To give more space to the other panes, click the button after the title of a pane. The pane becomes a strip with the number of its side, or `B` for the base. The strip keeps the `!` of each conflict of that pane. This does not change the merge.
- **Base.** ⌘B (Ctrl+B) shows the base at the far left. If the bases have different texts, each has its own pane: `Base 1`, `Base 2`. The first base always opens. Another base that does not fit is a strip.

A rebase can also make a conflict of more than two sides in a commit with one parent. The same command resolves it. For a commit other than `@`, run `triad-merge resolve PATH -r REV`, or open the file from `triad-merge stack` ([Resolve conflicts in mutable commits](#resolve-conflicts-in-mutable-commits-jj-only)).

To try this on a disposable repository, run `cd "$(script/gen-jj-repo sides)"` from the triad source, then `triad-merge resolve s.txt`.

### Resolve conflicts in mutable commits (jj only)

jj records conflicts in commits, so a rebase never stops before it is complete. After it, several commits can contain conflicts. triad resolves each conflict in its commit. You do not run `jj edit`, and `@` does not move.

```sh
triad-merge stack                             # a window with the conflicted mutable commits, newest first
triad-merge stack 'trunk()..@'                # a different revset
triad-merge stack --list                      # print the list
triad-merge resolve src/lib.rs -r xyz         # resolve one file in commit xyz
triad-merge resolve src/lib.rs -r '@-'
triad-merge resolve src/lib.rs -r 'description(wip) & mine()'
```

<img src="../images/stack.png" width="420" alt="The stack window: four conflicted commits, each with its conflicted files">

1. Start with the lowest commit in the list. A commit gives its conflicts to the commits above it.
2. Click a path to open its conflict in the merge window. Alternatively, select it with ↑ and ↓ and press Enter. Only one merge window can be open at a time.
3. Resolve the conflict and save. triad writes the result into that commit, rebases its descendants and makes the list again. It tells you what the save did.
4. Continue until the list is empty. To stop earlier, close the stack window, or press Escape or ⌘W.

The exit code is 0 if no conflicted commit is left, and 1 if conflicted commits are left. If no commit has a conflict, `stack` opens no window and exits with code 0. `stack --list` exits with the same codes.

#### Read the list

Each commit shows its change ID and summary, then its conflicted paths. If the change is divergent, the commit ID shows too, because the change ID does not tell the copies apart. `@` on lime marks the working-copy commit. To see the full IDs, the date and the full description of a commit, put the pointer on it.

`(inherited from xyz)` marks a path whose parent also has a conflict there. `xyz` is the commit where the conflict starts, also when the list does not show it. Resolve that commit first. A merge can join different conflicts of its parents. The mark is then `(inherited)`. Resolve the conflict of each parent first. Frequently, this also removes the conflict from the child. If the path is muted, the child has the same content there as its parent, so the resolution of the parent always resolves it.

You can open an inherited path. A banner then gives the commit in the list where the conflict starts. Each conflict that the parent also has shows grey side colours, grey marks and an `inherited` pill, not orange (`color-inherited`). If you resolve it in the child first, it will probably conflict again after you resolve that commit.

`--json` gives the commit where the conflict starts as the `origin` of each path, and `untouched` for a muted path.

#### See the effect of a save

A save can add or remove conflicts in the descendants. In the window, Save and Save & Exit first calculate this effect, and change nothing during this step. If the conflicts of a descendant change, triad shows them and asks first. Save writes. Keep Editing writes nothing. The result stays locked until you answer and the save is complete.

To see the effect before you save, click Preview Save while a merge window is open. It records a snapshot of the working copy, as each jj command does. It changes nothing else.

On the command line, the report shows each descendant with its conflicted paths before and after the save:

```sh
triad-merge resolve src/lib.rs -r xyz --headless --dry-run   # what the automatic merge would do; changes nothing
triad-merge resolve src/lib.rs -r xyz --headless
```

```
resolved src/lib.rs in xyz
  pqr: src/lib.rs -> none
```

`-r` accepts a revset that gives one commit, with your revset aliases. A revset that gives no commit, or more than one, is an error. `-r` first records a snapshot of the working copy.

#### When triad refuses a save

triad writes nothing in these conditions:

- **The commit is immutable.** triad uses the `revset-aliases` of your jj config to know this, as jj does.
- **The conflict in the commit changed** after triad read it, or after the last save of triad. An example is a `jj rebase` while the window was open. Open the conflict again.
- **The repository changed after the preview**, for example because of a different jj command. Save again to see a new preview.

#### When the working copy cannot update

A save into a commit can succeed when triad cannot update the files on disk, for example in a read-only folder. The save stays, and triad asks you to correct the cause. It then offers Update Working Copy, which does the same as `jj workspace update-stale`. On the command line, triad tells you to run that command.

If you edited files in the meantime, triad does not do the update. Run `jj workspace update-stale`, which first records your edits.

### Reuse an earlier resolution (jj only)

A change can return to a conflict that it had before, for example after `jj restore --from` an earlier version. The resolution that you gave then is in the evolog of the change. `--reuse` uses it.

```sh
triad-merge resolve src/lib.rs --reuse --headless             # use each earlier resolution, then save
triad-merge resolve src/lib.rs --reuse --headless --dry-run   # tell how many it would use; write nothing
triad-merge resolve src/lib.rs -r xyz --reuse --headless      # in commit xyz
```

It prints `reused 2 earlier resolutions`. Then it saves as `resolve --headless` does. A conflict without an earlier resolution stays. `--commands` runs after the reuse.

A rebase can make a conflict after you resolved it. That conflict contains your resolution as one side, so it agrees with no earlier conflict. Pick that side.

### Diff the working copy

```sh
triad-merge diff src/lib.rs        # one file against @-; edits save to the working copy
triad-merge diff                   # the changed files against @-, in a list
triad-merge diff --rev 'trunk()'   # the changed files against trunk()
```

`triad-merge diff` without a file first records a snapshot of the working copy, as the jj commands do. It then shows a list of the files that are different. Each file opens with the revision on the left and the working copy on the right. Edits save to the working copy.

If `@` is a merge, the left side is the file in the merge of the trees of the parents, as `jj diff` shows it.

**Conflicted files.** These open in the merge window, never as conflict markers. This applies to `diff PATH`, `--rev`, `--op` and the list.

- If the working-copy file contains the conflict, the merge window resolves it, as `triad-merge resolve` does.
- If only the left side contains a conflict, the merge window is read-only. Each region shows the text that the working-copy file has for it.

**Show as diff** in the banner of the merge window shows the related diff, with the markers, in the same window. **Show as merge** shows the merge again. Each view keeps its position, and the merge keeps your picks.

### Diff against older revisions

`--rev` accepts all revsets, and your revset aliases. If a revset gives more than one commit, triad reads from the merge of their trees.

```sh
triad-merge diff src/lib.rs --rev 'trunk()'
triad-merge diff src/lib.rs --rev xyz
triad-merge diff src/lib.rs --rev '@--'
```

The left side is read-only. The right side is the working-copy file, and edits save there. If the file does not exist at the revision, the left side is empty, and its title ends with "(no file)".

To compare two revisions when neither is the working copy, use `jj diff --tool triad --from abc --to xyz` ([From jj's own commands](#from-jjs-own-commands)).

### Diff against the version before the last change

`--last-change` finds the last commit that changed a file, and compares the file with its version before that commit:

```sh
triad-merge diff --last-change src/lib.rs
triad-merge diff --last-change --blame src/lib.rs   # also show the commit that wrote each line
```

The left side is the file in the parent of that commit, and is read-only. Its title is the change ID of the commit and `-`, for example `xyzkmnop-`. The right side is the working-copy file, and edits save there. Thus the diff shows the change of that commit, together with your edits in `@`.

- The search starts at the parents of `@`. An edit in `@` is never the last change.
- If the commit added the file, the left side is empty, and its title ends with "(no file)".
- If no commit changed the file, for example a new file, the command gives an error and exits with code 3.
- Commits on parallel branches can each be the last to change the file. Then the command lists them and exits with code 3. Give the parent of one of them, for example `--rev xyzkmnop-`. For a copy of a divergent change, the list and the title show the number of the copy too, as `jj log` does: `--rev xyzkmnop/0-`.

`--last-change` applies to one file, because each file has its own last change. You cannot use it with `--rev`, `--op`, `--since` or `--inspect`.

### Diff against an earlier state of the working copy (jj only)

jj records a snapshot of the working copy at each jj command, and the operation log keeps each one. Thus code that you wrote over between two commits is still available.

```sh
triad-merge history src/lib.rs                  # a window with each version of the file, newest first
triad-merge history src/lib.rs --limit 20       # the newest 20; reads no more of the log
triad-merge history src/lib.rs --list           # print the list
triad-merge diff src/lib.rs --op f5a69619       # one version against the working copy
```

<img src="../images/history.png" width="600" alt="The history window: seven versions of src/upload.py, newest first, each with its operation, local time, description and a compare icon button">

`history` lists the versions of one file. Each version is below the operation where it first occurred.

- **See what a version changed.** Click it, or select it with ↑ and ↓ and press Enter. The version before it is on the left, and this version is on the right. The two sides are read-only.
- **Get lost text back.** Click the compare button at the end of the row, or press Space. The version is on the left, and the working-copy file is on the right. Copy lines to the right and save.
- **Conflicts.** If the file has a conflict now, the compare button opens it in the merge window, as `triad-merge resolve` does. A version that contains a conflict opens in a read-only merge window ([Versions with conflicts](#versions-with-conflicts)).

Only one diff window can be open at a time. When it closes, the list loads again, and a save shows as a new version at the top. To exit with code 0, close the history window, or press Escape or ⌘W.

The windows show times as `jj log` does, in local time: `2026-11-13 15:35:02`. `--list` prints the same list, with the operation ID first and each time in its own offset:

```
15eaadca 2026-11-13T15:35:02+00:00 snapshot working copy
f5a69619 2026-11-13T15:35:02+00:00 snapshot working copy
f09f484b 2026-11-13T15:35:02+00:00 add workspace 'default' (absent)
```

`(absent)`, `(conflict)` and `(other)` mark an operation where the path had no file, a conflict, or a symlink or a directory. The history shows versions from jj snapshots. jj records one snapshot for each jj command, or more if the jj file watcher is on.

`triad-merge diff PATH --op OP` opens one comparison directly. The version at `OP` is on the left, and the working-copy file is on the right. `--op` accepts the same values as `jj --at-op`: the start of an operation ID, `@` or `@-`. Here, `@` is the current operation, not the working-copy commit.

### Compare a change with an earlier version of itself (jj only)

This answers a question such as "what did I edit in this change since the review?". jj keeps each version of a change in its evolog: a snapshot, a new description, a rebase and a squash each make one. `diff --since` compares an earlier version with the current one.

A rebase also brings in the edits of other commits. To leave them out, triad first rebases the earlier version onto the parents of the change, as `jj interdiff` does. The diff then shows only the edits to the change itself.

```sh
triad-merge evolog                           # a window with the versions of the change of @
triad-merge evolog -r '@-'                   # the change below @
triad-merge evolog -r xyz --list --limit 5   # print the newest 5 versions of change xyz
triad-merge diff --since 0123abcd            # a window with the files that the change of @ edited since
triad-merge diff src/lib.rs --since 0123abcd # one file, in the diff window
triad-merge diff --since 0123abcd -r '@-'    # the change below @ since version 0123abcd
triad-merge diff --since 0123abcd -r xyz --inspect --json
```

`-r` gives the change, and `--since` gives the earlier version. Each accepts a revset that gives one commit, with your revset aliases. A revset that gives no commit, or more than one, is an error. An earlier version is a hidden commit, and its change ID gives the current version. Thus use its commit ID for `--since`, as `evolog` shows it.

#### The evolog window

<img src="../images/evolog.png" width="520" alt="The evolog window: nine versions of a change, newest first, the top one marked @; below them the three files the change edited since the selected version">

The top half lists the versions. The top row is the current version, with the mark `@` if the change is that of the working copy, and `current` if not. Each row shows the commit ID, then the time and description of the operation that wrote the version. `(conflict)` marks a version that contains one. A version without file changes shows muted with `(no changes)` after triad does its check. An example is a version that a `jj describe` replaced.

1. Select a version with a click, or with ↑ and ↓. The lower half shows the files that the change edited since that version, or `No difference from the current version.`
2. Press Enter to move to the files.
3. Press Enter again, or click a file, to open it in the diff window. The earlier version is on the left. If a diff window is already open, triad brings it to the front.

Escape goes from the files back to the versions. To exit with code 0, close the evolog window, or press Escape or ⌘W there.

`evolog --list` prints the same list. Each line gives the commit ID of the version, then the ID, the time and the description of the operation that wrote it. Each time is in its own offset:

```
5c0e9a3b 6f1d0a27 2026-11-22T10:04:11+01:00 rebase commit
0123abcd 3a9c55e1 2026-11-22T09:58:40+01:00 snapshot working copy
```

#### The window of `diff --since`

This window lists the same files as the lower half of the evolog window. Its title is `CHANGE since SHORT`. A file opens with the earlier version, after the rebase, on the left, and the current version on the right. The two sides are read-only, because the comparison is between two commits, not between files on disk.

With `--inspect`, the command prints the list. It exits with code 0 if nothing is different, for example after only a rebase, and with code 1 if files are different.

#### Versions with conflicts

A conflicted version opens in a read-only merge window. This applies to `evolog`, `diff --since` and `history`.

- If the later version contains the conflict, the window shows it unresolved.
- If only the earlier version contains it, each region shows the resolution of the later version. If the later version also changed the lines around a region, that region keeps its mark, and the banner tells you.
- With `diff --since`, the rebase of the earlier version can itself leave a conflict. The file then opens in the merge window too.

**Show as diff** and **Show as merge** change the window between the merge and the diff of the two versions. The diff shows jj conflict markers in the `snapshot` style, with each side whole. `ui.conflict-marker-style` does not change this. ⌘W in each view goes back to the list.

### Split into commits

Divide the work in `@` between new commits, for example one commit for each task. You can send a file, a hunk or single lines to a commit. The new commits go below `@`. `@` keeps its change ID and its description, and gets the changes that you do not send.

```sh
triad-merge split                                 # open Split into commits
triad-merge split -r @-                           # split the parent of @
```

<img src="../images/split.png" width="1200" alt="Split into commits: Absorb in the title bar, a column with four files over @ and three new commits, each with its number on a chip of its colour and its description, and the panes of discounts.py with one line of a rewritten function going to commit 3 on a purple band and its other lines to commit 2 on an orange band">

A column at the left holds the files of `@`, with `@` and the new commits under them. The panes of the current file are at the right. Each change starts in `@`.

1. Click **Add commit** (+), over the commits, for each commit that you want, up to nine. Type its description.
2. Select a change in the `@` pane, then press the number of its commit. Use ⌘↓ and ⌘↑ to move between changes across files.
3. Click **Done**. triad writes all the commits in one operation.

#### Send changes to a commit

- **A change.** Select it, then press 1 to 9 to send it to a commit, or 0 to keep it in `@`. A click on its dot, gutter mark or deletion gap sends it to the next commit.
- **Lines.** Select lines of a hunk in the `@` pane, or removed lines in the `@-` pane. Then press 1 to 9, or 0 to keep them in `@`. Only those lines move, and the hunk stays current.
- **A file.** Press ⇧1 to ⇧9 to send all its changes to a commit, or ⇧0 to keep them in `@`.
- **The menus.** The context menus in the file list and the `@` pane offer the same commands for a file or a change.

The × on a commit removes it. If changes go to that commit, triad asks first, and the changes go back to `@`.

#### Read the marks

The dots and gutter marks show the colour of the commit that a change goes to. With one new commit, the marks are `●` for that commit and `○` for `@`. With more commits, the marks show a commit number or `@`. Each line in the `@` pane shows the colour of its commit. The `@-` pane shows the original lines in grey, and the mark of a line shows its commit.

The window lists skipped paths over the footer, with the reason. These stay in `@`: conflicted paths, binary files and changed files with too many lines (more than 8,388,608 by default).

#### Set where the commits go

The button next to **Add commit** sets the placement, and the footer shows the result:

- **Under @** is the default. Commit 1 goes on the parents of `@`, commit 2 goes on commit 1, and `@` goes on the last commit.
- **Parallel** puts each commit on the parents of `@`. `@` keeps only the changes that stay.

**Parallel** is possible only if `@` has no children. If `@` gets children while the button shows **Parallel**, Save and Done are off after a refresh until you click the button.

#### Write the commits

Each new commit must have a change and a description. The status line and the tooltip of **Done** name the first commit that lacks one.

- **Done**, or Enter in the files or panes, writes the commits and closes the window.
- **Save** writes the commits, lists them with their change IDs and keeps the window open. You can then assign the changes that stay in `@`.
- **Undo** is on after a Save. It puts back the commits and the files from before the last Save, and lists the changes again. It is available until something else changes the repository. git has no operation log, so in git the window has no Undo.
- **Absorb** (jj only) sends the rest of the hunks to the commits that last changed their lines. It opens the absorb window in the same window, and keeps the new commits, their descriptions and the changes that you sent to them. **Done** there writes all of it in one operation.
  - While triad lists the hunks for absorb, the changes and the descriptions do not change. If you close the window then, triad asks first.
  - If the repository changed after the last list, Split into commits stays open with your choices and shows the error. Click Refresh and choose again.
  - The commits of an earlier Save keep their rows. Until the absorb window writes, its **Undo** undoes that Save.

After the window closes, `jj undo` reverts a split.

#### Split without a window

List the changes first. Then give each change a commit, and write with `--apply`:

```sh
triad-merge split --list                          # number each change of @
triad-merge split src/ --list                     # only the changes under src/
triad-merge split -m "Validate rows" -m "Format the output" \
  --to 1=1 --to 2=1 --to 3=2 --apply --listed-at TOKEN   # changes 1 and 2 into commit 1, change 3 into commit 2
triad-merge split -m "Add the header" \
  --to 4:+12-14=1 --apply --listed-at TOKEN      # added lines 12 to 14 of hunk 4 into commit 1
```

The first line of the list gives the token for `--listed-at`. If the repository changes after the list, list the changes again. Each subsequent line gives the number and the path of a change. A hunk then gives its lines, and a whole file gives its kind: `added`, `deleted`, `mode` or `other`. A deleted text file gives one hunk, so you can send some of its lines to a commit. A binary file shows as `skipped`.

- `-m` describes a new commit. The first `-m` is commit 1.
- `--to N=K` sends change N into commit K. Changes without `--to` stay in `@`.
- `--to N:+A-B=K` sends the added lines A to B of hunk N, by their numbers in the file in `@`.
- `--to N:-A-B=K` sends removed lines, by their numbers in the parent.
- `--parallel` puts each commit on the parents of `@`. It refuses a `@` that has children.

A commit gets the removed lines that it does not take, then the added lines that it takes.

#### Split a commit other than `@`

Give `-r REV` to split a different mutable commit. The text above then applies to that commit in place of `@`, with these differences:

- The new commits go between the commit and its parents. The descendants of the commit, `@` among them, rebase onto it and keep their files.
- The window shows the change ID of the commit where it shows `@`. A change that stays has the mark `○`.
- In the report, the last line starts with `source` in place of `@`.
- triad refuses an immutable commit. `--parallel` refuses a commit that has children.

### Absorb working-copy edits into the commits that wrote the lines (jj only)

You have a stack of commits, and you find errors in some of them. Correct all the errors in `@`, then run `absorb`. It finds the commit that last changed the lines of each hunk, and moves the hunk into that commit:

```text
Before                               After

@  corrects parse() and show()       @  (empty)
○  C  Add show()                     ○  C  Add show(), corrected
○  B  Add parse()                    ○  B  Add parse(), corrected
○  A  Add the project                ○  A  Add the project
```

Use `absorb` for corrections to commits that exist. Use [Split into commits](#split-into-commits) for new work.

```sh
triad-merge absorb                  # a window with the hunks and their target commits
triad-merge absorb src/ --into @-   # only these paths, only these commits
triad-merge absorb --list           # print the list
triad-merge absorb -r @-            # absorb the hunks of @- in place of @
```

<img src="../images/absorb.png" width="1200" alt="The absorb window: a column with four files over @, three commits and a new commit with its description, and the panes of discounts.py with a rewritten function going to commit 2 on an orange band">

In the window:

1. Examine each hunk and its target commit. Use ⌘↓ and ⌘↑ to move between hunks across files.
2. If a target is wrong, press the number of a different commit, or 0 to keep the hunk in `@`.
3. Click Done. triad writes the choices in one operation, and `jj undo` reverts it.

#### The absorb window

- The column at the left holds the files of `@`, with a dot for each hunk. Under the files are `@` and the commits that a hunk can go into, newest first.
- Each commit has a colour and a number, and shows the number of hunks that go into it. The dot of a hunk has the colour of its commit. An outline shows the commit of the current hunk.
- A grey dot shows a hunk that stays in `@`. The row over the panes gives the reason ([Why a hunk stays](#why-a-hunk-stays)).
- The panes at the right show the current file. The `@-` pane shows the file of the parents in grey. The two panes are read-only.
- Binary files stay where they are. The window shows them as skipped, below the files and the commits.

`-r REV` absorbs the hunks of another commit in place of `@`, as in `split`. `--from REV` is the same option, with the name that `jj absorb` uses. The window then names that commit by its change ID wherever it shows `@`.

#### Change where a hunk goes

- **Assign a hunk.** Press 1 to 9 to send the current hunk to that commit. Press 0 to keep it in `@`. triad then goes to the next hunk. A click on a commit changes nothing.
- **Use the mouse.** Click the dot of a hunk or its gutter mark to send it to the next commit. After the last commit it goes back to `@`. Click its lines in the `@` pane to make it the current hunk.
- **Assign a file.** Press ⇧1 to ⇧9 to send all its hunks to a commit. Press ⇧0 to keep them in `@`. The context menus in the file list and `@` pane offer the same commands for a file or a hunk.
- **Assign a whole path.** A new file, a change of the executable bit or a symlink stays in `@` until you send it. It can go into a new commit, or into a commit after the last commit that changes its path. The menu shows only those commits. A digit of a different commit keeps it in `@` and tells why.
- **Assign lines.** Select lines of a hunk in the `@` pane, or removed lines in the `@-` pane. Then press the number of a new commit, or 0 to keep them in `@`. Only those lines move. The other lines stay in `@`, or keep the new commit of the hunk. The number of an existing commit sends the whole hunk.

#### Add a new commit

Some changes in `@` can be new work that belongs to no commit in the stack. Click `+` over the commits to add a new commit, and type its description in the field next to its number. A new commit takes hunks that stay, and whole paths such as new files.

The button next to `+` sets the placement, as in Split into commits. The footer shows where the new commits go.

- **Under @** puts the new commits between `@` and its parents. After a Save, they are in the list of commits that a hunk can go into.
- **Parallel** puts each new commit on the parents of `@`. After a Save, they show under the commits as rows that take no hunk.

Save and Done are off until each new commit has a hunk and a description.

To send changes to new commits first and absorb the rest, start in [Split into commits](#split-into-commits) and click **Absorb**. The absorb window then opens with your new commits, their descriptions and your choices.

#### Write the choices

- **Done** writes the choices and closes the window. In the terminal, it then prints how many hunks went into how many commits, and how many stay in `@`. Enter in the files or panes does the same. After a Save, Done with no hunk to move closes the window and writes nothing.
- **Save** writes the choices, keeps the window open and lists the hunks that are left.
- **Undo** puts the hunks of the last write back in `@`. It is off until a write keeps the window open. It then works until something else changes the repository or its files. `jj undo` in the terminal also reverts the last absorb.

If a write gives a commit a new conflict, the window stays open, also after Done. It shows a warning that gives the commit and its files, and it shows what is left. Resolve the conflict with `triad-merge stack`. Alternatively, click Undo and choose again.

If the repository changed after the list, Done refuses. Click Refresh and choose again.

To exit with code 0, close the window or press ⌘W. If there is nothing to absorb, `absorb` opens no window and exits with code 0.

#### Why a hunk stays

A hunk stays in `@` in these conditions:

- It spans lines from two commits.
- It adds lines at the boundary between the lines of two commits.
- It is a deletion across the lines of two commits. `jj absorb` splits such a deletion, and leaves the two commits conflicted.
- A commit outside `--into` wrote its lines.
- It would conflict in its commit, because a later commit wrote or removed lines that it touches. triad includes the effect of the hunks before it that go into the same commit. The reason is `stays: would conflict in CHANGE`. `jj absorb` moves such a hunk and leaves the commit conflicted. To send the hunk with its conflict, use `--move N=CHANGE`.
- It is a whole path: a new file, a change of the executable bit, or a symlink. No commit wrote lines that it replaces, so it goes only where you send it.

#### Absorb without a window

`absorb --list` prints the list, and writes nothing:

```
at listing 6c1e0e2b-3f9a0c41d27e85b6
1 lib.rs left 0..1 right 0..1 -> womuzyvr 9843b8e4
2 notes.txt left 2..3 right 2..3 -> qpnysvsn 14ede62f
3 notes.txt left 9..10 right 9..11 stays: would conflict in qpnysvsn
4 todo.md added stays: a whole path goes only where you send it
```

The first line gives the token of the list: the operation that the list read, and a digest of the source and its changes. Each subsequent line is a change, with these parts:

1. The number and the path.
2. For a hunk, the lines that it replaces (`left`) and the lines that it has now (`right`). The ranges start at 0 and do not include the end. For a whole path, its kind: `added`, `mode` for a change of the executable bit, or `other` for a symlink.
3. The target commit, `-> new K` for a new commit, or `stays:` and the reason.

The list also shows conflicted paths and binary files, as `skipped`.

Give options to change the targets. Without `--apply`, triad prints the list with these choices:

```sh
triad-merge absorb --into 'trunk()..@' --list             # only these commits (default mutable())
triad-merge absorb --keep 2                                # hunk 2 stays in @
triad-merge absorb --move 1=xyz                            # hunk 1 into xyz, a mutable ancestor
triad-merge absorb --move 1='@--'                          # hunk 1 into the grandparent of @
triad-merge absorb -m 'Add the to-do list' --to 3=1 --to 4=1   # 3 and 4 into a new commit
triad-merge absorb -m 'Fix a typo' --keep 2 --to 2:+5=1        # line 5 of hunk 2 into a new commit
```

Then write with `--apply`:

```sh
triad-merge absorb --apply                   # write, as listed
triad-merge absorb --keep 2 --apply --listed-at 6c1e0e2b-3f9a0c41d27e85b6   # write with choices
triad-merge absorb -m 'Add the to-do list' --to 4=1 --parallel --apply --listed-at 6c1e0e2b-3f9a0c41d27e85b6   # a new commit beside @
```

```
absorbed 1 hunks into 1 commits
  xyz: none -> none
```

After the count, the report shows the new commits, then the commits that got hunks, and their descendants. Each commit has its conflicted paths before and after. The write is one operation, `absorb in triad`. Each commit gets its hunks, its descendants rebase, and `@` keeps the other hunks. If it leaves the working copy empty and without a description, triad replaces it with a new one.

**The token.** Change numbers are correct only for the list that printed them. With `--apply`, the options `--move`, `--keep` and `--to` must have `--listed-at`, the token of the list. triad refuses in these conditions:

- The repository moved past the operation of the token. An edit or a jj command after the list moves it.
- The changes are different from the list, for example for other paths or another `-r`.

Make the list again, and choose again.

**Existing commits.** `--into` accepts all revsets. The `REV` of `--move` is a revset that gives one commit. The two options use your revset aliases. `--move N=REV` also sends a whole path into a commit, if no commit between that commit and `@` changes the path. Otherwise triad refuses: `change N would conflict in CHANGE, which changes its path later`. For a change of the executable bit, only a change of the bit counts. `--json` gives the commits that take each whole path as `fits`.

**New commits.** Each `-m` describes a new commit: the first `-m` is commit 1.

- `--to N=K` sends change N, a hunk or a whole path, into new commit K.
- `--to N:+A-B=K` sends only the added lines A to B of hunk N, by their numbers in the file in `@`. `--to N:-A-B=K` sends removed lines, as `split` does.
- A hunk with line choices must also have `--keep N` or `--to N=K`, which tells where its other lines go.

Commit 1 goes on the parents of `@`, each next commit on the one before, and `@` on the last. Each commit holds the changes of the commits under it and its own. `@` keeps its files. With `--parallel`, each new commit goes on the parents of `@` and holds only its own changes, and `@` keeps only the changes that stay. `--parallel` refuses a `@` that has children.

#### Differences from Split into commits

Absorb and Split into commits share the layout, the dots, the gutter marks, the keys and the menus. They are different in these ways:

| | Absorb | Split into commits |
|---|---|---|
| Targets | Mutable commits that exist, newest first, then new commits, up to nine in all | New commits, commit 1 first, up to nine |
| Start | Each hunk is in the commit that last changed its lines | Each change is in `@` |
| Items | Hunks of text files, deleted files included. New files, mode changes and symlinks are whole paths. They go into new commits, and into the commits after the last commit that changes their path | Hunks of text files, deleted files included, and whole files: added, deleted empty files, mode |
| Commit rows | Change ID and description. A click changes nothing. A new commit has its number and a description field | Its number and a description field. A click puts the caret in the field |
| Buttons | Refresh, Undo, Save, Done. Undo is off until a write keeps the window open. Placement and **Add commit** over the commits | Refresh, Absorb (jj only), Undo (jj only), Save, Done. Undo is off until a Save. Placement and **Add commit** over the commits |
| Write | Done writes and closes. Save writes and keeps the window open. Done also keeps it open when a commit gets a new conflict | Done writes and closes. Save writes and keeps the window open |
| Lines | Selected lines go into a new commit or stay in `@`. A digit of an existing commit sends the whole hunk | Selected lines go into any new commit or stay in `@` |
| Repositories | jj | jj and git. In git, the window has no placement button and `-r` exits with code 3 |

### Converge a divergent change (jj only)

A change is divergent when two or more visible commits have the same change ID. This guide calls these commits the 'copies of the change'. It occurs when one change is rewritten in two ways, for example when you edit it on two computers. Hidden commits do not count: each rewritten change has them.

`jj log` marks each copy as `(divergent)`, with a number after the change ID:

```text
xyzkmnop/0   1a2b3c4d   (divergent)
xyzkmnop/1   3c4d5e6f   (divergent)
```

The change ID alone now names two commits, so jj and triad refuse `-r xyz`. Use one of these:

| To name | Write |
|---|---|
| One copy | Its number, `xyz/0`, or its commit ID, `1a2b3c4d` |
| All the copies | `change_id(xyz)` |

`converge` replaces the copies with one commit, as `jj converge` does. If you know git, first read [Divergent changes and branches that diverge](#divergent-changes-and-branches-that-diverge).

```sh
triad-merge converge                             # a window with the divergent changes
triad-merge converge -r 'change_id(xyz)'         # only change xyz
```

<img src="../images/converge.png" width="520" alt="The converge window: two divergent changes; the open one has an outline round its values and its two copies, a red triangle with the number of its conflicts, and a button for each copy at the parents and the description; below them a conflicted file and two merged files">

The window lists the changes, with the lowest change at the bottom, and opens on that change. For each change, triad merges the files of all the copies into one new commit, the merged commit. The window is a preview: triad writes nothing until you click Done.

1. **Read the description**, and edit it if necessary. To take the value of a different copy, click the number of the copy in the row of the value.
2. **Fix each file under `Conflicted`.** Click the file, resolve it in the merge window and save. The title of each pane has the number of its copy, such as `/0`. Three or more copies show in one pane each. [Line origins](#line-origins) (⌘I) show which copy wrote each line. The file then moves to `Merged`.
3. **Examine the files under `Merged`**, if you want. Click a file to open it, with the parents on the left and the merged commit on the right. You can edit the right side. Save, then close the window.
4. **Click Done**, or press Enter on a copy.

Done writes all the changes in one operation, and the window closes. `jj undo` reverts it. The descendants of each copy rebase onto the new commit. The local bookmarks of the copies and `@` move to it.

The button is off until each conflict is fixed, and its tooltip gives the reason. The line at the bottom counts the conflicts and the descendants that rebase. To converge only one change, name it with `-r`.

#### The values of the merged commit

An outline marks the selected change. It shows the values of the merged commit over the copies. jj finds the parents, the description, the author and the files from the evolog of the change:

- If only one copy changed a value, that value goes into the merged commit.
- If the copies changed a value in different ways, the window starts with that of the newest copy. A row that shows `descriptions differ` is such a change. Click the row to read the other description.

The parents and the author show only when they are different between the copies. Other parents can change the files. To choose with the keys, select a copy with ↑ and ↓, then press P, D or A for its parents, description or author.

#### Conflicts and more than one change

- **Which changes have conflicts.** The row of each change with a conflict has a red triangle and counts its conflicts. Click the row to see its files.
- **Inherited conflicts.** A file marked `(inherited)` has its conflict from a lower change. Fix it there, and it goes from the changes above. A row that shows only `inherited conflicts` has nothing for you to fix.
- **One change on top of another.** Fix the lower one first, then continue up the list. A change to its files can change the files of the one above, and triad then drops the files that you saved there. A warning tells you.
- **Conflicts that triad cannot open**, such as those of binary files. Click the file to see the reason. Done then asks you before it writes the conflict into the commit. You can resolve it later (`triad-merge stack`).

#### Converge without a window

```sh
triad-merge converge --list                      # each divergent change, with its copies
triad-merge converge --headless --dry-run        # what the converge does; writes nothing
triad-merge converge --headless                  # write it
triad-merge converge --headless -r 'change_id(xyz)' --description-of 1a2b3c4d
```

If you must choose a value, `--headless` names its flag and shows the value of each copy:

- `--parents-of COPY` takes the parents of a copy.
- `--description-of COPY` takes the description of a copy, and `-m MESSAGE` gives a new one.
- `--author-of COPY` takes the author of a copy.

`COPY` is a commit ID, or a different revset that gives one copy. If the new commit contains a conflict, the exit code is 1. Resolve it with `triad-merge stack` or `triad-merge resolve PATH -r CHANGE`.

#### Keep one copy, or keep both

- To keep only one copy, remove the other with `jj abandon COMMIT`.
- To keep both as different changes, give one a new change ID with `jj metaedit --update-change-id COMMIT`.

`COMMIT` is the commit ID of a copy.

`converge` does not change an immutable copy. If you pushed one copy to `main`, `--list` names that copy, and there is nothing to converge. Use `jj abandon` to remove the copy that you do not want.

#### Divergent changes and branches that diverge

These two are different. Branches diverge when people add new commits, in git and in jj. A change becomes divergent when one existing change is rewritten in two ways. Only jj has divergent changes.

| | Branches that diverge | A divergent change |
|---|---|---|
| Cause | Two people add different commits to the same parent | One change is rewritten in two ways, for example by an edit, a new description or a rebase |
| Change IDs | Each commit has its own | The copies share one |
| What you want | To keep all the commits | To have one commit again |
| Solution | A merge (`jj new B C`) or a rebase | `converge` |

```text
Branches that diverge            A divergent change

A ─┬─ B  (change qrs)            zxy (hidden) ─┬─ zxy/0  (commit 1a2b)
   └─ C  (change tuv)                          └─ zxy/1  (commit 3c4d)

Lines go from parent to child    Lines go from the old version to the new versions
```

git has no change ID. If two people amend the same git commit, git shows two commits with no relation between them. In jj, the two commits have the same change ID, and the evolog records the earlier versions of each. jj can thus find the version that the copies come from, and merge the copies against it.

#### Differences from `jj converge`

`jj converge` asks its questions in the terminal, and does not open triad. It writes file conflicts into the new commit, and you resolve them later. `triad-merge converge` lets you resolve them in its window before it writes the commit.

### Merge semantics

In a jj repository, triad merges as jj does. It uses the jj diff, and `merge.same-change` and `merge.hunk-level` from your jj config. triad refuses `--merge-semantics git` there.

## 4. git

Install triad for git one time with `triad-merge install --git`. Then use these commands:

| You want to | Run |
|---|---|
| Resolve the conflicts of a merge, rebase, cherry-pick or stash | `triad-merge resolve`, or `git mergetool` |
| See and edit what you changed | `triad-merge diff` |
| Choose what goes into the next commit | `triad-merge stage` |
| Remove changes from the index, or from your files | `triad-merge unstage`, `triad-merge discard` |
| Divide your work between more commits | `triad-merge split` |
| Compare with an older revision | `triad-merge diff --rev REV`, or `git difftool` |

The `triad-merge` commands read the repository themselves, so they also operate without `install`.

Some features of §3 use data that git does not record, and exit with code 3 in a git repository. These are the features:

- Conflicts in commits: `stack`, `resolve -r`
- The operation log: `history`, `diff --op`
- The evolog: `evolog`, `diff --since`, `resolve --reuse`
- Divergent changes: `converge`
- `absorb`

The message is `COMMAND needs a jj repository`.

### Resolve conflicts

When git stops with a conflict, run `triad-merge resolve`. Then complete the operation in git:

```sh
git merge feature             # CONFLICT (content): Merge conflict in src/lib.rs
triad-merge resolve           # each conflicted file in turn
git commit                    # complete the merge
```

After a rebase, the last step is `git rebase --continue`. After a cherry-pick, it is `git cherry-pick --continue`. After `git stash pop`, there is nothing to continue. git keeps the stash when there is a conflict, so run `git stash drop` when you have the result that you want. A rebase can stop again at a later commit. Then do the same steps again.

```sh
triad-merge resolve src/lib.rs              # only this file
triad-merge resolve --headless src/lib.rs   # no window: write the automatic merge, with markers for the conflicts
```

[The merge window](#the-merge-window) tells how to pick sides and edit the result.

#### Which side is yours

The left side is always `HEAD`, which git calls "ours". In a rebase, `HEAD` is the branch that you rebase onto, so your own commit is on the right:

| Command | Left | Right |
|---|---|---|
| `git merge X` | Your branch | X |
| `git cherry-pick X`, `git stash pop` | Your branch | The commit or stash that you apply |
| `git rebase main` | `main`, with your commits that are already rebased | Your commit |
| `git revert X` | Your branch | The version before X |

A conflict in git has two sides at most. When `git merge A B` finds a conflict that it cannot merge, it stops and leaves no conflict to resolve. Merge the branches one at a time.

#### What a save does

- **All conflicts resolved.** triad writes the file and stages it, as `git add` does.
- **Conflicts left.** triad writes the file with markers, and git keeps the conflict. The next `triad-merge resolve` opens the conflicts that are left. This also applies if you save again with markers after a resolved save. triad reads `merge.conflictStyle` from git for the markers.

After a resolved save, `git checkout -m PATH` cannot bring the conflict back. If you want to change the result, edit the file and run `git add`. To start again, run `git merge --abort` or `git rebase --abort`, then do the operation again.

### From git's own commands

After `triad-merge install --git`, git starts triad itself. This sets `merge.tool` and `diff.tool` to triad in the global git config. It also sets `mergetool.triad.trustExitCode`, so git reads the exit code of triad:

```sh
git mergetool                       # each conflicted file, after a merge, rebase, cherry-pick or stash pop
git mergetool src/lib.rs
git difftool                        # working tree against the index, one window for each file
git difftool --staged               # index against HEAD
git difftool HEAD~1 -- src/lib.rs   # working tree against a revision
git difftool main feature -- src/lib.rs   # two revisions
git difftool -y                     # without the git prompt for each file
git difftool -d                     # all changed files in one list; each opens in the diff window
git difftool -d HEAD~1              # against a revision
```

Under `git mergetool`, a save with all conflicts resolved exits with code 0, and git stages the file. A save with conflicts left exits with code 1. git then counts the file as unresolved, and restores its own copy. On the next run, triad offers to restore the session. Cancel exits with code 2.

`git difftool` gives the real working-tree file on the right. Thus your edits there stay. The left side is a temporary copy, and is read-only. If neither side is the working tree, the right side is also a temporary copy. Examples are `--staged` and two revisions. git deletes this copy after the diff, so it opens read-only below a banner.

`git difftool -R` puts the working-tree file on the read-only left. `git difftool -d` links each working-tree file into its right directory. With `--no-symlinks`, it copies the file, and then copies it back. Thus your edits there also stay. A file of a different revision opens read-only.

In a jj repository, use the jj commands. `git mergetool` exits with code 3 there, because triad merges only with the rules of jj.

### Diff the working tree

```sh
triad-merge diff src/lib.rs   # against the index if the file has staged changes, else HEAD
triad-merge diff               # the changed files against HEAD, staged or not, in a list
triad-merge diff --rev main    # the changed files against main
```

As in `git diff`, the list does not include untracked files. Each file opens against the revision. Edits save to the working tree.

### Diff against older revisions

`--rev` accepts the git revision syntax.

```sh
triad-merge diff src/lib.rs --rev HEAD~3
triad-merge diff src/lib.rs --rev main
triad-merge diff src/lib.rs --rev v0.1.0
```

The left side is read-only. The working-tree file is on the right. To compare two revisions, use `git difftool main feature -- src/lib.rs`.

To compare a file with its version before the last commit that changed it, use `--last-change`:

```sh
triad-merge diff --last-change src/lib.rs
```

The search starts at `HEAD`. Thus staged and unstaged edits are never the last change, but the right side shows them. The title of the left side is the commit ID and `^`. If a merge commit made the last change, the left side is the file in its first parent. If a shallow clone does not hold the last change, the command gives an error and exits with code 3. Run `git fetch --unshallow`, then try again. The other rules are the same as in jj ([Diff against the version before the last change](#diff-against-the-version-before-the-last-change)).

### Choose what to stage

```sh
triad-merge stage                  # tracked files: choose what goes into the index
triad-merge stage src new.txt      # only these paths, with untracked files
triad-merge unstage                # choose what stays in the index
triad-merge discard                # choose what stays in your files
```

These commands do the work of `git add -p`, `git reset -p` and `git restore -p`. They use the controls of [Select changes](#select-changes). The window has a file list, circles for changes and files, and line numbers for single lines. At the start, all changes are kept.

- `stage` puts the kept changes into the index. Your files do not change.
- `unstage` keeps the kept changes in the index, and removes the dropped changes from the index. Your files do not change.
- `discard` removes the dropped changes from your files. git keeps no copy of them.

Save & Exit (⌘Q) writes the selection. Save (⌘S) writes it and keeps the window open. Both buttons are at the right end of the toolbar. If a file changed before Save, the command gives its name and keeps the window open. `discard` examines each replacement immediately before it writes it. If it finds a new edit, the file keeps that edit, and files that are already written keep their new contents. To select from the current versions, close the window and run the command again. After a crash, the saved choices stay. The choices after the last Save are lost.

The note above the list gives each path that is not included, and the reason. These paths are not included:

- A file with a conflict. Run `triad-merge resolve` first.
- A submodule or a different repository.
- A file larger than `max-file-size-mib`.
- A named pipe, a socket or a device.
- A symbolic link, if `core.symlinks` is off.

An agent can propose the selection. See [Examine what an agent proposes](#examine-what-an-agent-proposes).

In a jj repository, use `jj split`, `jj squash -i` and `jj restore -i` with `--tool triad`.

### Split the working copy into commits

`split` divides your changes against `HEAD`, staged or not, between new commits. It replaces a sequence of `git add -p` and `git commit`.

```sh
triad-merge split                                 # open Split into commits
```

1. Click **Add commit** (+) for each commit that you want, and type its message.
2. Select a change in the right pane, then press the number of its commit. 0 keeps the change out of the commits.
3. Click **Done**. The changes that you did not send stay in your files.

[Split into commits](#split-into-commits) in §3 gives all the keys and options. Where it says `@`, git has the working copy: the files on disk. The commits go on `HEAD`, not below `@`.

To undo a split, run `git reset HEAD~N`, where N is the number of new commits. Your files do not change, and all their changes show as unstaged again.

Without a window:

```sh
triad-merge split --list                          # number each change of the working copy
triad-merge split -m "Validate rows" --to 1=1 --to 2=1 --apply --listed-at SNAPSHOT
```

These rules apply in git:

- The list starts `at snapshot SNAPSHOT`. triad writes the files into the object store as a commit that no reference names, as `git stash create` does. Give that ID to `--listed-at`. If the files or `HEAD` change after the list, list the changes again.
- Commit 1 goes on `HEAD`, and each further commit goes on the commit before it. `HEAD` and its branch move to the last commit.
- The files on disk do not change. In the index, a path that a commit changes gets its file in the last commit, so the part that stays shows as unstaged. The index entries of other paths stay as they are.
- triad refuses a write that would remove a staged change that is not on disk. A staged deletion of a file that is on disk is such a change. Stage the file, or unstage the change, then list again.
- triad cannot read a sparse index. Run `git sparse-checkout reapply --no-sparse-index` first.
- git's hooks do not run. triad cannot sign a commit: it refuses when `commit.gpgsign` is on. A commit gets `user.name` and `user.email`.
- triad refuses a split during a merge, rebase or cherry-pick that has not finished, and when the index has conflicts.
- `-r` and `--parallel` are jj only. In git, they exit with code 3.

### Merge semantics

In a git repository, triad merges as `git merge-file` does, byte for byte.

## 5. Files outside a repository

```sh
triad-merge                                       # the open dialog: Merge and Diff tabs
triad-merge BASE LEFT RIGHT -o OUTPUT             # the merge window
triad-merge BASE LEFT RIGHT OUTPUT                # the same, as git gives it
triad-merge diff LEFT RIGHT                       # the diff window; each side saves to its own file
triad-merge diff LEFT RIGHT --readonly-left
triad-merge diff LEFT_DIR RIGHT_DIR               # the files that are different; each opens in the diff window
triad-merge edit LEFT RIGHT OUTPUT                # choose which changes of RIGHT go into OUTPUT
triad-merge edit LEFT_DIR RIGHT_DIR OUTPUT_DIR    # the same for each file that is different; OUTPUT_DIR must exist
```

On two files, `edit` opens the merge window, with the panes Parent, Change and Selected. On two directories, it opens [Select changes](#select-changes). OUTPUT gets RIGHT without the changes that you drop.

`fixtures/demo` contains inputs that you can try (`fixtures/demo/README.md`):

```sh
triad-merge fixtures/demo/{base,left,right}.txt /tmp/out.txt   # 980 lines, 20 conflicts
triad-merge diff fixtures/demo/dirs/{left,right}               # the directory list
```

Outside a repository, triad merges as git does. `--merge-semantics jj` merges as jj does. The two can give different results. With this triple, jj gives one conflict and git gives none:

```sh
cd "$(mktemp -d)"
printf 'a\nb\nc\na\nb\nc\na\nb\nc\n' > b; printf 'a\nb\n a\na\nb\n c\n' > l; printf 'a \nb\nc\na\nb\n c\n' > r
triad-merge inspect --merge-semantics jj b l r    # exit 1
triad-merge inspect --merge-semantics git b l r   # exit 0
```

## 6. Scripts and agents

Each command has a form without a window.

```sh
triad-merge --headless BASE LEFT RIGHT -o OUTPUT                   # the automatic merge, markers for conflicts
triad-merge --headless BASE LEFT RIGHT -o OUTPUT --commands FILE   # then the picks and edits of FILE; --listed-at TOKEN checks the inputs
triad-merge edit --headless LEFT RIGHT OUTPUT --commands FILE      # RIGHT without the changes that FILE drops, as the jj diff editor; files or directories
triad-merge stage PATH --headless --commands FILE                  # git: the changes of PATH into the index, without those that FILE drops; the same for unstage and discard; --listed-at TOKEN checks the changes
triad-merge stage PATH --inspect --json                            # git: the regions of each change and their token; the same for unstage and discard
triad-merge inspect --json BASE LEFT RIGHT -o OUTPUT               # the regions of the merge into OUTPUT; does not write OUTPUT
triad-merge resolve PATH --inspect --json                          # the regions of a conflicted file of jj or git; -r REV for a jj commit
triad-merge diff --inspect --json LEFT RIGHT                       # the regions of the diff
triad-merge diff --inspect --unified LEFT RIGHT                    # the diff as a patch, 3 lines of context; --unified=N for N; > a file keeps the bytes of each line, so git apply accepts it
triad-merge diff --inspect --json LEFT_DIR RIGHT_DIR               # the files that are different between two directories
triad-merge diff --inspect --json [--rev REV]                      # the changed files of the working copy
triad-merge resolve PATH -r REV --headless --commands FILE --dry-run   # jj: picks applied in a commit and reported, not written
triad-merge resolve PATH --reuse --headless --dry-run               # jj: how many earlier resolutions the evolog has, not written
triad-merge diff --since OLD --inspect --json                      # jj: the files that the change edited since version OLD
triad-merge stack --list
triad-merge stack --json
triad-merge history PATH --list
triad-merge history PATH --json
triad-merge evolog --list
triad-merge evolog --json
triad-merge converge --list
triad-merge converge --json
triad-merge converge --headless --json --dry-run                   # jj: the commit that replaces the copies of a divergent change, not written
triad-merge absorb --list
triad-merge absorb --json
triad-merge split --list
triad-merge split --json
triad-merge split -m MSG --to N=K --review --listed-at TOKEN # the window with these choices; Done writes them
triad-merge absorb --move N=REV --review --listed-at TOKEN    # the same for absorb
triad-merge converge --parents-of COPY --review --listed-at TOKEN  # the same for converge; Done writes them
triad-merge stage PATH --commands FILE --listed-at TOKEN      # git: the window without the changes that FILE drops; the same for unstage and discard
```

`--commands` accepts JSON Lines, with one command on each line. Each command identifies a region by its index in the output of `inspect` or `resolve --inspect`. `docs/json-schema.md` defines the commands and the JSON of `inspect` and `diff --inspect`. Spec §7.5 defines the JSON of the jj-only commands.

Under `edit` on directories, `stage`, `unstage` and `discard`, each line also gives its file. This line drops a change. It picks the side of the Parent pane:

```json
{"path":"src/a.rs","command":{"Pick":{"region":1,"sources":[{"Side":0}]}}}
```

A file that no line names keeps its changes. Thus `stage --headless` without `--commands` stages all changes that it shows. In the same conditions, `unstage` and `discard` write nothing.

triad uses JSON escapes for unusual characters in terminal output, reports and errors included. For example, it prints `\u202e` for a right-to-left override. Thus a path or a commit description cannot change the terminal or the order of its text.

### Use triad with your agent

The skill in `agent-skill/triad-merge` tells an agent when to use triad and which commands to run. `SKILL.md` has the rules and a table of the commands. It sends the agent to `split-absorb.md`, `conflicts.md`, `jj-history.md` or `git.md` for the steps of a task. These steps are for Claude Code. For a different agent, put the text of the five files in its instructions.

1. Make sure that `triad-merge` is on the `PATH` of the agent.
2. Copy all the files of the skill from a clone of triad. Use one of these directories:

```sh
SKILL=~/.claude/skills/triad-merge          # for all your projects
SKILL=PROJECT/.claude/skills/triad-merge    # or for one project
mkdir -p "$SKILL" && cp agent-skill/triad-merge/*.md "$SKILL/"
```

3. Start a new session, then ask for a result that you want to examine. `/triad-merge` starts the skill by name.

| You can ask | The agent opens |
|---|---|
| "Split my changes into commits, and let me review them first." | Split into commits, with the commits, the descriptions and the choices |
| "Absorb these fixes into the commits that they belong to, and show me." (jj) | The absorb window, with a target for each hunk |
| "Resolve the conflict in `a.txt`, and let me check it before you save." | The merge window, with the picks and edits applied |
| "Resolve this merge of three parents, and show me each file." (jj) | The merge window for each file, with one pane for each side |
| "Clear the conflicts that my rebase left." (jj) | The merge window for each conflicted commit, the lowest first |
| "Stage only the parser fix." (git) | The changes that go into the index, or the window of `stage` |
| "This change is divergent. Help me converge it." (jj) | The converge window, with a copy chosen for each value |
| "Find the version of `notes.txt` that I wrote over." (jj) | The diff window, with the version of the operation log beside the file |
| "What changed in this change since the review?" (jj) | The files that the change edited since that version |

4. Examine the proposal in the window, and change what you do not want. Then click Done, or save the merge. To refuse the proposal, close the window.
5. For a split, an absorb or a converge, the agent reads what you accepted, and can tell you what you changed. For a merge, it reads the exit code and the file.

#### Example: a split

You can run the commands of the agent yourself. The examples use `jq` to read the token. This one makes a repository with two changes in one file:

```sh
cd "$(mktemp -d)" && jj git init     # in git: git init
printf 'def total(rows):\n    return sum(rows)\n\n\ndef show(value):\n    print(value)\n' > invoice.py
jj commit -m "Add invoices"          # in git: git add . && git commit -m "Add invoices"
printf 'def total(rows):\n    if not rows:\n        raise ValueError("no rows")\n    return sum(rows)\n\n\ndef show(value):\n    print(f"{value:.2f}")\n' > invoice.py
```

The agent lists the changes, then opens the window with one commit for each:

```sh
TOKEN=$(triad-merge split --json | jq -r .listing)
triad-merge split -m "Refuse an empty invoice" -m "Show two decimals" \
  --to 1=1 --to 2=2 --note 2="Only changes the output" \
  --review --listed-at "$TOKEN" --json
```

Click Done. `jj log` or `git log` then shows the two commits.

#### Example: an absorb (jj)

Continue in the jj repository of the split. Edit a line that the first commit wrote. The agent proposes that commit as the target:

```sh
sed 's/no rows/an invoice must have rows/' invoice.py > new.py && mv new.py invoice.py
TOKEN=$(triad-merge absorb --json | jq -r .listing)
triad-merge absorb --note 1="Edits the message of that commit" --review --listed-at "$TOKEN" --json
```

#### Example: a conflict

This makes a jj conflict between two values of a timeout:

```sh
cd "$(mktemp -d)" && jj git init
echo 'timeout = 10' > a.txt && jj commit -m "Add the timeout"
echo 'timeout = 30' > a.txt && jj commit -m "Raise the timeout"
jj new 'subject("Add the timeout")'
echo 'timeout = 5' > a.txt && jj commit -m "Lower the timeout"
jj new 'subject("Raise the timeout")' 'subject("Lower the timeout")'
```

The agent reads the regions. Region 0 is the conflict, and side 0 is `timeout = 30`. The agent picks that side and opens the merge window:

```sh
TOKEN=$(triad-merge resolve a.txt --inspect --json | jq -r .listing)
PICKS=$(mktemp)
echo '{"Pick":{"region":0,"sources":[{"Side":0}]}}' > "$PICKS"
triad-merge resolve a.txt --commands "$PICKS" --listed-at "$TOKEN"
```

Save, and `a.txt` contains `timeout = 30`. Undo takes back the pick.

### Examine what an agent proposes

An agent, such as Claude Code, can propose a split, an absorb, a converge, a conflict resolution or a selection for the git index. triad opens the window with the proposal, and you change it as necessary. Only Done or a save in the window writes. The agent runs the command, and the command stops until you close the window. In Claude Code, give the command a timeout longer than your review, or run it in the background.

For a split or an absorb, the agent lists the changes, then gives its choices with `--review` in place of `--apply`:

```sh
triad-merge split --json                                   # the agent reads the changes and the token
triad-merge split -m "Validate rows" -m "Format the output" \
  --to 1=1 --to 2=2 --note 2="Only formats the output" \
  --review --listed-at TOKEN --json                        # the window opens with this proposal
triad-merge absorb --keep 3 --note 3="A new function" --review --listed-at TOKEN --json
```

- The window opens with the commits, the descriptions, the choices and the placement already made. Change them as in the window without a proposal.
- `--note N=TEXT` gives the reason for the choice of change N. The window shows it under the row over the panes while change N is current. Refresh, Save and Undo list again, and the reasons go.
- Done writes what the window shows. A close without Done writes nothing and exits 0.
- If the repository changed after the listing, or a choice or a note names a change that the listing does not have, triad exits with code 3 and opens no window.
- With `--json`, each Save and Done prints one line with the JSON of `--apply --json`, and `"event": "write"`. The line gives the placement, the full description of each new commit as `message`, and for absorb, the conflicts that the write added or removed in each rewritten commit (`rewritten`). Each Undo prints a line with `"event": "undo"`. The agent compares the lines with its proposal to find what you changed. A close without a write prints nothing.
- `split --review` operates in jj and in git. `absorb --review` must have jj.
- `--review --parallel` refuses a source with children before the window opens. The agent must propose another placement.

For a divergent change, the agent reads the copies and the token of the change. It can preview the solution, then it opens the window with its choices:

```sh
triad-merge converge --json                                # the copies, the values that need a choice, and the token (listing) of each change
triad-merge converge -r 'change_id(xyz)' --headless --dry-run --json --description-of COPY   # the solution, not written
triad-merge converge -r 'change_id(xyz)' --description-of COPY \
  --note description="Names the fix" \
  --review --listed-at TOKEN --json                        # the window opens with this proposal
```

- The ticks show the copy that the agent chose for each value. Click a different number, or type a description, as in the window without a proposal.
- `--note VALUE=TEXT` gives the reason for the choice of `parents`, `description` or `author`. The window shows each reason under its value, as `Agent’s reason: TEXT`. Refresh removes them and keeps the choices.
- The agent can leave a value without a choice. The window then asks you for it.
- Done writes what the window shows. A close without Done writes nothing and exits 1, because the change is still divergent. The window asks first only when you changed the proposal.
- If the repository changed after the list, or a choice names no copy, triad exits with code 3 and opens no window.
- With `--json`, Done prints one line with the JSON of `--headless --json`, and `"event": "write"`. `solution.conflicts` names each conflict that the solution keeps.

For a conflict, the agent reads the regions and writes merge commands to a file. `resolve PATH --inspect --json` gives the regions of a conflicted file in the repository, with one line range for each side and each base. `inspect --json BASE LEFT RIGHT -o OUTPUT` gives them for three files, and does not write OUTPUT:

```sh
triad-merge BASE LEFT RIGHT -o OUTPUT --commands FILE --listed-at TOKEN   # three files
triad-merge resolve PATH --commands FILE --listed-at TOKEN   # a conflicted file of jj or git
```

Give `--listed-at` the `listing` field of `inspect --json` or `resolve PATH --inspect --json`, with the same flags. For three files, give `inspect` the same `-o` and `--title` as the merge. Their names can give the language, which can change the regions. If the merge changed since the inspect, for example after an edit of the file or with other flags, triad exits with code 3 and opens no window. The message names the command and the flags that give the correct token. The merge window opens with the commands applied. Undo takes them back one at a time, from the last. A save writes the result that the window shows. If a line of FILE does not apply, triad exits with code 3 and opens no window.

For the git index, the agent reads the changes and writes one command for each change that it drops:

```sh
triad-merge stage src --inspect --json                       # the regions of each file, and the token
triad-merge stage src --commands FILE --listed-at TOKEN      # the window opens with those changes dropped
```

This also applies to `unstage` and `discard`. Give the two commands the same paths. If a listed file or the index changed after the list, triad exits with code 3 and opens no window. Keep or drop changes as in the window without a proposal, then click Save & Exit. To refuse the proposal, close the window.

## 7. Settings

The config file is `~/.config/triad/config.triad` on macOS and Linux. If `$XDG_CONFIG_HOME` is set, the file is below it. On Windows, the file is `%APPDATA%\triad\config.triad`. `TRIAD_CONFIG` gives a different file. Each line has one `key = value`. Settings… (⌘,) opens the file.

[`SETTINGS.md`](SETTINGS.md) gives each key, with an example, its default and what it does.

Six keys are also flags. A flag overrides the file for one run: `--diff-algorithm`, `--ignore-whitespace`, `--merge-semantics`, `--same-change`, `--hunk-level` and `--max-file-size-mib`. The diff window accepts the first two flags. All commands accept the last flag. `--blame` shows the line origins for one run ([Line origins](#line-origins)).

```sh
triad-merge show-config --default --docs   # each key, its default and what it does
triad-merge show-config                    # the settings that apply now
```

The bold letters at the start of a jj change ID or commit ID are sufficient to identify it: `triad-merge evolog -r xy`. These are the letters that `jj log` highlights. The jj setting `revsets.short-prefixes` sets them.

`color-change-id`, `color-commit-id` and `color-operation-id` set the background colours of IDs in the windows. Each setting accepts one colour or a pair: `color-change-id = light:#fff3b0,dark:#4d4000`.

To bind a key, use `keybind = CHORD=ACTION`, for example `keybind = cmd+j=next-conflict`.

triad reads a maximum of 256 MiB from one file, pipe or repository file. If a file is larger, triad exits with code 3 and gives the limit. The output does not change. To increase the limit, set it in the config file:

```
max-file-size-mib = 1024
```

Alternatively, set it for one run:

```sh
triad-merge diff --max-file-size-mib=1024 left.log right.log
```

Inputs can be pipes. Thus you can use shell process substitution:

```sh
triad-merge diff <(jj file show -r @- src/main.rs) <(jj file show -r @ src/main.rs)
```

The windows use the language of the system. `ui-language = ja` sets them to Japanese. The other values are `en`, `es`, `zh-CN`, `zh-TW`, `ko`, `de`, `fr`, `pt-BR`, `uk`, `pl`, `nl`, `sv` and `ru`. The command line always uses English.

## 8. Exit codes

| Code | Merge, `resolve` | `edit`, `stage`, `unstage`, `discard` | `diff --inspect` | `inspect` | `stack` | `converge` | Other commands |
|---|---|---|---|---|---|---|---|
| 0 | All resolved | Written | Equal | No conflict | No conflicted commit | No divergent change, or written without a conflict | Done |
| 1 | Conflicts left | — | Different | Conflicts | Conflicted commits listed or left | Divergent changes listed or left, or written with a conflict | — |
| 2 | Cancelled | Cancelled | — | — | — | — | — |
| 3 | Error, or a jj-only command in git | Error, or `stage`, `unstage` or `discard` in a jj repository | Error | Error | Error | Error, or in git | Error |

If stdout cannot accept a report or a patch, for example on a full disk, the command exits with code 3. It writes the reason to stderr. A reader can stop early, for example `triad-merge diff --inspect --unified a b | head -1`. The command then keeps its own exit code.

## 9. Report a problem

1. Run the command again with `TRIAD_LOG=debug`.
2. Send these items:
   - The command.
   - What you expected.
   - The output of `triad-merge --version`.
   - The version of your OS.
   - The log of that day.
   - The input files, if you can share them.

The logs are in `~/Library/Caches/triad/logs/` on macOS, `~/.cache/triad/logs/` on Linux and `%LOCALAPPDATA%\triad\cache\logs` on Windows. The log contains file names and paths, but no text from the files.
