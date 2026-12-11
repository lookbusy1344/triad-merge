# Test repositories

Scripts that build disposable jj repositories to try triad in by hand, and a script that checks triad's jj-enabled commands in them end to end. Each repository takes jj's default layout. Identity, timestamps and change IDs are fixed, so every run gives the same commit and change IDs. The scripts ignore the user's jj config and need `jj` on `PATH`.

| Script | Builds or checks |
|---|---|
| `script/gen-conflict-repo [dest]` | A merge with conflicts in two Rust files in the working copy (`fixtures/conflict-repo/README.md`) |
| `script/gen-jj-repo SCENARIO [dest]` | One repository per feature: `stack`, `sides`, `history`, `absorb`, `absorb-functions`, `dirs`, `split` |
| `script/test-jj-repos [SCENARIO...]` | Builds each `gen-jj-repo` scenario in a temporary directory and runs triad's commands in it |

Each generator prints the new repository's path, under `$TMPDIR` without `dest`, and fails when jj does not see the state it meant to build. The repositories stay until you delete them (`docs/residue.md`).

## Quick start

```sh
# from the repo root
cargo build --workspace
export PATH="$PWD/target/debug:$PATH"
script/test-jj-repos                 # check every scenario
script/test-jj-repos split           # or only those named
script/gen-jj-repo --help            # list the scenarios
cd "$(script/gen-jj-repo stack)"     # build one and enter it
```

`jj diff --tool triad`, `jj split --tool triad` and jj's other commands that take `--tool triad` need `triad-merge install --jj` once. It writes to your jj user config; set `JJ_CONFIG` to a scratch file first to leave that alone, as `docs/human-testing.md` §0 does.

| Scenario | What it holds | Try |
|---|---|---|
| `stack` | A stack of conflicted commits; later commits inherit the earlier conflicts, `stack-2` adds its own beside the inherited one in the same file, and `stack-3` adds one in another file | `triad-merge stack`; `triad-merge resolve a.txt -r stack-1`, with `--headless --dry-run` to change nothing |
| `sides` | A three-sided conflict in the working copy | `triad-merge resolve s.txt`: one pane per side; the badge shows `3 of 3 sides`, then `2 of 3 sides` |
| `history` | `notes.txt` across nine operations, a deletion and a conflict among them | `triad-merge history notes.txt`; `triad-merge diff notes.txt --op OP` |
| `absorb` | Working-copy fixes over commits A, B and C, on an immutable `base` | `triad-merge absorb`: hunks go to A or B, or stay: `base` wrote the lines, a new file, or it would conflict in A |
| `absorb-functions` | The same over a small Python project: whole functions rewritten, one added and one deleted | `triad-merge absorb`: seven hunks of up to 10 lines a side, two of which stay |
| `dirs` | The directory demo's change: `base` holds `fixtures/demo/dirs/left`, the working copy `right` | `triad-merge diff`; `jj diff --tool triad` after `triad-merge install --jj` |
| `split` | One undescribed change to six files: separate changes in one file, an added, a deleted and a binary file, and an executable bit | `jj split --tool triad -m first`; `jj squash -i --tool triad` |

`test-jj-repos` needs the jj release that jj-lib is pinned to, and takes about 7 s.

## gen-jj-repo scenarios

Bookmarks name every commit but `@`. In each repository, `jj log` shows the history below.

### stack: conflicts across a stack

```
@           (no description)               a.txt, b.txt inherited
×  stack-3  Log each failed upload         changes b5: a.txt inherited, b.txt its own
×  stack-2  Retry uploads after a timeout  changes c2 and a7: a3 inherited, a7 its own
×  stack-1  Raise the request timeout      changes a3: a.txt
○  left     Lower the default limits       changes a3, a7 and b5
○  base     Add the upload client          a.txt, b.txt, c.txt
```

`stack-1` to `stack-3` were written on `base` and rebased onto `left`, so `stack-1` conflicts with `left` at a3, `stack-2` at a7 in the same file, and `stack-3` at b5. Try:

- `triad-merge stack`: the window lists the four commits, newest first as `jj log` shows them, with `(inherited)` on each path a parent holds conflicted too. Open `a.txt` under `stack-2`: the a3 conflict shows greyed with an `inherited` pill, the a7 conflict in the side colours. Open `a.txt` under `stack-1`, pick left and use Preview Save: `stack-2` keeps only its own a7 conflict in `a.txt`, and `stack-3` and `@` keep `a.txt` and `b.txt`. No descendant's conflicted paths change, so Save & Exit saves without asking. Resolve the a7 conflict under `stack-2` next: that save clears `a.txt` from `stack-3` and `@`, so it asks first.
- `triad-merge resolve a.txt -r stack-1`: the same from the command line.
- `triad-merge resolve a.txt -r stack-1 --headless --dry-run`: changes nothing.
- After each write, `jj log`, `jj op log` and `jj st`: jj reads what triad wrote without complaint, and `jj undo` reverts it.

### sides: a three-sided conflict

```
@      Merge the pricing branches          s.txt, 3-sided conflict
├─┬─╮
│ │ ○  three  Drop discontinued products   changes s2
│ ○ │  two    Include VAT in prices        changes s2 and s7
○ │ │  one    Round prices to whole pence  changes s2 and s7
├─┴─╯
○  base  Add the price list                s.txt, lines s1 to s9
```

Line s2 differs on all three sides. Line s7 differs on `one` and `two`; `three` keeps base, so jj cancels that side. Try `triad-merge resolve s.txt`: one top pane per side, and a conflict badge of `3 of 3 sides` on the first conflict and `2 of 3 sides` on the second.

### history: one file across the operation log

`notes.txt` goes through these states in the working-copy commit, oldest first, each step snapshotted by a jj command: absent; `v1`, committed as `one`; `v2`; `v3`; deleted; `v4`, committed as `four`; `v1` again, as `@` moves onto `one`; `other`, committed as `other`; conflicted, as `@` becomes the merge of `four` and `other`. Try:

- `triad-merge history notes.txt`: nine versions, newest first, the deletion and the start marked `(absent)` and the merge `(conflict)`. Click `v2` to see what it changed; open it against the working copy with Compare with Current or Space and copy a line back.
- `triad-merge diff notes.txt --op OP`, with an ID from `history --list`.

### absorb: working-copy fixes over a stack

```
@        (no description)                  fixes in f.txt, new.txt added
○  C     Report the line of a parse error  changes f13
○  B     Skip blank lines                  changes f9
○  A     Parse quoted values               changes f3, f6 and f12
◆  base  Add the config parser             f.txt, lines f1 to f14; immutable
```

The repository's config makes `base` immutable (`revset-aliases."immutable_heads()"`). The working copy changes f1, f3, f6, f9 and f12, and adds `new.txt`. Try `triad-merge absorb`:

| Hunk | Goes | Why |
|---|---|---|
| f1 | stays | `base` wrote it, and `base` is outside `--into` (`mutable()`) |
| f3, f6 | `A` | `A` wrote them |
| f9 | `B` | `B` wrote it |
| f12 | stays: would conflict in `A` | `C` changed f13, next to it |
| `new.txt` | stays, unlisted | New files stay |

Send f12 to `A` anyway and Apply: `A` and its descendants then hold a conflict, and the report names them.

### absorb-functions: whole functions over a stack

```
@        (no description)                  functions fixed in three files, cli.py added
○  C     Print an invoice with its totals  adds report.py, changes parse_row's last line
○  B     Discount large quantities         adds discounts.py
○  A     Parse the rows of an invoice      adds is_comment, parse_amount and parse_row
◆  base  Read and write invoices           parser.py: read_rows and write_rows; immutable
```

The files come from `fixtures/demo/absorb`, one directory for each commit and `fixes` for the working copy. Try `triad-merge absorb`:

| Hunk | Function | Goes | Why |
|---|---|---|---|
| 1 | `discount_rate`, rewritten | `B` | `B` wrote it |
| 2 | `describe_discount`, added at the end of the file | `B` | `B` wrote the line before it |
| 3 | `read_rows`, rewritten | stays | `base` wrote it, and `base` is immutable |
| 4 | `is_comment`, deleted | `A` | `A` wrote it |
| 5 | `parse_amount`, rewritten | `A` | `A` wrote it |
| 6 | `parse_row`, rewritten | stays: would conflict in `A` | `C` changed its last line, next to the hunk |
| 7 | `render`, rewritten | `C` | `C` wrote it |
| | `cli.py` | stays, unlisted | New files stay |

Apply as listed: the window closes and no commit conflicts. Send hunk 6 to `A` instead and Apply: the window stays with a warning, and Undo puts every hunk back.

### dirs: changed files against a commit

```
@        (no description)           fixtures/demo/dirs/right
○  base  the demo's left directory  fixtures/demo/dirs/left
```

The working copy holds twelve changes, two of them renames and one a copy; `fixtures/demo/README.md` lists each. `jj diff --summary` names the same renames and copy as triad. Try:

- `triad-merge diff`: the directory window, against `@-`. Open `invoice/io/parser.py`: `invoice/parser.py` at `@-` on the left, read-only. Copy a line across, save and close: the list comes back, read again after a snapshot.
- `jj diff --tool triad`: jj's dir mode passes two directories of the changed files; the same list opens.

### split: one change to divide

```
@        (no description)       six files changed
○  base  Add the upload client  a.txt, c.txt, e.txt, image.bin, run.sh, same.txt
```

| File | Change | What there is to choose |
|---|---|---|
| `a.txt` | a3; a8 and a9 | Two changes, the second of two lines |
| `c.txt` | Deleted | The deletion; dropped, the file comes back |
| `e.txt` | e2 | One change |
| `image.bin` | Other bytes | The whole file: Parent or Change |
| `new.txt` | Added, n1 to n3 | Each line; with all dropped, the file is left out |
| `run.sh` | Line 2, and the executable bit | The line and the bit, each on its own |

Every change starts kept. Try, with `jj undo` after each to start again:

- `jj split --tool triad -m first`: one window lists the six files. In `a.txt`, drop a3 with its circle and `a9 new` with its line number; the status bar says `1 of 2 changes kept`. Save & Exit. `jj diff -r @-` holds what you kept and `jj diff` the rest. `docs/human-testing.md` §16 gives a full selection and its result.
- `jj split --tool triad -m first a.txt e.txt`: the window lists those two alone.
- `jj squash -i --tool triad`: what you keep moves into `base`.
- Cancel the window: jj reports that the tool failed and changes nothing.

In a jj repository `triad-merge stage`, `unstage` and `discard` exit with 3 and name the jj command to use.

## What test-jj-repos checks

Expected output comes from each scenario's design, written by hand; change and commit IDs come from jj, by bookmark. jj's CLI reads back every write. The script needs a built binary (`cargo build --workspace`) and the jj release that jj-lib is pinned to, and refuses any other. `script/checks` runs it on a full run and when `gen-jj-repo`, the script `fixtures/demo/dirs` or `fixtures/demo/absorb` changes. It takes about 7 s.

| Scenario | Checks |
|---|---|
| stack | `stack --list` text and exit 1. `resolve a.txt -r stack-1` with a pick of left, as a dry run and as a write: the report, exit 0, a dry run changes nothing, each commit's conflicts after the write, `stack-1`'s text, `@` keeps its change, one head, and one operation, `resolve a.txt in CHANGE in triad` (spec §7.5.1) |
| sides | A headless save exits 1 and writes jj's snapshot-style markers, sides and bases in turn (spec §4.4); jj reads them back as the same conflict, so `@` keeps its commit and no operation is written (spec §7.4) |
| history | `history --list` gives nine versions in order with their marks; jj, at each listed operation, shows the text the list implies |
| absorb | `absorb --list` text, and `--apply`: the report, the text of `A` and `B`, what `@` keeps, no conflicted commit, one operation, `absorb in triad` |
| absorb-functions | `absorb --list` text, and `--apply`: the files of `B` and `C`, the functions `A` holds, what `@` keeps, no conflicted commit |
| dirs | `diff --inspect` text and exit 1, with and without `--rev base`; the renames and copy `jj diff --summary` names; `jj diff --tool` in dir mode with triad's `diff --inspect` as the tool prints the same list |
| split | `jj split --tool` with triad's `edit --headless` as the tool. A selection triad refuses stops jj: `@` keeps its commit and no operation is written. A selection that drops a change, an added line, a deletion, a binary file and a line of a new file: the files and text of each commit, the executable bit in the first, and `@`'s tree as it was before the split |
| prefixes | The `stack` scenario with 20 more commits outside `jj log`'s: `evolog -r` takes each change and commit prefix `jj log` highlights, and exits 3 on one character fewer |

The Rust tests cover the same features through jj-lib, case by case (`DESIGN.md` part I). These scripts add the built binary, its argument parsing and report text, and jj's own CLI reading the result.
