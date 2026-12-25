# Split and absorb

The rules, the exit codes and the table of commands are in [SKILL.md](SKILL.md). Read them first.

## Split a change into commits

Operates in jj and in git. In jj, the source is `@`, or the commit that `-r REV` names. In git, it is the working tree against `HEAD`. In git, also read [git.md](git.md) § Split the working tree into commits.

1. List the changes and the token of the list:

   ```sh
   triad-merge split --json              # add -r REV for a different jj commit, or paths to see only those files
   ```

   Each item of `changes` has `change` (its number, from 1), `path`, `kind` (`hunk`, `added`, `deleted` and others) and the line ranges `left` and `right`. Record `listing`, the token for `--listed-at`. `skipped` gives the files that triad cannot divide, such as a binary file, with the reason. They stay in the source. Tell the user about them.

   The ranges count lines from 0 and do not include the end. `--to` counts lines from 1 and includes the end. Thus `"right": [40, 43]` is `+41-43`, and `"left": [40, 43]` is `-41-43`.

2. Read the diff to decide which change goes into which commit. In jj, use `jj diff --git`, with the same `-r REV`. In git, the source holds staged, unstaged and untracked changes. Use `git diff HEAD` for the tracked files, and `git status --porcelain` for the untracked files. Plain `git diff` omits staged changes.

3. Open the window with your proposal. Each `-m` makes a commit, numbered from 1. `--to N=K` sends change N to commit K:

   ```sh
   triad-merge split -m "Validate invoice rows" -m "Add discounts" \
     --to 1=1 --to 4=1 --to 2=2 --to 3=2 \
     --note 2="Only discount text, no parser change" \
     --review --listed-at LISTING --json
   ```

   Give the same `-r REV` and paths as in the list. Propose 9 new commits at most, because the keys of the window reach only commits 1 to 9.

   `--to N:+A-B=K` sends the added lines A to B of change N, by their numbers in the new file. `--to N:-A-B=K` sends the removed lines A to B, by their numbers in the old file. To divide a hunk that replaces lines, send the removed lines and the added lines.

   A change without `--to` stays in the source. Tell the user about each change that you do not send.

   Commit 1 is the lowest. Put a commit that others need first, so that each commit builds. `--parallel` puts each new commit on the parents of the source (jj only). Use it when the commits do not need each other. triad refuses `--parallel` for a source with children.

4. Read what the user accepted (§ Read what the user accepted).

## Absorb changes into earlier commits

Operates in jj only. Each hunk goes into the commit that last changed its lines. The source is `@`, or the commit that `-r REV` names.

1. List the hunks:

   ```sh
   triad-merge absorb --json
   ```

   - `hunks`: each item has `hunk` (its number, from 1), `path`, `left`, `right` and `target`, the commit that it goes into.
   - `stays`: the reason, if `target` is null. The hunk then stays in the source.
   - `fits`: the commits that can take a whole path, such as a new file. It is null for a hunk.
   - `rewritten`: each commit that the write rewrites. `conflicts_added` gives the files that get a conflict there.
   - `skipped`: the files that triad cannot absorb, with the reason. Tell the user about them.

   | `stays.reason` | Meaning | What you can do |
   |---|---|---|
   | `no-commit` | No one commit wrote the lines, for example new code between the lines of two commits | Use `--move` if one commit is clearly correct, or a new commit |
   | `would-conflict` | The hunk conflicts in the commit that `stays.commit` names | Keep it. Use `--move` only if the user accepts the conflict |
   | `whole-path` | A new file, a change of the executable bit or a symlink | Use `--move` to a commit in `fits`, or a new commit |
   | `kept` | `--keep` holds it | |

2. Read the hunks with `jj diff --git`, and the commits with `jj log`. Make sure that each target is the commit that the hunk belongs to. The commit that last wrote a line is not always the correct one.

3. Open the window with your proposal:

   ```sh
   triad-merge absorb --keep 3 --move 5=REV --note 3="A new function: no earlier commit wrote it" \
     -m "Add the command line" --to 1=1 \
     --review --listed-at LISTING --json
   ```

   - `--keep N` keeps hunk N in the source.
   - `--move N=REV` sends hunk N into commit REV, an ancestor of the source.
   - `-m` and `--to N=K` make new commits, as in split. `K` counts only the new commits, from 1. The window shows them after the commits that exist, so its numbers are different.
   - `--into REVSET` limits the commits that a hunk can go into. Give it to the list and to the proposal.
   - A hunk that you do not name goes to its `target`.

To move only some hunks into one ancestor, as `jj squash -i --into REV` does, give `--move N=REV` for these hunks, and `--keep N` for each other hunk.

## Read what the user accepted

This section is for `split` and `absorb`. Under `--json`, each Save and Done prints one line. The line is the object of `--apply --json`, with these fields in addition:

- `event`: `write`, or `undo` for each Undo, with the operation that it reverts.
- `command`: `split` or `absorb`. In jj, the user can click Absorb in the split window. The run then continues as an absorb, so a run of `split` can print lines with `"command": "absorb"`. Each change that no new commit took then goes into the commit that wrote its lines.
- `placement`: `chain` or `parallel`.

Each item of `commits` has `message`, the full description that the user accepted. After absorb, `rewritten` gives each rewritten commit with `conflicts_added`. Tell the user about each new conflict, and offer to resolve it ([conflicts.md](conflicts.md) § Resolve all the conflicts of a stack).

A run can print more than one line, because Save keeps the window open. Remove each write that an Undo reverts, then compare the last state with your proposal. Tell the user what they changed. No line and exit code 0 means that the user closed the window without a write.
