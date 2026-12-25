# Use triad in a git repository

The rules, the exit codes and the table of commands are in [SKILL.md](SKILL.md). Read them first.

This file gives what is different or only available in git. All the paths in the merge commands are relative to the root of the repository.

## Stage, unstage or discard a part of the changes

Operates in git only. In a jj repository, use `split` or `absorb`.

| Command | Does the work of | What it changes | A change that you drop |
|---|---|---|---|
| `stage [PATH...]` | `git add -p` | The index | Stays in the file, not staged |
| `unstage [PATH...]` | `git reset -p` | The index | Leaves the index, and stays in the file |
| `discard [PATH...]` | `git restore -p` | The files | **Is lost.** git keeps no copy |

Without a path, `stage` lists only tracked files. To stage a new file, give its path.

1. List the changes and the token of the list:

   ```sh
   triad-merge stage [PATH...] --inspect --json      # or unstage, or discard
   ```

   Each item of `files` has `path`, `change`, `file` and `regions`. Each region has an index from 0 in its file, a `kind` and the line ranges `left` and `right`. The changes have the kind `changed`. The ranges count lines from 0 and do not include the end. Record `listing`, the token for `--listed-at`. Exit code 1 is normal: it means that changes exist. `skipped` gives the files that triad leaves out, with the reason. Tell the user about them.

   A file with `"file": "whole"` has no regions, as a binary file or a file whose executable bit alone changes. `left` and `right` tell what it is before and after the change. You can only keep it or drop it whole.

2. Read the changes: `git diff` for `stage` and `discard`, `git diff --cached` for `unstage`.

3. Write one line for each change that you drop. A pick of side 0 drops the change:

   ```json
   {"path":"src/a.rs","command":{"Pick":{"region":3,"sources":[{"Side":0}]}}}
   ```

   `path` is relative to the root of the repository. Put the highest region of each file first. Each change that no line names stays kept. To drop all the changes of a file, use `{"PickAll":{"scope":"All","sources":[{"Side":0}]}}` as the command. To drop single added lines, use `{"SetLines":{"region":1,"source":{"Side":1},"lines":{"start":1,"end":2},"picked":false}}`. `lines` counts from 0 in the region, and does not include `end`.

4. Open the window with your proposal. Give the same command and paths as in the list:

   ```sh
   triad-merge stage [PATH...] --commands FILE --listed-at LISTING
   ```

   These commands have no `--review` and no `--note`: tell the user your reasons before you open the window. The user keeps or drops changes, then clicks Save & Exit. Exit code 2 means that the user closed the window without a save.

5. Read the result with `git diff --cached` and `git diff`. The commands print no JSON.

If the user asks for the result without a window, run step 4 with `--headless`. Always give `--listed-at`, because an edit after the list can give a region number to a different change. `stage --headless` without paths and without `--commands` stages all the changes of the tracked files.

Never run `discard --headless` unless the user asked you to discard those exact changes. Open the window, or show the changes and ask first.

## Split the working tree into commits

The steps are in [split-absorb.md](split-absorb.md). These points apply to git:

- triad refuses a split in these conditions. Tell the user the message, and do not change their configuration:
  - A merge, rebase or cherry-pick is not complete.
  - The index has conflicts.
  - `commit.gpgsign` is on, because triad cannot sign commits.
  - The split would remove a staged change that is not on disk.
- The hooks of git do not run. If the repository has a `pre-commit` hook, tell the user, and run its checks yourself if you can.
- `-r` and `--parallel` are for jj only. The commits go on `HEAD`.
- The files on disk do not change. A change that you do not send stays there, not staged.

git has no operation log, and the window has no Undo. Record `HEAD` before you open the window:

```sh
git rev-parse HEAD
```

To cancel the split later, move the branch back to that commit. Ask the user first. The files on disk stay as they are:

```sh
git reset COMMIT             # the changes are then not staged
git reset --soft COMMIT      # the changes of the split are then staged
```

Neither command restores the earlier selection of staged changes. Do not use `--hard`: it deletes the changes. If the commits are pushed, do not move the branch.

## Resolve the conflicts of a merge, rebase, cherry-pick or stash

The steps for one file are in [conflicts.md](conflicts.md). A conflict in git always has two sides. The meaning of the sides changes with the operation:

| Operation | Side 0 (left, `:2:`) | Side 1 (right, `:3:`) |
|---|---|---|
| `git merge BRANCH` | Your branch | `BRANCH` |
| `git rebase UPSTREAM` | The upstream, with your commits that are already applied | **Your commit** |
| `git cherry-pick COMMIT` | Your branch | `COMMIT` |
| `git stash pop` | Your branch | The stash |

In a rebase, "ours" is the upstream. If the user asks to keep "my changes" in a rebase, use side 1.

1. List the conflicted files with `git status --porcelain`. The codes are `UU`, `AA`, `UD`, `DU` and others with a `U`. `UD` means that side 1 deleted the file, and `DU` that side 0 deleted it. A pick of the side that deleted the file deletes it.
2. Resolve each file with `triad-merge resolve PATH`, one at a time.
   - `--dry-run`, `-r` and `--reuse` are for jj only.
   - Exit code 0 means that all conflicts are resolved. triad then stages the file, so `git add` is not necessary.
   - Exit code 1 means that conflicts stay. The file has markers, and stays conflicted in the index. Run `resolve` again to continue.
3. Make sure that `git status --porcelain` shows no conflicted file. Build and test if you can.
4. Ask the user before you complete the operation, unless they asked you to complete it:

   | Operation | Complete it | Cancel it |
   |---|---|---|
   | merge | `git merge --continue` | `git merge --abort` |
   | rebase | `git rebase --continue` | `git rebase --abort` |
   | cherry-pick | `git cherry-pick --continue` | `git cherry-pick --abort` |
   | stash pop | `git stash drop`, because git keeps the stash after a conflict | |

   `--continue` opens an editor for the message. Put `GIT_EDITOR=true` before the command to keep the message as it is. A rebase can stop again at the next commit. Then start at step 1 again.

After triad stages a file, `git checkout -m PATH` does not bring the conflict back. To correct the result, edit the file and run `git add PATH`. `--abort` removes all the resolutions, so ask the user first.

## Compare in git

```sh
triad-merge diff                        # the changed tracked files against HEAD, staged or not
triad-merge diff PATH                   # against the index if the file has staged changes, else against HEAD
triad-merge diff --rev main [PATH]      # against a branch, a tag or a commit such as HEAD~3
triad-merge diff --last-change PATH     # against the version before the last commit that changed the file
```

`triad-merge diff` does not show untracked files, as `git diff` does not. To compare one file between two revisions, write each version to a temporary file with `git show REV:PATH`, then run `triad-merge diff LEFT RIGHT`. For all the files, use `git difftool -d` (next section).

## Commands of git that start triad

`triad-merge install --git` makes triad the merge tool and the diff tool of git. It writes to the global git configuration of the user, so ask first. After that, these commands open triad, without your proposal:

```sh
git mergetool [PATH]                    # each conflicted file
git difftool -y -- PATH                 # the file against the index
git difftool -y --staged                # the index against HEAD
git difftool -d main feature            # two revisions, all files in one list
```

If you have a proposal for a conflict, use `triad-merge resolve PATH --commands FILE`, not `git mergetool`.
