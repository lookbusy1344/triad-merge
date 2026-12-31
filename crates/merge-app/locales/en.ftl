# The windows' text in English (spec §6.5). Every other catalogue in this directory holds
# the same messages with the same variables; `i18n::tests` checks it.
#
# A count selects its plural form by the language's CLDR rules: `[one]`, `[few]`, `[many]`
# and `*[other]` (the default), or an exact number such as `[0]`. Product, VCS and command
# names stay as they are: triad, git, jj, Jujutsu, git mergetool, jj diff --tool.

## About window

about-title = About triad
about-description = Three-way merge and two-way diff
about-vcs-support = Built for Jujutsu, with full Git support
about-version = Version { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, change { $change }

## Window parts

result-title = Result
merge-toolbar = Merge tools
diff-toolbar = Diff tools
input-lines = Input lines
go-to-line-field = Line number
no-matches = No matches
close = Close
copy-message = Copy Message
file-dialog-failed = Cannot show the file dialog: { $error }
input-search-failed = Cannot search: { $error }
origins-failed = Cannot read the line origins: { $error }
watch-failed = Cannot watch for changes on disk: { $error }
settings-errors = The config file has errors: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Save with unresolved conflicts?
prompt-save-with-conflicts = Save with Conflicts
prompt-keep-editing = Keep Editing
prompt-discard-detail = Discard writes nothing, and the merge stays unresolved in git or jj.
prompt-discard = Discard
prompt-cannot-write = Cannot write the output
prompt-cannot-record = The repository did not record the save
prompt-no-output = This window has no output file.
prompt-quit = Quit
prompt-try-again = Try Again
prompt-restore-session = Restore the previous session?
prompt-restore-detail = An earlier session on these files ended unresolved. Its picks and edits can come back.
prompt-restore = Restore
prompt-start-over = Start Over
prompt-cannot-restore = Cannot restore the session
prompt-save-changes = Save your changes?
prompt-close-choices = Close without writing the choices?
prompt-close-choices-detail = Discard closes the window and writes nothing.
prompt-drop-fixes = Discard your fixes to the files?
prompt-drop-fixes-detail = The files merge again on the other parents.
prompt-converge-conflicts =
    { $count ->
        [one] Converge with { $count } conflict?
       *[other] Converge with { $count } conflicts?
    }
prompt-converge-conflicts-detail = The merged commits keep the conflicts. Resolve them later with triad-merge stack.
prompt-refresh-choices = List the changes again?
prompt-refresh-choices-detail = Refresh drops the choices made since the last listing.
prompt-cannot-save = Cannot save the file
prompt-cannot-open = Cannot open the file
prompt-ok = OK
prompt-changed-detail = Reload it and lose your edits, or keep yours and save over it later.
prompt-reload = Reload
prompt-output-changed-detail = Another program changed it after the merge opened. Save & Exit overwrites those changes.
prompt-keep-mine = Keep Mine
prompt-working-copy-stale = Saved, but the working copy is stale
prompt-working-copy-stale-detail = jj could not update the files on disk. Fix the cause, such as a read-only folder, then update the working copy.
prompt-index-left-alone = Saved, but git's index is left as it is
prompt-index-left-alone-detail = The conflict changed outside triad, such as by git add or git merge --abort. Run git add to stage the result.
prompt-cannot-update-working-copy = Cannot update the working copy
prompt-update-working-copy = Update Working Copy
prompt-not-now = Not Now
prompt-changed-on-disk = { $name } changed on disk.
prompt-descendants-changed =
    { $count ->
        [one] Saving changes the conflicts of { $count } descendant.
       *[other] Saving changes the conflicts of { $count } descendants.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } conflict keeps its markers, so the merge stays unresolved.
       *[other] { $count } conflicts keep their markers, so the merge stays unresolved.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } conflict keeps its markers, so the merge stays unresolved. git mergetool then reverts the file; run it again to restore this session.
       *[other] { $count } conflicts keep their markers, so the merge stays unresolved. git mergetool then reverts the file; run it again to restore this session.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } commit
       *[other] { $count } commits
    }
count-files =
    { $count ->
        [one] { $count } file
       *[other] { $count } files
    }
count-versions =
    { $count ->
        [one] { $count } version
       *[other] { $count } versions
    }
count-hunks =
    { $count ->
        [one] { $count } hunk
       *[other] { $count } hunks
    }
changes-kept =
    { $count ->
        [one] { $kept } of { $count } change kept
       *[other] { $kept } of { $count } changes kept
    }
count-differences =
    { $count ->
        [one] { $count } difference
       *[other] { $count } differences
    }
count-conflicts =
    { $count ->
        [one] { $count } conflict
       *[other] { $count } conflicts
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } inherited conflict
       *[other] { $count } inherited conflicts
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } unchanged line
       *[other] { $count } unchanged lines
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } duplicated block
       *[other] { $count } duplicated blocks
    }

## Conflicted commits (stack window)

no-paths = none
stack-title = Conflicted commits
stack-empty = No conflicted commits
refresh = Refresh
stack-preview = Preview Save
preview-running = Previewing the save…
working-copy = working copy
no-description = (no description set)
commit-tooltip =
    Change ID: { $change }
    Commit ID: { $commit }
    Date: { $date }
inherited = (inherited)
inherited-from = (inherited from { $origin })
origin-divergent = (divergent)
origin-hidden = (hidden)
stack-resolved = Resolved { $path } in { $change }
stack-saved-conflicts = Saved { $path } in { $change } with conflicts
stack-error = The merge of { $path } in { $change } ended with an error
stack-inherited = { $path } inherits its conflict from { $origin }: resolve it there first
stack-inherited-hidden = { $path } inherits its conflict from { $origin }
preview-resolves = Saving resolves the path in { $change }
preview-keeps = Saving keeps conflicts in { $change }
preview-no-rebase = No descendant is rebased

## Status icons

status-added = Added
status-modified = Modified
status-deleted = Deleted
status-moved = Moved
status-copied = Copied
status-conflicted = Conflicted

## Changed files (directory window)

dirs-title = Changed files
dirs-empty = No files differ
dirs-against = { $files } against { $rev }
file-added = added
file-deleted = deleted
file-modified = modified
file-renamed = renamed from { $from }
file-copied = copied from { $from }
file-from = from { $from }
file-undecodable = undecodable
file-binary = binary
file-image = image
file-special = special
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ at operation { $operation }
no-file = { $name } (no file)

## History window

history-title = History of “{ $path }”
history-empty = No versions
history-compare-current = Compare with the current file
version-conflict = (conflict)
evolog-title = Versions of { $change }
interdiff-title = { $change } since { $short }
dirs-since = { $files } since { $short }
interdiff-rebased = { $change } at { $short }, rebased
interdiff-version = { $change } at { $short }
evolog-no-difference = No difference from the current version
evolog-select-version = Select a version to see what the change edited since
version-absent = (absent)
version-current = current
version-no-changes = (no changes)
version-conflict-no-changes = (conflict, no changes)
version-other = (other)

## Absorb window

absorb-title = Absorb
absorb-empty = Nothing to absorb
absorb-done = Done
absorb-whole-path-refused = A later commit changes this file: send it to a newer or new commit
absorb-undo = Undo
absorb-undone = The absorb is undone
absorb-send-to = Send to { $change }
absorb-dot-commit = Hunk { $number } goes into { $change }
absorb-dot-stays = Hunk { $number } stays in { $source }
absorb-new-commit = New commit { $commit }
absorb-send-to-new = Send to new commit { $commit }
absorb-dot-new = Hunk { $number } goes into new commit { $commit }
absorb-new-description = Description of new commit { $commit }
absorb-blocked-change = New commit { $commit } has no change
absorb-blocked-description = New commit { $commit } has no description
absorb-new-note = Moved { $changes } into { $commits }
count-new-commits =
    { $count ->
        [one] { $count } new commit
       *[other] { $count } new commits
    }
absorb-note = Absorbed { $hunks } into { $commits }
absorb-kept =
    { $count ->
        [one] { $count } hunk stays in { $source }
       *[other] { $count } hunks stay in { $source }
    }
absorb-conflict = { $change } now has a conflict in { $paths }
absorb-conflict-gone = { $change } no longer has a conflict in { $paths }
absorb-conflict-help = Resolve with triad-merge stack, or undo the absorb with jj undo
absorb-conflict-short = New conflict in { $changes }: undo, or run triad-merge stack
stays-in = Stays in { $source }
stays-no-commit = Stays in { $source }: no single commit wrote its lines
stays-would-conflict = Stays in { $source }: it would conflict in { $change }
stays-whole-path = Stays in { $source }: a whole file goes only where you send it
working-copy-stale = The working copy is stale: run jj workspace update-stale
index-left-alone = The conflict changed outside triad: git's index is left as it is
absorb-skipped = Skipped { $path }: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } change
       *[other] { $count } changes
    }
split-title = Split into commits
split-write = Done
split-add = Add commit
split-save = Save commits and continue
split-send-to = Send to commit { $commit }
split-keep-in = Keep in { $change }
id-menu = Copy ID
copy-change-id = Copy Change ID
copy-commit-id = Copy Commit ID
copy-operation-id = Copy Operation ID
split-remove = Remove commit
split-remove-title = Remove commit { $commit }?
absorb-remove-title = Remove new commit { $commit }?
remove-commit-detail = Changes that go back to { $source }: { $hunks }
remove-commit-answer = Remove
split-under = Under @
split-parallel = Parallel
split-commit = Commit { $number }
split-description = Description of commit { $number }
split-note = Split { $changes } into { $commits }
split-undone = The split is undone
split-dot-commit = Change { $number } goes to commit { $commit }
split-dot-stays = Change { $number } stays in { $change }
route-dot-divided = Change { $number } is divided by its lines
route-count = { $target }: { $changes }
route-count-rest = { $changes } go to { $commits }
count-other-commits =
    { $count ->
        [one] { $count } other commit
       *[other] { $count } other commits
    }
split-blocked-change = Commit { $commit } has no change
split-blocked-description = Commit { $commit } has no description
route-blocked-parallel = { $source } has children: choose “{ $under }”, not “{ $parallel }”

## Converge window
converge-changes =
    { $count ->
        [one] { $count } divergent change
       *[other] { $count } divergent changes
    }
converge-copies =
    { $count ->
        [one] { $count } copy
       *[other] { $count } copies
    }
converge-rebases =
    { $count ->
        [one] { $count } descendant rebases
       *[other] { $count } descendants rebase
    }
converge-gains =
    { $count ->
        [one] { $count } gets a conflict
       *[other] { $count } get a conflict
    }
converge-title = Converge divergent changes
converge-write = Done
converge-write-tip =
    { $count ->
        [one] Converges { $count } change in one operation
       *[other] Converges { $count } changes in one operation
    }
converge-empty = No divergent changes
converge-parents = Parents
converge-description = Description
converge-author = Author
converge-choose-one = Choose { $a }
converge-choose-two = Choose { $a } and { $b }
converge-choose-three = Choose { $a }, { $b } and { $c }
converge-the-parents = the parents
converge-the-description = the description
converge-the-author = the author
converge-descriptions-differ = descriptions differ
converge-same-both = same in both copies
converge-same-all = same in all copies
converge-copies-heading = Copies
converge-reason = Agent’s reason: { $reason }
converge-no-result = No result yet
converge-files =
    { $count ->
        [one] Merged commit: { $count } file changed
       *[other] Merged commit: { $count } files changed
    }
converge-age-now = just now
converge-age-minutes =
    { $count ->
        [one] { $count } minute ago
       *[other] { $count } minutes ago
    }
converge-age-hours =
    { $count ->
        [one] { $count } hour ago
       *[other] { $count } hours ago
    }
converge-age-days =
    { $count ->
        [one] { $count } day ago
       *[other] { $count } days ago
    }
converge-use-parents = Use parents
converge-use-description = Use description
converge-use-author = Use author
converge-take-parents = Puts the merged commit on top of the parents of { $copy }. This can change the files.
converge-take-description = Takes only the description from { $copy }. The files stay the same.
converge-take-author = Takes only the author from { $copy }. The files stay the same.
converge-parents-descend = This copy is a descendant of another copy; its parents cannot be the parents of the merged commit
converge-parents-first = Choose the parents to see the files
converge-field = Description of the merged commit
converge-field-prompt = Choose or type a description
converge-previewing = Previewing the merge…
converge-preview = Preview: { $effects }
converge-moved = The repository changed since the list: refresh it to converge
converge-choice-gone = A copy that you chose is gone: check the parents and the author
converge-fix =
    { $count ->
        [one] Fix the conflict: click the red file
       *[other] Fix { $count } conflicts: click each red file
    }
converge-fixes-gone = The merge changed: fix the files again
converge-clean = No conflicts, no descendants to rebase
converge-immutable = immutable
converge-not-in-revset = not in the revset
converge-no-difference = The merged commit changes no files
converge-merged = Merged

## Open dialog

open-title-merge = Open a merge
open-title-diff = Open a diff
mode-merge = Merge
mode-diff = Diff
start-merge = Merge
start-diff = Compare
slot-base = Base
slot-left = Left
slot-right = Right
slot-output = Output
choose-base = Choose the base file
choose-left = Choose the left file
choose-right = Choose the right file
choose-output = Choose the output file
missing-slot = Choose a file for { $slot }

## Menus

menu-settings = Settings…
menu-save = Save
menu-save-and-exit = Save & Exit
menu-save-copy-as = Save Copy As…
menu-cancel = Cancel
menu-edit = Edit
menu-merge = Merge
menu-go = Go
menu-view = View
menu-undo = Undo
menu-redo = Redo
menu-find = Find…
menu-go-to-line = Go to Line…
menu-copy-as-patch = Copy as Patch
menu-copy-difference-as-patch = Copy Difference as Patch
menu-toggle-left = Toggle Left
menu-toggle-base = Toggle Base
menu-toggle-right = Toggle Right
menu-clear-choice = Clear Choice
menu-pick-selected-lines = Pick Selected Lines
menu-take-base = Take Base
menu-take-left = Take Left
menu-take-right = Take Right
menu-take-left-then-right = Take Left then Right
menu-take-right-then-left = Take Right then Left
menu-take-sorted-union = Take Sorted Union
menu-take-left-all-unresolved = Take Left for All Unresolved
menu-take-right-all-unresolved = Take Right for All Unresolved
menu-take-whole-left = Take Whole Left File
menu-take-whole-right = Take Whole Right File
menu-executable = Keep Executable Bit Change
menu-carry-moved-edit = Carry Edit to Moved Block
menu-drop-duplicate = Drop Duplicate
menu-next-difference = Next Difference
menu-previous-difference = Previous Difference
menu-next-conflict = Next Conflict
menu-previous-conflict = Previous Conflict
menu-go-to-move-end = Go to Other End of Move
menu-go-to-file-list = Go to File List
menu-base-pane = Base Pane
menu-blame = Blame
menu-syntax = Syntax Highlighting
menu-soft-wrap = Soft Wrap
menu-whitespace = Show Whitespace
menu-collapse-unchanged = Collapse Unchanged
menu-unified = Unified
menu-scroll-sync = Sync Result Scrolling

## Toolbar

tool-label-difference = Difference
tool-label-conflict = Conflict
tool-label-left = Left
tool-label-right = Right
more = More
more-menu = More picks
more-base = Base
more-left-then-right = Left then right
more-right-then-left = Right then left
more-none = None
tool-previous-difference = Previous difference
tool-next-difference = Next difference
tool-previous-conflict = Previous conflict
tool-next-conflict = Next conflict
tool-left = Toggle left in the current region
tool-base = Toggle base in the current region
tool-right = Toggle right in the current region
tool-left-then-right = Take left then right in the current region
tool-right-then-left = Take right then left in the current region
tool-clear = Clear the current region's choice
tool-undo = Undo
tool-redo = Redo
tool-base-pane = Show or hide the base pane
tool-find = Find
tool-go-to-line = Go to a line in the result
tool-syntax = Turn syntax colours on or off
tool-soft-wrap = Turn soft wrap on or off
tool-whitespace = Show or hide whitespace
tool-executable = Keep or drop the change to the executable bit

## Conflict badge and pick targets

pick-label = { $title } in region { $region } of { $regions }
pick-label-part = { $title } in region { $region } of { $regions }, in part
pick-label-unresolved = { $title } in region { $region } of { $regions }, unresolved
pick-label-inherited = { $title } in region { $region } of { $regions }, unresolved, inherited
inherited-pill = inherited
line-pick-label = Line { $line } of { $title }
badge-conflict = Conflict { $number } of { $count }
badge-sides = { $kept } of { $sides } sides
badge-all-resolved = all resolved
badge-resolved-one = Conflict resolved
badge-resolved-all = All { $count } resolved
badge-unresolved-of = { $unresolved } of { $count } unresolved

## Panes

role-left = Left
role-right = Right
role-base = Base
role-side = Side { $number }
role-base-of = Base { $number }
role-result = Result
role-parent = Parent
role-change = Change
role-selected = Selected
selection-markers = This file holds conflict markers: keep or drop each conflict whole
select-title = Select changes
select-title-stage = Stage changes
select-title-unstage = Unstage changes
select-title-discard = Discard changes
select-title-move = Move changes
select-title-restore = Restore changes
select-note-stage = Kept changes go into the index, and your files stay as they are
select-note-unstage = Dropped changes leave the index, and your files stay as they are
select-note-discard = Dropped changes are deleted from your files, and git keeps no copy
select-note-move = Kept changes move from { $source } to { $destination }, and the others stay in { $source }
select-note-restore = Dropped changes are removed from { $source }
side-index = Index
side-working-tree = Working tree
left-out-conflict = { $path } is left out: it has a conflict, which triad-merge resolve takes
left-out-submodule = { $path } is left out: it is a submodule or another repository
left-out-large = { $path } is left out: it is past max-file-size-mib
left-out-link = { $path } is left out: it is a symbolic link, and core.symlinks is off
left-out-special = { $path } is left out: it is no regular file
files-list = Changed files
keep-all-files = Keep every file
keep-file = Keep { $path }
file-kept = kept
file-kept-part = kept in part
file-dropped = dropped
executable = executable
not-executable = not executable
whole-absent = No file
whole-text = Text, { $encoding }
whole-empty = Empty file
whole-binary = Binary file
whole-large = File past the size limit
whole-link = Link to { $target }
image-unknown = Not an image this window can show
image-unreadable = Cannot read this image: { $reason }
image-too-large = { $width } × { $height } pixels: past the limit of { $max } pixels for each side
whole-bytes =
    { $count ->
        [one] { $count } byte
       *[other] { $count } bytes
    }
cell-line = { $title }, line { $line }: { $text }
cell-no-line = { $title }, no line
cell-no-line-deleted = { $title }, no line: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Nothing picked ({ $count } line dropped)
       *[other] Nothing picked ({ $count } lines dropped)
    }
placeholder-deleted =
    { $count ->
        [one] { $count } line deleted ({ $roles })
       *[other] { $count } lines deleted ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] { $count } line deleted
       *[other] { $count } lines deleted
    }
collapse-side = Collapse { $title }
expand-side = Expand { $title }
previous-match = Previous match in { $title }
next-match = Next match in { $title }
match-count = { $number } of { $count }
go-to-line-prompt = Go to line (1–{ $last }):
go-to-line-current = Current line { $line } of { $last }
go-to-line-target = Go to line { $line }
temporary-copy-banner = Read-only temporary copies from { $tool }: to edit the working copy, run triad-merge diff PATH
snapshot-failed-banner = Saved, but jj did not record the save: { $error }
conflict-markers-file = This file holds conflict markers: Resolve opens its sides in the merge window
conflict-markers-side = { $title } holds a conflict, shown here as its markers
resolve-conflict = Resolve
show-merge = Show as merge
show-diff = Show as diff
resolve-here = { $path } holds a conflict, so it opens here to resolve
stored-merge = Read-only: the conflict in { $title }
resolved-merge = Read-only: the conflict in { $conflicted }, as { $resolved } resolved it
resolved-merge-unmatched = Read-only: the conflict in { $conflicted }, as { $resolved } resolved it, except conflicts with changed neighbouring lines
read-failed-banner = { $name } could not be reloaded, so its pane keeps its text: { $error }
output-changed-banner = { $name } changed on disk: Save & Exit overwrites it
copy-to-right = Copy this difference to the right
copy-to-left = Copy this difference to the left
initial-base = B
initial-left = L
initial-right = R
moved-to-base = Moved block: go to its other end, base line { $line }
moved-to-left = Moved block: go to its other end, left line { $line }
moved-to-right = Moved block: go to its other end, right line { $line }
diff-pane-left = Left: { $name }
diff-pane-right = Right: { $name }
diff-pane-unified = Unified: { $left } against { $right }

## Status bar

repo-vcs = { $vcs } repo
repo-none = no repo
mode = { $vcs } merge
mode-word = { $vcs } merge by word
encoding-utf8-bom = UTF-8 with BOM
encoding-utf16le-bom = UTF-16 LE with BOM
encoding-utf16be-bom = UTF-16 BE with BOM
encoding-utf8-as-windows-1252 = UTF-8 read as Windows-1252
inputs-differ = { $encoding } (inputs differ)
word-merged = { $count } word-merged
unresolved = { $count } unresolved
mixed-endings = mixed endings
lookalike-character = { $code } { $name }, not ASCII { $ascii }
journal-off-shared = no journal: this merge is open in another window
journal-off-unlocked = no journal: it cannot be locked
journal-off-kept = no journal: an earlier session's journal is kept for a restore
journal-off-full = no journal: it grew past { $mib } MiB
compare-whitespace = whitespace significant
compare-line-endings = line endings ignored
compare-trailing = trailing whitespace ignored
compare-amount = whitespace amount ignored
compare-all = all whitespace ignored
case-ignored = case ignored
patterns-ignored = patterns ignored
blank-lines-ignored = blank lines ignored
diverge-whitespace-jj = whitespace compared unlike jj
diverge-case = case ignored, unlike { $vcs }
diverge-patterns = patterns ignored, unlike { $vcs }
diverge-same-change-git = same changes kept, unlike git
diverge-word-git = words merged, unlike git
diverge-deep = conflicts split inside, unlike { $vcs }
diverge-syntax = syntax boundaries kept, unlike { $vcs }
copy-saved =
    { $count ->
        [0] Copy saved, resolved
        [one] Copy saved with { $count } conflict
       *[other] Copy saved with { $count } conflicts
    }
saved-selection = Saved
copy-saved-selection = Copy saved
saved =
    { $count ->
        [0] Saved, resolved
        [one] Saved with { $count } conflict
       *[other] Saved with { $count } conflicts
    }

## Result pane's right-click menu

choice-none = None
choice-base = Base
choice-left = Left
choice-right = Right
choice-left-then-right = Left + Right
choice-right-then-left = Right + Left
action-sorted-union = Sorted Union
suggested = Suggested: { $action }
suggested-carry = Suggested: Carry { $from }'s Edit to Line { $line }
suggested-drop = Suggested: Drop Duplicate of Line { $line }
edit-cut = Cut
edit-copy = Copy
edit-paste = Paste
edit-select-all = Select All

## Error details. Each reads as the error's English `Display` does; `error_text.rs` names
## them. Paths, revisions, IDs and commands stay as they are. A system error reads by its
## kind, without the system's error number.

err-cannot-read = cannot read { $path }: { $detail }
err-cannot-read-plain = cannot read { $path }
err-cannot-write = cannot write { $path }: { $detail }
err-cannot-save = cannot save { $path }: { $detail }
err-cannot-find = cannot find { $path }: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } at { $rev }: { $detail }
err-not-recorded = { $path } is written, but the repository did not record the save: { $detail }
err-save-writing = a save is writing the merge
err-no-output = the merge has no output to write
err-save-running = a save is running
err-session-ended = the merge has ended
err-read-only = the merge is read-only
err-encode = { $encoding } cannot hold { $character } (U+{ $code }) on line { $line }
err-binary = binary file: a NUL byte within the first { $bytes } bytes
err-invalid-utf8 = invalid UTF-8 at byte { $offset }
err-invalid-utf16 = unpaired UTF-16 surrogate at byte { $offset }
err-odd-utf16 = UTF-16 file with an odd number of bytes
err-too-many-lines = the text holds { $lines } lines, past the limit of { $limit } lines (max-file-size-mib)
err-not-a-repository = { $path } is not inside a git or jj repository
err-not-utf8-path = { $path } is not a UTF-8 path
err-no-working-copy = { $path } has no working copy
err-outside-repository = { $path } is outside the repository
-run-update-stale = run jj workspace update-stale and try again
err-stale-file = { $path } on disk does not match @; { -run-update-stale }
err-stale-workspace = the working copy at { $path } is stale; { -run-update-stale }
err-unknown-revision = unknown revision { $rev }
err-ambiguous-revision = revision { $rev } is ambiguous
err-shallow-history = the shallow clone has no history before commit { $commit } to find the last change of { $path }; run git fetch --unshallow and try again
err-conflicted-at = { $path } is conflicted at { $rev }
err-no-index = { $name } has no index
err-immutable = commit { $rev } is immutable
err-not-conflicted-at = { $path } is not conflicted at { $rev }
err-bad-config = { $key } has the unknown value { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } is not a conflict of files
err-not-in-solution = { $path } is not a file in the merged commit
err-crossed-changes = a copy of { $change } descends from another divergent change, and the other way round; converge one alone with -r 'change_id(CHANGE)'
err-unknown-operation = no operation { $op }: { $reason }
err-no-working-copy-at = the workspace has no @ at operation { $op }
err-not-a-destination = { $rev } is not a mutable ancestor of @ in --into
err-whole-path-changed = change { $change } would conflict in { $commit }, which changes its path later
err-lines-into-existing = change { $change }: a hunk with line choices can only stay or go into a new commit
err-not-a-hunk = change { $change } is not a hunk; only a hunk has lines
err-no-line = change { $change } holds no { $side ->
        [removed] removed
       *[added] added
    } line { $line }
err-no-lines = change { $change }: the range of { $side ->
        [removed] removed
       *[added] added
    } lines is empty
err-no-change = no change { $change }; there are { $count }
err-no-commit = no commit { $commit }; there are { $count }
err-empty-commit = commit { $commit } takes no change
err-parallel-with-children = { $commit } has children; --parallel splits only a commit without children
err-hidden-source = { $rev } names a hidden commit: a later operation rewrote or abandoned it
err-several-divergent = { $count } changes are divergent; name one with -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } does not name one copy of { $change }
err-copy-descends = { $copy } is a descendant of another copy; its parents cannot be the parents of the solution
err-dragged-path = { $path } would change too: move a file and the directory that replaces it together
err-repository-moved = the repository changed since operation { $op }; list the hunks again
err-divergences-moved = the repository changed since operation { $op }; list the divergent changes again
err-not-listing-token = { $token } is not the token of a listing; list the changes again
err-listing-changed = the changes differ from listing { $token }; list the changes again
err-git-in-progress = git { $command } has not finished; finish it or abort it first
err-index-conflicted = the index holds conflicts; resolve them first
err-working-copy-moved = the working copy changed since listing { $id }; list the changes again
err-cannot-sign = commit.gpgsign is on, and triad cannot sign commits
err-git-no-identity = user.name and user.email are not set; git needs them to commit
err-git-staged-only = { $path } has a staged change that is not on disk; stage or unstage it first
err-git-head-not-restored = HEAD moved to commit { $commit }, but the index was not written: { $index }; HEAD could not go back: { $restore }
err-sparse-index = triad cannot read a sparse index; run git sparse-checkout reapply --no-sparse-index
-see-op-log = see jj op log
err-changed-since-absorb = the repository changed since the absorb, which is not undone; { -see-op-log }
err-changed-since-split = the repository changed since the split, which is not undone; { -see-op-log }
err-changed-since-preview = the repository changed since the preview at operation { $op }; { -nothing-written }
err-changed-during-write = the repository changed during the write; { -nothing-written }; try again
err-same-file = cannot save { $path }: both sides are this file, with different edits
err-edited-while-stale = the working copy holds edits made while it was stale; run jj workspace update-stale to record them
-nothing-written = nothing is written
err-conflict-changed = { $path } in { $change } changed since triad read it; { -nothing-written }
err-sides-changed = { $path }: jj read back a conflict of { $after } sides for one of { $before }
err-jj-config-load = cannot read jj's config { $path }: { $detail }
err-jj-config-id = { $path }: not a jj config id
err-jj-config-value = { $key } in jj's config: { $detail }
err-jj-config-value-in = { $path }: { $key } in jj's config: { $detail }
err-jj-config-get = reading a jj config value
err-jj-config-set = setting a jj config value
err-jj-config-find = finding the repository's or workspace's jj config
err-auto-track = `snapshot.auto-track = { $text }` is not a fileset
err-git-ignores = reading git's ignore files
err-jj-workspace = loading the jj workspace
err-needs-jj = { $command } needs a jj repository
err-commit-changes-moved = the changes of the commit are different now; nothing is written
err-same-commit = the source and the destination are the same commit
err-never-changed = no commit before the working copy changed { $path }
err-parallel-changes = several parallel commits last changed { $path }: { $changes }. Give the parent of one with --rev: { $example }
err-not-conflicted = { $path } is not conflicted
err-still-conflicted = { $path } is still conflicted in the later version
err-no-resolved-file = { $path } holds no file in the later version
err-term-binary = { $path } is a binary file, so triad cannot merge it
err-term-not-text = { $path }: { $term } is not text: { $detail }
err-term-not-a-file = { $path }: { $term } is a { $kind }; only text conflicts can be resolved
err-kind-symlink = symlink
err-kind-submodule = submodule
err-kind-directory = directory
err-deleted-everywhere = { $path } is deleted on every side; nothing to merge
err-empty-or-deleted = { $path } is empty on one side and deleted on another; keep or delete it by hand
err-conflict-moved = the conflict changed outside triad; the file is left as it is
err-unstored-file = the file holds changes that the repository has not stored; delete the file by hand to drop them
err-resolved-in-tree = { $path } has no conflict markers left in the working tree; mark it resolved, or restore the markers to merge it again
err-tree-not-text = { $path }: the working-tree file is not text ({ $detail }); restore its conflict markers, or resolve it by hand
err-not-a-directory = { $path } is not a directory
err-mixed = diff takes two files or two directories: { $dir } is a directory, { $other } is not
err-overlap = cannot keep both { $file } and { $below }: { $file } would be a file and a directory
err-index-changed = { $path } changed in git's index since triad read it; { -nothing-written }
err-head-changed = { $path } changed in git's HEAD since triad read it; { -nothing-written }
err-file-changed = { $path } changed on disk since triad read it; { -nothing-written }
err-changed-in-save = { $path } changed on disk during the save and is not written; files before it are
err-behind-link = { $path } is behind the symbolic link { $link }
err-needs-git = { $command } needs a git repository; in a jj repository, use { $instead }
-resolve-with-jj = resolve with `jj resolve`
err-git-in-jj = { $path } is a jj repository, where triad merges with jj's semantics only; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } is jj's resolve directory, where triad merges with jj's semantics only; { -resolve-with-jj }
err-no-markers = no conflict markers
err-unclosed = line { $line }: the conflict is not closed
err-nested = line { $line }: a conflict starts inside another
err-out-of-order = line { $line }: the marker is out of order
err-no-separator = line { $line }: the conflict ends before its =======
err-bad-diff-line = line { $line }: a diff line starts with neither ' ', '-' nor '+'
err-marker-shape = line { $line }: a conflict needs at least two sides and one base fewer, got { $sides } sides and { $bases } bases
err-mixed-arity = line { $line }: a conflict of { $found } sides after conflicts of { $expected }
err-too-many-sides = line { $line }: a conflict of { $sides } sides; at most { $max } are read
err-shape = a merge needs at least two sides and one base fewer than sides, got { $sides } sides and { $bases } bases
err-journal-header = the journal has no whole header line
err-journal-line = line { $index } of the journal does not parse: { $detail }
err-journal-version = the journal has format { $found }, not { $expected }
err-journal-inputs = the journal was written for other inputs
err-journal-alignment = the journal was written for another alignment of these inputs, such as one by another version of triad
err-journal-command = command { $index } of the journal does not apply: { $detail }
err-cannot-open-window = cannot open the window: { $detail }
err-io-not-found = no such file or directory
err-io-permission = permission denied
err-io-exists = the file already exists
err-io-is-directory = it is a directory
err-io-not-directory = not a directory
err-io-full = no space left on the device
err-io-read-only = the file system is read-only

## gpui-component's text: the search panel's Replace buttons and a field's Clear button.
## A field's right-click menu reads the Edit messages above.

component-replace = Replace
component-replace-all = Replace All
component-clear = Clear

err-content-limit = the file holds { $actual } bytes or more, past the { $mib } MiB limit (max-file-size-mib)
err-marker-limit = conflict markers { $width } characters wide would take { $actual } bytes, past the { $mib } MiB limit (max-file-size-mib)
