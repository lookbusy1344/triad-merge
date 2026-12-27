# Resolve conflicts

The rules, the exit codes and the table of commands are in [SKILL.md](SKILL.md). Read them first.

## Resolve a conflict

Operates in jj and in git, for a file with any number of sides. In git, also read [git.md](git.md) § Resolve the conflicts of a merge, rebase, cherry-pick or stash.

`jj resolve` accepts two sides at most, with each merge tool. It stops with `At most 2 sides are supported` before it starts a tool, and does not open the files after that one. A merge of three or more parents often has such files. Use `triad-merge resolve` for them. Do not edit the conflict markers by hand.

1. Find the conflicted files. In jj, `jj resolve --list` gives each file of `@` with its number of sides, and `-r REV` gives those of a different commit. In git, use `git status`.

2. Get the regions of the merge. Each region has an index from 0 and a `kind`. The conflicts have the kind `conflict`:

   ```sh
   triad-merge resolve PATH --inspect --json    # a conflicted file of jj or git; add -r REV for a jj commit
   triad-merge inspect --json BASE LEFT RIGHT -o OUTPUT   # three files; does not write OUTPUT
   ```

   `resolve --inspect` gives `sides`, the number of sides, and gives each region a line range for each base (`bases`) and each side (`sides`). A conflict of n sides has n − 1 bases. Both commands give `listing`, the token for `--listed-at`. Record it. Exit code 1 is normal here: it means that the merge has conflicts. The ranges count lines from 0 and do not include the end.

3. Read the text of each side. The regions have no text.

   In jj, print the file with whole sides in its markers. Add this configuration to each command, because the default style shows some sides as diffs:

   ```sh
   jj file show -r REV PATH --config ui.conflict-marker-style=snapshot     # REV is @ for the working copy
   ```

   Each `+++++++` starts a side and each `-------` starts a base, with the change ID and the description of the commit that it comes from. The first `+++++++` is side 0, the second is side 1, and so on. In a merge commit, the sides are in the order of the parents. After a rebase, the labels tell which side is the `rebase destination` and which is the `rebased revision`. The line numbers of this output are different from the ranges.

   In git, `git show :2:PATH`, `:3:PATH` and `:1:PATH` give side 0, side 1 and the base, with the line numbers of the ranges.

   Read also why each side changed: `jj show CHANGE` for each commit in the labels.

4. Write one merge command on each line of a file. `{"Side":i}` is side `i` and `{"Base":i}` is base `i`, from 0. With two sides, side 0 is left and side 1 is right. The window counts from 1, so `{"Side":2}` is `Side 3` there. Each command sees the regions that the commands before it gave, so put the highest region first:

   ```json
   {"Pick":{"region":3,"sources":[{"Side":2}]}}
   {"Pick":{"region":1,"sources":[{"Side":1},{"Side":0}]}}
   ```

   A pick of more than one source joins their texts in that order. To take the same side for each conflict that is left, use `{"PickAll":{"scope":"Unresolved","sources":[{"Side":0}]}}`.

   If the correct result is not the text of the sides, pick a side for each conflict, then add one `Edit` as the last line. This is usual with three sides, where each side changed the same line in a different way. `Edit` replaces parts of the result text:

   ```json
   {"Edit":[{"range":{"start":2,"end":4},"text":"L1 and R1"}]}
   ```

   `range` counts UTF-8 bytes from 0, not lines or characters, and does not include `end`. It applies to the full result text after the picks. That text is the text of each region in file order: the picked sources for a conflict, and the merged text for each other region. A conflict without a pick gives the text of each side in sequence, without markers. Put all replacements in one `Edit`, in file order, without overlap. Calculate the bytes with a script.

   If you are not sure which result is correct, do not pick. Leave the conflict for the user and tell them why.

5. In jj, examine the effect of your commands before you open the window. This writes nothing:

   ```sh
   triad-merge resolve PATH -r REV --headless --commands FILE --listed-at LISTING --dry-run
   ```

   Use `-r @` for the working copy. The report gives each descendant whose conflicts change, as `CHANGE: files before -> files after`. Exit code 0 means that your commands resolve all the conflicts of the file.

6. Open the merge window with the commands applied:

   ```sh
   triad-merge resolve PATH --commands FILE --listed-at LISTING            # add -r REV as in step 2
   triad-merge BASE LEFT RIGHT -o OUTPUT --commands FILE --listed-at LISTING
   ```

   Give `resolve` the same flags as `--inspect`. Give the merge of three files the same flags as `inspect`, `-o` and `--title` included. Exit code 3 with `the merge differs from listing` means that the conflict or the flags changed: inspect again with the flags of the merge.

   Add `--blame` to show the user which change last wrote each line, when the history helps the user to decide. `--blame` also operates with `stack`, `history` and the windows of `diff` and `converge`. It does not apply to `split`, `absorb` or a form without a window.

   Each command is one step of Undo. The user takes back the picks that they do not want, then saves. Exit code 0 means all conflicts are resolved, 1 means some stay, and 2 means the user cancelled. `resolve` prints no JSON: read the file to see the result.

If the user asks for the result without a window, run step 6 with `--headless`.

### Use an earlier resolution

A jj change can return to a conflict that it had before. The evolog keeps the resolution. Find how many conflicts have one, then apply them:

```sh
triad-merge resolve PATH --reuse --headless --dry-run    # add -r REV for a different commit
triad-merge resolve PATH --reuse --headless              # writes without a window
```

Exit code 1 means that conflicts stay. `--reuse` has no window, so ask the user before the second command.

## Resolve all the conflicts of a stack

Operates in jj only. jj records conflicts in commits, so a rebase can give many conflicted commits. triad resolves each one in its commit. Do not use `jj edit` or `jj new` for this: `@` does not move, and triad rebases the descendants.

1. List the conflicted mutable commits, children first:

   ```sh
   triad-merge stack --json              # or a revset: triad-merge stack 'trunk()..@' --json
   ```

   Each commit has `change_id`, `summary` and `paths`. A path with `"inherited": true` has its conflict from a parent, and `origin` is the commit where it starts. With `"untouched": true`, the commit does not change that file itself. Exit code 1 means that conflicts exist, and 0 means that there are none.

2. Take the last commit in the list that has a path with `"inherited": false`. Resolve that path with § Resolve a conflict and `-r CHANGE_ID`. Never start with an inherited path: it will probably conflict again after you resolve its origin.

3. List again. One resolution frequently removes the conflict from the descendants too. Continue until the exit code is 0.

If the user wants to resolve the conflicts by hand, open `triad-merge stack` without `--json`. The window lists the commits, and the user opens each file from it.
