---
name: triad-merge
description: Use when the user asks to split a change into commits, absorb or squash changes into earlier commits, resolve a merge or rebase conflict (also with three or more sides, or in a commit other than @), clear a stack of conflicted jj commits, converge a divergent jj change, recover text that was written over, compare a change with an earlier version, or see what last changed a file. Use also when `jj resolve` refuses a conflict with "At most 2 sides are supported", when the user wants to stage, unstage or discard only a part of the changes in git, or when they want to see and change a proposal in a window before anything is written. For jj (Jujutsu) and git repositories.
---

# Propose changes with triad, and let the user decide

`triad-merge` is a merge and diff tool for jj and git. You list the changes, decide what to do, and open a window with your proposal. The user changes it as necessary, then clicks Done or saves. Only the window writes. Then you read what the user accepted.

`triad-merge` must be on the `PATH`. It does not use the `jj` or `git` executable.

## Find the command

| The user wants to | Use | git | Instructions |
|---|---|---|---|
| Divide a change into commits | `split` | yes | [split-absorb.md](split-absorb.md) |
| Send corrections into the commits that they belong to | `absorb` | no | [split-absorb.md](split-absorb.md) |
| Move a part of a change into its parent or a different ancestor | `absorb` with `--move` and `--keep` | no | [split-absorb.md](split-absorb.md) |
| Make new commits, and absorb the rest | `absorb` with `-m`, `--to` | no | [split-absorb.md](split-absorb.md) |
| Resolve a conflicted file, with any number of sides | `resolve PATH` | yes | [conflicts.md](conflicts.md) |
| Resolve a conflict in a commit other than `@` | `resolve PATH -r REV` | no | [conflicts.md](conflicts.md) |
| Resolve all the conflicts after a rebase | `stack`, then `resolve PATH -r REV` for each file | no | [conflicts.md](conflicts.md) |
| Make one commit from the copies of a divergent change | `converge` | no | [jj-history.md](jj-history.md) |
| Use a resolution that the change had before | `resolve PATH --reuse` | no | [conflicts.md](conflicts.md) |
| Find text that was written over between commits | `history PATH` | no | [jj-history.md](jj-history.md) |
| See what changed in a change since an earlier version | `evolog`, `diff --since` | no | [jj-history.md](jj-history.md) |
| Stage, unstage or discard a part of the changes | `stage`, `unstage`, `discard` | git only | [git.md](git.md) |
| Compare a file or the working copy with a revision | `diff` | yes | § Show a diff |
| See what last changed a file | `diff --last-change` | yes | § Show a diff |

A command with `no` in the git column exits with code 3 in a git repository. A command with `git only` exits with code 3 in a jj repository.

**In a git repository, also read [git.md](git.md).** It gives the meaning of the sides in a rebase, how to complete a merge, and how to cancel a split.

**Read the file in the last column before you run the command.** This table does not give the flags, the JSON fields or the steps. The files are in the directory of this file.

## Rules

- **Never write the result yourself when the user asked to see it.** Use `--review` for `split`, `absorb` and `converge`, and `--commands` without `--headless` for `resolve`, `stage`, `unstage` and `discard`. These forms write without a window: `--apply`, and `--headless` without `--dry-run`. Use them only when the user asks for the result without a window.
- **List immediately before you propose.** Each list gives a token, `listing`. Give it back with `--listed-at`. triad refuses a proposal for an old list.
- **Change nothing while a window is open.** Do not run `jj` or `git` commands, do not edit files, and do not open a second window. A `jj` command can record a snapshot, and the window then refuses to write.
- The command stops until the user closes the window. Run it in the background. If you cannot, give it the longest timeout that you have.
- Give a reason for each choice that is not obvious, with `--note N=TEXT`, or `--note VALUE=TEXT` for `converge`. Keep each reason to one short line. The commands that take `--commands` have no notes: tell the user your reasons before you open the window.
- If you are not sure about a choice, do not make it. Leave the change, conflict or value for the user, and tell them why.
- In jj, give revisions as change IDs. A write gives each rewritten commit a new commit ID, and its change ID stays. For a divergent change, use the commit ID.
- Tell the user how to revert the write. In jj, `jj undo` reverts it. git has no such command: see [git.md](git.md) before you write.

### Exit code 3

Exit code 3 with no window means that triad refused the command. Read stderr:

- If the listing is old, list again and make a new proposal. The numbers can be different.
- If a choice, a note or a merge command is not correct, correct it and try again.
- `the repository changed during the write` means that another program wrote to the repository, and triad wrote nothing. Try again one time.
- For all other causes, stop and tell the user the message. Examples are `absorb` or `converge` in git, a rebase that is not complete, an immutable commit, and `commit.gpgsign` in git.

Exit code 1 is not an error. It means that conflicts or divergent changes exist, or that `diff --inspect` found differences.

## Show a diff

Operates in jj and in git. These commands open a window and propose nothing. The right side is the file on disk, and the user can edit and save it:

```sh
triad-merge diff                          # the changed files of the working copy, in a list
triad-merge diff PATH                     # one file against its parent
triad-merge diff --rev 'trunk()' [PATH]   # against a revision
triad-merge diff LEFT RIGHT               # two files or two directories
```

`triad-merge diff --inspect --json [--rev REV]` prints the changed files without a window.

### Show the last change of a file

This opens a diff window and proposes nothing:

```sh
triad-merge diff --last-change --blame PATH
```

The left side is the file before the last commit that changed it, and is read-only. The right side is the file on disk, with the edits that are not committed. The user can edit and save it. The search does not include `@` in jj, or the index and the working tree in git.

Give exactly one PATH. `--last-change` does not apply with `--rev`, `--op`, `--since` or `--inspect`. Exit code 3 with no window has these special causes:

- `no commit before the working copy changed PATH`: the file is new. Tell the user.
- `several parallel commits last changed PATH`: stderr lists the commits. Ask the user which one to see, then give its parent: `--rev ID-` in jj, `--rev ID^` in git. Copy the ID from the list with its number, for example `xyzkmnop/0`, which names one copy of a divergent change.
- `the shallow clone has no history before commit ID`: git does not hold the last change. Ask the user before you run `git fetch --unshallow`, because it downloads the full history.

## Commands of jj that start triad

For the commands of git, see [git.md](git.md).

`triad-merge install --jj` makes triad the merge editor of jj, and adds the tool `triad`. It writes to the jj configuration of the user, so ask first. After that, the user can run these commands. They open a window without your proposal:

- `jj resolve` for conflicts of two sides.
- `jj diff --tool triad --from A --to B` for two revisions.
- `jj split`, `jj squash -i`, `jj restore -i` and `jj diffedit` with `--tool triad`, to keep or drop files, changes and lines.

If you have a proposal, use the commands of § Find the command.

## Mistakes to prevent

| Mistake | Correct |
|---|---|
| `jj resolve` for a conflict of three or more sides | `triad-merge resolve PATH` |
| A `jj` command while a window is open | Wait until the command ends |
| An old token after a write or a file edit | List again |
| Line numbers of the marker file in a merge command | The region index of `--inspect` |
| `--to` with a range of the list as it is | Add 1 to the start. The end stays the same |
| A resolution of an inherited conflict first | Resolve its `origin` first |
| Exit code 1 of a list read as an error | Read stdout: the list is there |

## References

The [JSON schema](https://github.com/lookbusy1344/triad-merge/blob/main/docs/json-schema.md) defines the merge commands and the JSON of `inspect` and `diff --inspect`. The [specification](https://github.com/lookbusy1344/triad-merge/blob/main/docs/SPEC.md) §7.5.7 defines the JSON of `converge`. The [user guide](https://github.com/lookbusy1344/triad-merge/blob/main/docs/USER-GUIDE.md) §6 gives all commands for scripts and agents.
