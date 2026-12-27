# Converge, recover text and compare versions

The rules, the exit codes and the table of commands are in [SKILL.md](SKILL.md). Read them first.

All the commands in this file operate in jj only.

## Converge a divergent change

Operates in jj only. A change is divergent when two or more visible commits, its copies, have its change ID. `jj log` shows `(divergent)`, and numbers the copies `CHANGE/0`, `CHANGE/1`. `converge` replaces the copies with one commit, the solution. Two branches with different change IDs are not divergent: use a merge or a rebase for them.

1. List the divergent changes:

   ```sh
   triad-merge converge --json
   ```

   Exit code 1 is normal here: it means that there are divergent changes. Each item of `changes` has `change_id`, `listing`, `copies` and `needs`. Record `listing`, the token of this change for `--listed-at`. `needs` names the values that jj cannot find: `parents`, `description` or `author`. Each copy has `commit`, `description`, `parents`, `author`, `conflicts` and `parents_allowed`. A copy with `"parents_allowed": false` cannot give the parents. `outside` and `skipped` name the commits that the converge leaves as they are, with the reason.

2. Preview the solution of one change. This writes no commit:

   ```sh
   triad-merge converge -r 'change_id(CHANGE)' --headless --dry-run --json \
     --parents-of COPY --description-of COPY
   ```

   Give a flag for each value in `needs`: `--parents-of`, `--description-of` (or `-m MESSAGE`) and `--author-of`. `COPY` is the `commit` of a copy. In the result, `solution.conflicts` gives the files that get a conflict, and `rewritten` gives each descendant with `conflicts_added`. Exit code 1 means that the solution has a conflict. If `solution` is null, `needs` names a value without a flag, and the exit code is 3. To compare two copies, use `jj interdiff --from COPY --to COPY --git`.

3. Open the window with your proposal. Use the choices of step 2:

   ```sh
   triad-merge converge -r 'change_id(CHANGE)' \
     --parents-of COPY --description-of COPY \
     --note parents="On the current trunk" --note description="Names the fix" \
     --review --listed-at LISTING --json
   ```

   `VALUE` in `--note VALUE=TEXT` is `parents`, `description` or `author`. If you are not sure about a value, give no flag for it, and put the reason in its note. The window then asks the user for that value. If the preview gave a conflict, tell the user which files have it before you open the window. Also add `--blame` to show the user which copy wrote each line.

4. Read stdout. One line with `"event": "write"` means that the window wrote the solution. It is the object of step 2. Compare `solution` with your proposal, and tell the user what they changed. Tell the user about each path in `solution.conflicts` and each `conflicts_added`. The user resolves conflicts and can edit files in the window before the write, so the files can be different from your preview. A path in `solution.conflicts` is a conflict that the window could not open. No line means that the user closed the window without a write. Exit code 0 means that CHANGE is no longer divergent and its conflicts are resolved. Exit code 1 means that a part of this stays.

If the user asks for the result without a window, run the command of step 2 without `--dry-run`. `jj undo` reverts a converge.

To keep only one copy, the user can run `jj abandon COMMIT` for the other. To keep both as different changes, `jj metaedit --update-change-id COMMIT` gives one copy a new change ID. Ask the user before you run one of these commands.

## Find text that was written over

Operates in jj only. jj records a snapshot of the working copy at each jj command. Thus it keeps text that no commit has.

1. List the versions of the file, newest first:

   ```sh
   triad-merge history PATH --json              # --limit N gives the newest N
   ```

   Each item of `versions` has `operation`, `time`, `description` and `state` (`file`, `conflict` or others, such as a version without the file).

2. Read a version to find the text:

   ```sh
   jj --at-op OPERATION file show PATH
   ```

3. Show the version against the file on disk. The user copies the lines back in the window, then saves:

   ```sh
   triad-merge diff PATH --op OPERATION
   ```

`triad-merge history PATH` opens a window with all the versions, if the user wants to look for the text.

## Compare a change with an earlier version

Operates in jj only. This answers "what did I change since the review?". triad first rebases the earlier version onto the parents of the change, so the effect of a rebase does not show.

```sh
triad-merge evolog -r REV --json                         # the versions of the change, newest first; `commit` names each one
triad-merge diff --since COMMIT -r REV --inspect --json  # the files that the change edited since that version
triad-merge diff --since COMMIT -r REV                   # the same in a window; add a PATH for one file
```

Without `-r`, the change is that of `@`. To read the text of the difference, use `jj interdiff --from COMMIT --to REV --git`. `triad-merge evolog -r REV` opens a window with the versions, and the user selects one.
