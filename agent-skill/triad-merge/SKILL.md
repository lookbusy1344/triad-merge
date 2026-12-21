---
name: triad-merge
description: Propose a split, an absorb or a conflict resolution with triad-merge, and let the user examine and change it in a window before anything is written. Use when the user asks to split a change into commits, absorb changes into earlier commits, or resolve a merge conflict, and wants to see the result first.
---

# Propose changes with triad, and let the user decide

`triad-merge` is a merge and diff tool for jj and git. You list the changes, decide what to do, and open a window with your proposal. The user changes it as necessary, then clicks Done. Only the window writes. You read what the user accepted from JSON lines.

`triad-merge` must be on the `PATH`.

## Rules

- Never write the result yourself with `--apply` when the user asked to see it. Use `--review`.
- Give a reason for each choice that is not obvious, with `--note N=TEXT`. Keep each reason to one short line.
- The command stops until the user closes the window. Run it in the background. If you cannot, give it the longest timeout that you have. Do not send a second command while the window is open.
- Exit code 3 with no window means that triad refused the command. Read stderr:
  - If the listing is old, list again and make a new proposal. The numbers can be different.
  - If a choice, a note or a merge command is not correct, correct it and try again.
  - For all other causes, stop and tell the user the message. Examples are `absorb` in git, a rebase that is not complete, and `commit.gpgsign` in git.

## Split a change into commits

Works in jj and in git. In jj, the source is `@`. In git, it is the working tree against `HEAD`.

1. List the changes and the token of the list:

   ```sh
   triad-merge split --json
   ```

   Each item of `changes` has `change` (its number, from 1), `path`, `kind` (`hunk`, `added`, `deleted` and others) and the line ranges `left` and `right`. Record `listing`, the token for `--listed-at`.

   The ranges count lines from 0 and do not include the end. `--to` counts lines from 1 and includes the end. Thus `"right": [40, 43]` is `+41-43`, and `"left": [40, 43]` is `-41-43`.

2. Read the diff to decide which change goes into which commit. In jj, use `jj diff --git`. In git, the source holds staged, unstaged and untracked changes. Use `git diff HEAD` for the tracked files, and `git status --porcelain` for the untracked files. Plain `git diff` omits staged changes.

3. Open the window with your proposal. Each `-m` makes a commit, numbered from 1. `--to N=K` sends change N to commit K:

   ```sh
   triad-merge split -m "Validate invoice rows" -m "Add discounts" \
     --to 1=1 --to 4=1 --to 2=2 --to 3=2 \
     --note 2="Only discount text, no parser change" \
     --review --listed-at LISTING --json
   ```

   `--to N:+A-B=K` sends the added lines A to B of change N, by their numbers in the new file. `--to N:-A-B=K` sends the removed lines A to B, by their numbers in the old file. To divide a hunk that replaces lines, send the removed lines and the added lines.

   A change without `--to` stays in the source. Tell the user about each change that you do not send. `--parallel` puts each new commit on the parents of the source (jj only).

## Absorb changes into earlier commits

Works in jj only. In git, triad exits with code 3.

```sh
triad-merge absorb --json                                    # each change, and the commit that it goes into
triad-merge absorb --keep 3 --move 5=REV --note 3="A new function: no earlier commit wrote it" \
  --review --listed-at LISTING --json
```

`--keep N` keeps change N in the source. `--move N=REV` sends it into commit REV. `-m` and `--to` make new commits, as in split. In the list, each item of `hunks` has `hunk` (its number, from 1) and `target`, the commit that it goes into. With `"target": null`, it stays in the source, and `stays` gives the reason. Use `--move` or `--to` to send it to a commit.

## Read what the user accepted

Under `--json`, each Save and Done prints one line. The line is the object of `--apply --json`, with `"event": "write"` and `placement` (`chain` or `parallel`). Each item of `commits` has `message`, the full description that the user accepted. After absorb, `rewritten` gives each rewritten commit with `conflicts_added`. Tell the user about each new conflict. Each Undo prints a line with `"event": "undo"` and the operation that it reverts. Compare the last state with your proposal, and tell the user what they changed. No line and exit code 0 means that the user closed the window without a write.

## Resolve a conflict

1. Get the regions of the merge. Each region has an index from 0 and a `kind`. The conflicts have the kind `conflict`:

   ```sh
   triad-merge resolve PATH --inspect --json    # a conflicted file of jj or git; add -r REV for a jj commit
   triad-merge inspect --json BASE LEFT RIGHT -o OUTPUT   # three files; does not write OUTPUT
   ```

   `resolve --inspect` gives each region a line range for each base (`bases`) and each side (`sides`). Both commands give `listing`, the token for `--listed-at`. Record it. Exit code 1 is normal here: it means that the merge has conflicts. The ranges count lines from 0 and do not include the end. A jj conflict can have more than two sides. The conflict markers in the file show the text of each side, but the line numbers of the file are different from the ranges. In git, `git show :2:PATH`, `:3:PATH` and `:1:PATH` give side 0, side 1 and the base, with the line numbers of the ranges.

2. Write one merge command on each line of a file. `{"Side":i}` is side `i` and `{"Base":i}` is base `i`, from 0. With two sides, side 0 is left and side 1 is right. Each command sees the regions that the commands before it gave, so put the highest region first:

   ```json
   {"Pick":{"region":3,"sources":[{"Side":0}]}}
   {"Pick":{"region":1,"sources":[{"Side":1},{"Side":0}]}}
   ```

   If the correct result is not the text of the sides, pick a side for each conflict, then add one `Edit` as the last line. It replaces parts of the result text:

   ```json
   {"Edit":[{"range":{"start":2,"end":4},"text":"L1 and R1"}]}
   ```

   `range` counts UTF-8 bytes from 0, not lines or characters, and does not include `end`. It applies to the full result text after the picks. That text is the text of each region in file order: the picked sources for a conflict, and the merged text for each other region. A conflict without a pick gives the text of each side in sequence, without markers. Put all replacements in one `Edit`, in file order, without overlap. Calculate the bytes with a script.

   If you are not sure which result is correct, do not pick. Leave the conflict for the user and tell them why.

3. Open the merge window with the commands applied:

   ```sh
   triad-merge BASE LEFT RIGHT -o OUTPUT --commands FILE --listed-at LISTING
   triad-merge resolve PATH --commands FILE --listed-at LISTING
   ```

   Give `resolve` the same flags as `--inspect`. Give the merge of three files the same flags as `inspect`, `-o` and `--title` included. Exit code 3 with `the merge differs from listing` means that the conflict or the flags changed: inspect again with the flags of the merge.

   Each command is one step of Undo. The user takes back the picks that they do not want, then saves. Exit code 0 means all conflicts are resolved, 1 means some stay, and 2 means the user cancelled.

The [JSON schema](https://github.com/lookbusy1344/triad-merge/blob/main/docs/json-schema.md) defines all merge commands and JSON output. The [user guide](https://github.com/lookbusy1344/triad-merge/blob/main/docs/USER-GUIDE.md) §6 gives all commands for scripts and agents.
