# Changelog

What changed for users in each release, newest first. [docs/release.md](docs/release.md) says how to write a section.

## 0.9.0 — 2026-12-26

- A merge with more than two sides gives each side its own colour. The settings `color-side-3` and `color-side-4` change two of them. The window opens at most five panes, and the other sides are narrow strips. A button collapses a pane to a strip, and a click opens it again.
- Base Pane operates in a merge of any width. Bases with different texts each have a pane at the left of the sides.
- The titles of the panes in a jj merge show the change IDs on chips. The panes of a `converge` conflict have the numbers that jj gives the copies.
- An agent can propose the changes for `stage`, `unstage` and `discard`. `--inspect` prints the regions and a token, and `--commands` with `--listed-at` opens the window with the proposal.
- `converge` opens on the lowest change. It counts a conflict only in the change where you fix it, and shows it as inherited in the changes above.
- Each tool window has its title, count and buttons in one title bar. All windows share one look for headings, cards and conflict frames.
- Split and absorb show each commit on one line, with its number and its count of hunks on chips.
- A text can have one line for each 32 bytes of `max-file-size-mib`, which is 8,388,608 lines at the default. A file with more lines stops the run with exit code 3. Split and absorb skip such a file, and give the reason.

Fixes:

- A resolution that takes the deleted side of a conflict deletes the file. Before, it wrote an empty file.
- A save in the diff window asks before it replaces a change that another program made on disk.
- The journal of a crashed session stays until you answer the offer to restore it.
- `stage`, `unstage`, `split` and `resolve` keep an edit in the status of git when the edit is in the same second as `git add`.
- `split` in git refuses a `HEAD` that moved, and reports a `HEAD` that it cannot put back.
- `diff --last-change` gives a clear error in a shallow clone, and names each copy of a divergent change.
- With `diff-algorithm = myers` or `myers-minimal`, conflicts are where `git merge-file` puts them.
- After a Refresh, `converge` keeps the change and the description that you chose.
- The stack window mutes an inherited conflict when another file has a conflict too.
- The description fields of converge, split and absorb mark unusual characters.

## 0.8.0 — 2026-12-23

- `converge` merges the copies of a divergent jj change. The window shows each change with its copies, a choice for each value and its conflicts. Done writes all the changes in one operation. `--list`, `--json` and `--headless` do the same without a window.
- An agent can propose a split, an absorb, a converge or the picks of a merge. triad opens the window with the proposal, and only your Done or save writes it.
- `resolve PATH --inspect` prints the regions of a conflict and a token. `--commands` in the window must have the token in `--listed-at`.
- Characters that look like ASCII, such as the Cyrillic `а`, get a mark in the merge and diff windows. `mark-lookalikes = false` stops the marks.
- `diff --last-change PATH` compares a file with its version before the last commit that changed it.
- `--blame` shows the line origins for one run. The origin column gives each change its own colour, shows IDs on chips and shows the lines of the current change as `@`.
- The split window can absorb its choices. Split divides the lines of a deleted text file. `absorb` takes `-r` as a second name of `--from`.
- Syntax colours and long lines cost less time: each editor colours its text off the UI thread.
- After a resize, soft wrap no longer stops the window: the lines off screen wrap over the next frames.
- On Linux and Windows, Shift+Delete cuts, Ctrl+Insert copies and Shift+Insert pastes in the editors.
- Built on gpui-kit 1.1.0 and GPUI 0.3.0.

Fixes:

- triad refuses a write to a jj repository when another program writes an operation first.
- A list that is longer than its space keeps the height of its rows and shows a scrollbar.
- The syntax check of the result editor continues when the user types.
- Long messages are shorter in all languages.

## 0.7.0 — 2026-12-17

- `split` opens Split into commits: send whole files, hunks or single lines of `@`, or of another commit with `-r`, into new commits. `--list`, `--json` and `--apply` do the same without a window. In git, `split` splits the working tree into commits on `HEAD` and keeps the index.
- `absorb` sends changes into new commits as well as into existing ones, down to single lines of a hunk, and a whole path into an existing commit when no later commit changes it. `--from REV` absorbs the hunks of another commit in place of `@`. The window tells why a whole path stays in `@`.
- Split and absorb share one layout: files over commits, Save and Undo, routing marks left of the line numbers, a ruler coloured by commit, and a count for each commit when a file's dots do not fit. A close or Refresh asks before it loses choices. Binary files stay in place and show as skipped.
- The merge window has Save and Save & Exit buttons.
- Two versions of an image show side by side.
- A conflict in a diff opens as a merge. A conflict at a revision shows as a read-only merge with the resolutions of a later version.
- An ID chip copies the full change, commit or operation ID.
- The macOS app icon has dark and tinted appearances.
- Built on gpui-kit 1.0.0 and GPUI 0.3.0.

Fixes:

- A stored conflict against another stored version shows `snapshot` markers.
- A side that is OUTPUT keeps the text as read across saves.
- The evolog window lists a version's files against the version listed on top.
- A git submodule checked out at another commit lists as skipped.
- A git split keeps staged changes and index flags, keeps `HEAD` and the index when it cannot write the index, and refuses a sparse index or a staged deletion.
- A jump scrolls its region only as far as it must to show it.
- A diff window opened unified takes focus in its unified pane.
- Better translations and plural forms of status counts.

## 0.6.0 — 2026-12-12

- `triad-merge edit` is a diff editor: jj's `split`, `squash -i`, `commit -i`, `restore -i` and `diffedit` choose changes in the merge window, down to single lines, across every file of a change in one window. `install --jj --diff-editor` makes triad jj's default.
- `stage`, `unstage` and `discard` choose what git stages, unstages and discards, down to single lines, in a window or headless.
- The history window opens a version on what it changed; its compare button, or Space, opens it against the working-copy file.
- Refresh in the tool windows, absorb's per-hunk Diff and history's compare button are icons, with their names in tooltips.
- The evolog window lists the selected version's files below the versions, marks the current version with `@`, and mutes versions with no changes.
- The absorb window opens a hunk in the diff window, lists `@` first and marks where the selected hunk goes. Apply closes the window, or warns and offers Undo when it leaves a new conflict or a stale working copy.
- The diff window shows a banner over conflict markers. Over a working-copy file, its Resolve button opens the conflict in the merge window.
- `diff PATH` and the `diff` listing show a jj file conflicted at the revision with jj's markers, as `jj diff` does.
- Change, commit and operation IDs sit on coloured chips at 8 characters, with the prefix that names a jj commit in bold, as in `jj log`. `color-change-id`, `color-commit-id` and `color-operation-id` set the colours.
- Windows show times as `jj log` does.
- The current region and the diff window's current difference carry an edge bar in every pane, filler rows included.
- Text at the left edge stays put during a vertical trackpad scroll.

Fixes:

- When `@` is a merge, its parents' conflicts read in the merge's parent order, so an unchanged conflicted file shows no difference.
- The `theme` setting holds in every window, title bars and prompts included; `theme = system` follows the system's appearance.
- A secondary jj workspace finds its repository for `--when.repositories` scopes.
- A merge whose conflict markers would pass `max-file-size-mib` is refused; a restored journal is checked the same way and kept for a run with a higher limit.
- jj's git-backed reads check a blob's size before loading it, and refuse an object that is not a blob.
- A save that git's index moved on from writes the file, leaves the index alone and says so.
- Patch headers quote file names as git does.
- A link whose target gained a trailing slash lists as changed in a directory diff.
- An output whose directory does not exist is refused.
- Kotlin highlights control flow and imports as keywords.
- Banner text is readable on its fill in both themes.
- Messages and help call the working-copy commit `@`.
- Shorter menu, button and status-bar labels in nine translations.

## 0.5.0 — 2026-12-06

- Built on jj-lib 0.48.0: triad reads and writes repositories as jj 0.48 does.
- Every package ships the licence and the third-party notices.
- After a save into a jj commit leaves the working copy stale, triad offers to update it; the merge stays locked until the update ends.
- A diff pane that cannot reload its file keeps its text and edits and shows a banner naming the file and the reason.
- The two-way diff runs git's histogram diff with its indent heuristic: unified patches match git's hunks.
- An input search stops once a later one replaces it, and a long query scans each byte at most twice.

Fixes:

- Temporary copies from `jj diff --tool` and `git difftool` open read-only under a banner; edits to them were lost.
- A save into a jj commit is bound to the preview the user confirmed, and holds jj's git lock from snapshot to checkout.
- A save with markers after a resolved save puts the conflict back, in jj and in git.
- Each jj save of a file jj holds as text is snapshotted; a snapshot of an immutable working copy goes into a new commit on it.
- git's HEAD moves to `@-` when a snapshot imports no git refs, as jj does.
- A git save restores or stages only the conflict it loaded, from the same operation, and compares the staged mode as well as the blob.
- A diff save refuses two sides that write one file with different text, links included.
- File watches follow symlink targets and retargeted links.
- One session at a time owns a recovery journal; a journal ends before it outgrows its read limit, and ends off the UI thread as a merge closes.
- A close answer during a save is ignored, and Save Copy As does nothing once the session has ended.
- A paste at several carets keeps CRLF line breaks whole.
- The top panes' line number gutter is laid out as the result's.
- Corrected terms, plurals and labels in the UI translations.

## 0.4.0 — 2026-11-30

- `max-file-size-mib` sets the most triad reads from one file, pipe or repository blob, default 256 MiB; `--max-file-size-mib` sets it for one run. A larger input exits with 3 and names the limit.
- Rename and copy detection in the directory diff holds less memory, and finds the pairs jj finds however large the files.

Fixes:

- Edits made in the diff window during Save & Exit are kept: the window stays open.
- A command that cannot write its result to stdout exits with 3.
- A unified patch written to a pipe or a file keeps its bytes unescaped.
- Text that is not UTF-8 in one input reads the same way in every input of a merge and both sides of a diff.
- Hidden characters show as escapes in window titles, rows, tooltips and messages.
- A lone carriage return draws as a badge; U+2800 braille pattern blank counts as invisible.
- A conflict label ends at its first line break, and the marker parser reads at most 16 sides and 8 marker lengths.
- Windows fit their frame on Linux desktops that draw it in the window.

## 0.3.0 — 2026-11-24

- Builds for Linux ARM64 and Windows ARM64.
- `evolog`: a window of the versions of a jj change; `diff --since` shows what the change edited since an earlier version, with the rebase taken out.
- `resolve --reuse` takes a conflict's earlier resolution from its change's evolog, in the window or with `--headless`.
- ⌘S (Ctrl+S) saves in place; ⌘Q (Ctrl+Q) saves and exits.
- The stack window names where an inherited conflict arises, draws inherited conflicts in their own colour and mutes untouched paths.
- UTF-16 text without a byte order mark is read.
- The right side's default colour is indigo.
- Unlike line pairs get no intra-line marks.

Fixes:

- About opens from the mark in the Windows title bar.
- Each diff pane scrolls on both axes.
- A conflict in a commit gets no temporary file.
- A release built from a git checkout of a jj commit names the jj change.

## 0.2.0 — 2026-11-19

- jj-only commands, each with its own window: `stack` and `resolve -r` for conflicts in any commit, with a preview of a save's effect on the descendants and a confirmation before a save changes them; `history` over the operation log, with `diff --op`; `absorb`, by hunk. triad also merges two sides of a conflict of more than two and the copies of a divergent change.
- Directory diff: the files that differ between two directories, or between a revision and the working copy (`diff`, `diff --rev`), with renames and copies paired as jj pairs them; `jj diff --tool` and `git difftool -d` open it.
- Moved blocks: in the diff window, with a pill naming the other end and Go to Other End of Move; in the merge window and `inspect`, each side's moved blocks and the blocks a merge takes twice, with a suggestion to drop one copy.
- Line picks inside a region, from the top panes' line numbers or Pick Selected Lines, in the order clicked.
- A unified view in the diff window; Copy as Patch and Copy Difference as Patch; `diff --inspect --unified[=N]`.
- Collapsed unchanged regions in the merge and diff windows.
- Comparison options: ignore case, ignore patterns, and ignore changes made only of blank lines in the two-way diff.
- Visible whitespace in every pane, with a toolbar toggle; invisible characters drawn as code points and odd spaces shaded.
- Text that is not UTF-8 read and saved as Windows-1252.
- A reload from disk keeps the caret and the view on their lines; the merge window warns once when another program changes OUTPUT.
- The windows in 14 languages: English, Spanish, simplified and traditional Chinese, Japanese, Korean, German, French, Brazilian Portuguese, Ukrainian, Polish, Dutch, Swedish and Russian.
- Syntax highlighting for JSON, YAML, TOML, CSS, C, C++, Java, Kotlin, Markdown, Bash and Zig; a script's language from its `#!` line.
- A restyled look after Zed: the UI font, Zed's status bar, buttons, menus and surfaces, and on macOS the toolbar in the title bar. The toolbar shows picks and view toggles pressed and moves Base and Both into a More menu.
- Faster on large files: conflicts refine in parallel, and the merge output and origin labels build off the UI thread.

Fixes:

- A crashed merge in a jj commit is restored from its journal.
- Revsets take the user's aliases, and `mine()` matches the user's email.
- jj reads back the base of a refined conflict, and a last conflict without a final newline follows jj's rule.
- A save into a jj commit holds against triad's last save, writes into the copy of a divergent change that triad read, and refuses a write when a file's executable bit changed since the read.
- A replaced file's mode is set before its bytes are written.
- Terminal output escapes control, bidirectional and invisible characters.
- The two-way diff window marks the characters that differ.

## 0.1.0 — 2026-11-12

The first release, a beta.

- Three-way merge window and two-way diff window, with jj's merge semantics in a jj repository and `git merge-file`'s in a git repository.
- `triad-merge resolve` from jj's working-copy commit or git's index; `jj resolve`, `jj diff --tool`, `git mergetool` and `git difftool` through `triad-merge install`.
- Line origins, merge refinements and suggestions, syntax highlighting, a headless mode and `--json` output.
