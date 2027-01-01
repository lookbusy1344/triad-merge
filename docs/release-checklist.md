# Release checklist

These are checks to do by hand for a release, and for a change that affects the behaviour below. Select the checks that cover the change. If a run changes a measured figure, replace the figure in the DESIGN.md section that the check names.

## Window and language checks

Use the scenario repositories in `test-repos.md`. Check the directory, stack, history, absorb, evolog and converge windows for layout, keys, focus and the accessibility tree.

On macOS, open a tool window in these conditions:

- `theme = light` with the system in dark
- `theme = dark` with the system in light
- `theme = system` with the system in each appearance

The title bar and the content must agree with the setting. The test platform of GPUI has no title bar, so no test covers it.

Run `script/test-scales`. It opens each window at base sizes from 6 to 24 points. Then set `font-size = 6` and `font-size = 24`, and look at the merge, diff and split windows at each size: the tests measure the elements, and not the icons and the text in them.

Check whitespace symbols and unusual characters in chrome and editor panes, masked bidirectional controls included (`DESIGN.md` §A6.8, §A6.10). Let native speakers review translations, and macOS dialogs and menus in languages other than English. Check the CJK font fallback on Linux and Windows (§E3.6).

The owner postponed the spoken VoiceOver checks and the work that follows from them (`PLAN.md` part J).

## Platform checks

CI and software-rendered VMs cover only part of these (`DESIGN.md` §E7).

| Platform | Check |
|---|---|
| Linux | X11 desktop interaction, accessibility tree, config path, file watcher, tool integration and the checks below. Measure spec §9 on GPU reference hardware. |
| Windows x64 and ARM64 | Icon resources in both binaries, IME, file watcher and the checks below. On ARM64, check the render and the tool integration on hardware. Measure spec §9 on reference hardware. |

Record each problem that you find as a bug, with a test that makes it occur.

## Performance on the reference machine (DESIGN.md §A6.7, spec §9)

1. Connect the computer to power. Close other apps.
2. From the repository root, run `script/measure-app 60`. Use the refresh rate of the display in place of 60 if it is different.
3. Keep each window in front until it closes. Do not touch the mouse or keyboard. macOS makes a background app slower. This shows as frame intervals of 41.7 ms and slower keystrokes.
4. The script prints a table. It exits 0 when all targets are met. If a mode fails, run it again alone to remove interference:
   `TRIAD_MEASURE=<mode> target/release/triad-merge target/measure/<lines>/{base,left,right}.txt target/measure/<lines>/out.txt`
5. The full reports are in `target/measure/measure-app.log`. Replace the table in DESIGN.md §A6.7, the measured columns in spec §9 and the table in README § Performance.
6. Run `script/compare-vscode` in the same conditions. Replace the table in README § Performance › Against VS Code with its figures and the VS Code version.

| Check | 100k lines | 1M lines |
|---|---|---|
| Load and merge | < 100 ms | < 1 s |
| First frame | < 300 ms | < 1.5 s |
| Scroll frame p95 | < 1.5 refresh periods | same |
| Pick, max | < 16 ms | < 16 ms |
| Keystroke, max | < 8 ms | < 8 ms |
| Peak RSS | < 300 MB | < 2 GB |

## Accessibility (DESIGN.md §A6.6, spec §6.5)

### Accessibility tree

`script/ax-tree.swift` presses the elements that its command line names. Then it prints the tree that VoiceOver reads. The terminal must have Accessibility permission.

```sh
target/release/triad-merge fixtures/demo/{base,left,right}.txt /tmp/out.txt & pid=$!
swift script/ax-tree.swift $pid "Next conflict" "Toggle left in the current region"
kill $pid
```

Check each window:

- Merge window:
  - a `Merge tools` toolbar of named buttons
  - an `Input lines` table. The name of each cell has its pane, line number and text.
  - pick targets as `AXCheckBox/AXToggle` with the name "<pane> in region n of m". On an unresolved conflict, the name ends with ", unresolved" and the value is 0. After the press above, the value is 1.
  - a `Result` text area
  - the status bar as `AXGroup/AXApplicationStatus`. After the press, it shows one unresolved conflict less.
- Diff window (`triad-merge diff A B`): `Left: A` and `Right: B` text areas, named copy buttons, the status bar.
- Diff window on temporary copies (`jj diff --tool -r @-`): the banner as `AXGroup/AXApplicationAlert`.
- Open dialog (`triad-merge` with no arguments): four named text fields, four `Choose the … file` buttons, `Merge`. Press `Merge` with the fields empty. `Choose a file for Base.` shows as `AXGroup/AXApplicationAlert`.

### VoiceOver

Start VoiceOver (Command-F5) and open the demo merge.

1. Move through the window with VO-Right. VoiceOver must get to each control and speak its name.
2. Interact with the input table (VO-Shift-Down). A cell speaks its pane, line number and text.
3. On an unresolved conflict, move to a pick toggle. VoiceOver speaks its name with "unresolved", and not as selected.
4. Press VO-Space. VoiceOver speaks the toggle as selected. The result and the status bar change.
5. Move to the `Result` text area, interact, and read a line with VO-L. The text is the merge result.
6. In the open dialog, press `Merge` with an empty field. VoiceOver speaks the error.

`docs/gpui-kit-issues.md` records the known gaps:

- VoiceOver does not announce status changes.
- Region bands and gutter marks are not exposed.
- Only the rows on the screen are in the table.

## Merge and diff tool integration (DESIGN.md §A7.3, spec §7.1)

`tests/tool_integration.rs` covers the command lines, and how jj reads the output. These steps cover the parts that must have the window. Run them one time for git and one time for jj. Use a scratch repository and a scratch config, so that your own config does not change. A failed row becomes a bug with a test that makes it occur. PLAN.md §1 tells which rows you must run again.

### Setup

Install the local build (DESIGN.md §A7.4), with `triad-merge` on `PATH` as README § Install tells. Set both VCSs to use scratch configs:

```sh
script/macos-app && rm -rf /Applications/triad.app && cp -R target/release/triad.app /Applications/
export T=$(mktemp -d)
export GIT_CONFIG_GLOBAL=$T/gitconfig JJ_CONFIG=$T/jj.toml
git config --global user.name triad; git config --global user.email triad@example.com
jj config set --user user.name triad; jj config set --user user.email triad@example.com
```

A conflict in `a.txt`, for git:

```sh
git init -q $T/git && cd $T/git
printf '1\n2\n3\n' > a.txt && git add a.txt && git commit -qm base
git checkout -qb side && printf '1\nside\n3\n' > a.txt && git commit -qam side
git checkout -q - && printf '1\nmain\n3\n' > a.txt && git commit -qam main
git merge side   # reports a conflict in a.txt
```

The same conflict, for jj:

```sh
jj --quiet git init $T/jj && cd $T/jj   # colocated, jj's default
printf '1\n2\n3\n' > a.txt && jj commit -m base
printf '1\nside\n3\n' > a.txt && jj commit -m side
jj new 'description(substring:base)' && printf '1\nmain\n3\n' > a.txt && jj commit -m main
# main first, so it is the left side, as git's LOCAL is.
jj new 'description(substring:main)' 'description(substring:side)'   # @ has a conflict in a.txt
```

Between steps 3, 4 and 5, make the conflict again: `git merge --abort && git merge side`, or `jj undo` after a resolve that changed the file.

### Steps

Steps 14 to 16 each start in a new `split` scenario. `test-repos.md` lists its files. From the triad checkout, run `cd "$(script/gen-jj-repo split)"`.

The steps are the same for both. `TOOL` is `git mergetool a.txt` or `jj resolve a.txt`. `DIFF` is `git difftool -- a.txt` or `jj diff --tool triad a.txt`.

| # | Step | git | jj |
|---|---|---|---|
| 1 | `triad-merge install --git` / `--jj`, then again | Prints `installed in $T/gitconfig`, then `already installed in …` | Same, with `$T/jj.toml` |
| 2 | Open the config | `merge.tool`, `[mergetool "triad"]`, `diff.tool`, `[difftool "triad"]` as spec §7.1, with the installed binary's absolute path (`/Applications/triad.app/Contents/MacOS/triad-merge`) | `ui.merge-editor` and `[merge-tools.triad]` as spec §7.1 |
| 3 | `TOOL`. Change nothing. Cancel (⌘W) | The window shows left and right, and base after ⌘B (hidden by default, spec §5). The titles are the temporary file names of git. git reports that the merge failed. `a.txt` still has the markers of git | The titles are the file names of jj. The window title is `a.txt`. jj reports that the tool failed. `jj resolve --list` still lists `a.txt` |
| 4 | `TOOL`. Press ⌘Q for Save & Exit with the conflict unresolved. Confirm | git reports that the merge failed. It restores `a.txt` from its backup, with the markers of git: `git mergetool` discards the output of a tool on a nonzero exit (spec §6.2). `git status` shows the file as unmerged. When you run `TOOL` again, it offers to restore the session | `jj resolve --list` still lists `a.txt`. `jj file show -r @ a.txt` shows the markers of jj for the same conflict |
| 5 | `TOOL`. Pick left (⌘1), which acts on the conflict where the window opens. Save & Exit | `a.txt` is `1 main 3`, and staged. `git status` shows no unmerged path | `jj resolve --list` is empty. `jj file show -r @ a.txt` is `1 main 3` |
| 6 | Change `a.txt` in an editor. `DIFF`. Under jj, open `a.txt` from the list. Edit the right pane. Save (⌘S). Close | Left is the temporary copy of git of the staged file. Right is `a.txt` itself, no banner shows, and the edit stays in the working tree. `git difftool HEAD~1 HEAD -- a.txt` opens both sides read-only, under the banner that names `git difftool` | Left is the read-only copy of `@-` from jj. Right is `a.txt` itself, no banner shows, and the edit stays in the working copy. With `-r @-`, both sides are read-only and the banner names `jj diff --tool` |
| 7 | Edit `a.txt`, then run `triad-merge diff a.txt` | The title of left is the branch (`main`), or `index` when the file is staged | The title of left is `@-`. Its revision chip shows the change ID of `@-`, not the detached `HEAD` of git. The hover card of the chip shows the description |
| 8 | Step 7 in an internal jj repo (`jj --quiet git init --no-colocate`) | — | Same as jj: the chip shows the change ID |
| 9 | Run 3–5 with a path that has a space (`my file.txt`) | Same results | Same results |
| 10 | `TOOL`. Pick left (⌘1). Close the window with its close button | The prompt asks "Save your changes?", with Save & Exit as the default. Enter writes `1 main 3` and stages it, as in step 5 | Same: `jj resolve --list` is empty |
| 11 | Change `a.txt` and add `b.txt` (git: `git add b.txt`). `git difftool -d HEAD` / `jj diff --tool triad`. Open each file. Edit `a.txt` on the right. Save. Close the diff window. Close the list | The list shows `a.txt modified` and `b.txt added`. `b.txt` opens against an empty read-only left with the title `b.txt (no file)`. The edit to `a.txt` stays in the working tree. The list refreshes after each diff window closes. git exits when the list closes | Same, and the edit stays in the working copy |
| 12 | Change `a.txt`, add `b.txt` (git: `git add b.txt`) and delete `c.txt`. `triad-merge diff`. Open each file. Copy a change into the right pane of `a.txt`. Save. Close the diff window | The list shows `a.txt modified`, `b.txt added` and `c.txt deleted`. `a.txt` opens with `HEAD` on the left, read-only. `b.txt` opens against an empty left with the title `HEAD (no file)`. `c.txt` opens against an empty read-only right with the title `c.txt (no file)`. When the saved `a.txt` is the same as `HEAD`, it is removed from the list | Same, against `@-`, with no `jj` command first: the list includes `b.txt` without `jj status` |
| 13 | Move `d.txt` to `sub/d.txt` and change one of its four lines (git: `git mv d.txt sub/d.txt` first). `triad-merge diff`. Open the file | The list shows `sub/d.txt renamed from d.txt`, as `git diff -M --stat` names it. It opens with `d.txt` at `HEAD` on the left and `sub/d.txt` on the right | Same, against `@-`, as `jj diff --summary` names it: `R {d.txt => sub/d.txt}` |
| 14 | `jj split --config 'merge-tools.triad.edit-invocation-mode="file-by-file"' --tool triad -m first a.txt e.txt`. Drop the first change of `a.txt` with ⌘1. Save & Exit both windows. Undo, run the command again, and Cancel the first window | — | The headings of the results in the windows are `a.txt` and `e.txt`. After the drop, the status bar shows `1 of 2 changes kept`. `jj diff -r @-` holds the kept changes, and `jj diff` holds the dropped change. After the Cancel, `jj log` shows no new commit |
| 15 | `jj split --config 'merge-tools.triad.edit-invocation-mode="file-by-file"' --tool triad -m first`. Drop `image.bin` with ↑ and Enter. Drop the executable bit of `run.sh` with its toolbar button. Keep the rest | — | `jj diff -r @- --git` holds `new.txt`, the deletion of `c.txt`, the edits of `a.txt` and `e.txt`, and the edit of `run.sh` with mode 100644. `jj diff --git` holds `image.bin` and the mode change of `run.sh` |
| 16 | In one window: `jj split --tool triad -m first`. Step through the changes with ⌘↓. Drop `c.txt` with its mark. Open `image.bin` and choose Parent. Drop one line of `a.txt`. Save & Exit. Undo, and run the command again. Drop a file, kill triad, and run the command a third time. Restore. Close the window | — | The note above the list names the commit. ⌘↓ goes from file to file. The first commit holds what the marks showed, and the second commit holds the rest. The third run offers the choices again. The close asks a question. Discard stops `jj split`, which changes nothing |
| 17 | Change two lines of `a.txt` that are apart, and delete `c.txt`. `triad-merge stage`. Drop the first change of `a.txt` and all of `c.txt`. Save & Exit. Then `triad-merge unstage`, drop what is staged, Save & Exit. Then `triad-merge discard`, drop `c.txt`, Save & Exit | `git diff --cached` shows only the second change, then nothing. `c.txt` is on disk again, and `a.txt` keeps both changes | Each command exits with 3 and names the jj command |
