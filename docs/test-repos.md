# Test repositories

Some scripts build disposable jj repositories for tests of triad by hand. A different script does end-to-end checks of the jj-enabled commands of triad in them. Each repository has the default layout of jj. The identity, timestamps and change IDs are fixed, so each run gives the same commit and change IDs. The scripts ignore the jj config of the user. They must have `jj` on `PATH`.

| Script | Builds or checks |
|---|---|
| `script/gen-conflict-repo [dest]` | A merge with conflicts in two Rust files in the working copy (`fixtures/conflict-repo/README.md`) |
| `script/gen-jj-repo SCENARIO [dest]` | One repository for each feature: `stack`, `sides`, `history`, `absorb`, `absorb-functions`, `dirs`, `split`, `split-functions` |
| `script/test-jj-repos [SCENARIO...]` | Builds each `gen-jj-repo` scenario in a temporary directory and runs the triad commands in it |

Each generator prints the path of the new repository. Without `dest`, the path is in `$TMPDIR`. The generator fails when jj does not see the state that the generator must build. The repositories stay until you delete them (`docs/residue.md`).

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

`jj diff --tool triad`, `jj split --tool triad` and the other jj commands that take `--tool triad` operate only after you run `triad-merge install --jj` one time. This command writes to your jj user config. To keep your config unchanged, first set `JJ_CONFIG` to a scratch file, as `docs/human-testing.md` §0 does.

| Scenario | What it holds | Try |
|---|---|---|
| `stack` | A stack of commits with conflicts. Later commits inherit the earlier conflicts. `stack-2` adds its own conflict next to the inherited one in the same file. `stack-3` adds one in a different file | `triad-merge stack`. `triad-merge resolve a.txt -r stack-1`, with `--headless --dry-run` to change nothing |
| `sides` | A three-sided conflict in the working copy | `triad-merge resolve s.txt`: one pane for each side. The badge shows `3 of 3 sides`, then `2 of 3 sides` |
| `history` | `notes.txt` through nine operations, which include a deletion and a conflict | `triad-merge history notes.txt`. `triad-merge diff notes.txt --op OP` |
| `absorb` | Working-copy fixes over commits A, B and C, on an immutable `base` | `triad-merge absorb`: hunks go to A or B, or stay. A hunk stays if `base` wrote the lines, if it is a new file, or if it causes a conflict in A |
| `absorb-functions` | The same over a small Python project: whole functions rewritten, one added and one deleted | `triad-merge absorb`: seven hunks of up to 10 lines on each side and one new file. Three of them stay |
| `dirs` | The change of the directory demo: `base` holds `fixtures/demo/dirs/left`, and the working copy holds `right` | `triad-merge diff`. `jj diff --tool triad` after `triad-merge install --jj` |
| `split` | One change with no description, to six files: separate changes in one file, an added file, a deleted file, a binary file, and an executable bit | `jj split --tool triad -m first`. `jj squash -i --tool triad` |
| `split-functions` | One change with no description, to a small Python project: a parser rewrite mixed with discount text, a table layout and a new command line file | `jj split --tool triad -m "Validate invoice rows"`. `triad-merge split` |

`test-jj-repos` must have the jj release that jj-lib is pinned to. It takes about 7 s.

## gen-jj-repo scenarios

Bookmarks name all commits other than `@`. In each repository, `jj log` shows the history below.

### stack: conflicts across a stack

```
@           (no description)               a.txt, b.txt inherited
×  stack-3  Log each failed upload         changes b5: a.txt inherited, b.txt its own
×  stack-2  Retry uploads after a timeout  changes c2 and a7: a3 inherited, a7 its own
×  stack-1  Raise the request timeout      changes a3: a.txt
○  left     Lower the default limits       changes a3, a7 and b5
○  base     Add the upload client          a.txt, b.txt, c.txt
```

`stack-1` to `stack-3` were written on `base` and rebased onto `left`. Thus `stack-1` has a conflict with `left` at a3, `stack-2` at a7 in the same file, and `stack-3` at b5. Try these:

- `triad-merge stack`: the window lists the four commits, newest first, as `jj log` shows them. `(inherited)` marks each path that also has a conflict in a parent.
  - Open `a.txt` under `stack-2`. The a3 conflict shows in grey with an `inherited` pill. The a7 conflict shows in the side colours.
  - Open `a.txt` under `stack-1`, pick left and use Preview Save. `stack-2` keeps only its own a7 conflict in `a.txt`. `stack-3` and `@` keep `a.txt` and `b.txt`. No descendant changes its paths with conflicts, so Save & Exit saves without a question.
  - Then resolve the a7 conflict under `stack-2`. That save removes the conflict in `a.txt` from `stack-3` and `@`, so it asks first.
- `triad-merge resolve a.txt -r stack-1`: the same from the command line.
- `triad-merge resolve a.txt -r stack-1 --headless --dry-run`: changes nothing.
- After each write, run `jj log`, `jj op log` and `jj st`. jj reads what triad wrote without an error, and `jj undo` reverts it.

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

Line s2 is different on all three sides. Line s7 is different on `one` and `two`. `three` keeps base, so jj cancels that side. Try `triad-merge resolve s.txt`. It shows one top pane for each side. The conflict badge shows `3 of 3 sides` on the first conflict and `2 of 3 sides` on the second.

### history: one file across the operation log

`notes.txt` goes through these states in the working-copy commit, oldest first. A jj command makes a snapshot of each step.

1. Absent.
2. `v1`, committed as `one`.
3. `v2`.
4. `v3`.
5. Deleted.
6. `v4`, committed as `four`.
7. `v1` again, when `@` moves onto `one`.
8. `other`, committed as `other`.
9. A conflict, when `@` becomes the merge of `four` and `other`.

Try these:

- `triad-merge history notes.txt`: nine versions, newest first. The deletion and the start have the mark `(absent)`, and the merge has `(conflict)`. Click `v2` to see its change. Open it against the working copy with its compare button or Space, and copy a line back.
- `triad-merge diff notes.txt --op OP`, with an ID from `history --list`.

### absorb: working-copy fixes over a stack

```
@        (no description)                  fixes in f.txt, new.txt added
○  C     Report the line of a parse error  changes f13
○  B     Skip blank lines                  changes f9
○  A     Parse quoted values               changes f3, f6 and f12
◆  base  Add the config parser             f.txt, lines f1 to f14; immutable
```

The config of the repository makes `base` immutable (`revset-aliases."immutable_heads()"`). The working copy changes f1, f3, f6, f9 and f12, and adds `new.txt`. Try `triad-merge absorb`:

| Hunk | Goes | Why |
|---|---|---|
| f1 | stays | `base` wrote it, and `base` is outside `--into` (`mutable()`) |
| f3, f6 | `A` | `A` wrote them |
| f9 | `B` | `B` wrote it |
| f12 | stays: it causes a conflict in `A` | `C` changed f13, next to it |
| `new.txt` | stays, listed as change 6 | A whole path goes only into a new commit |

Send f12 to `A` and take Done. `A` and its descendants then hold a conflict, and the report names them.

### absorb-functions: whole functions over a stack

```
@        (no description)                  functions fixed in three files, cli.py added
○  C     Print an invoice with its totals  adds report.py, changes parse_row's last line
○  B     Discount large quantities         adds discounts.py
○  A     Parse the rows of an invoice      adds is_comment, parse_amount and parse_row
◆  base  Read and write invoices           parser.py: read_rows and write_rows; immutable
```

The files come from `fixtures/demo/absorb`. It has one directory for each commit, and `fixes` for the working copy. Try `triad-merge absorb`:

| Hunk | Function | Goes | Why |
|---|---|---|---|
| 1 | `cli.py`, added | stays | A whole path goes only into a new commit |
| 2 | `discount_rate`, rewritten | `B` | `B` wrote it |
| 3 | `describe_discount`, added at the end of the file | `B` | `B` wrote the line before it |
| 4 | `read_rows`, rewritten | stays | `base` wrote it, and `base` is immutable |
| 5 | `is_comment`, deleted | `A` | `A` wrote it |
| 6 | `parse_amount`, rewritten | `A` | `A` wrote it |
| 7 | `parse_row`, rewritten | stays: it causes a conflict in `A` | `C` changed its last line, next to the hunk |
| 8 | `render`, rewritten | `C` | `C` wrote it |

Take Done with the list as it is. The window closes and no commit has a conflict. Then send hunk 7 to `A` and take Done. The window stays open with a warning, and Undo puts all hunks back.

### dirs: changed files against a commit

```
@        (no description)           fixtures/demo/dirs/right
○  base  the demo's left directory  fixtures/demo/dirs/left
```

The working copy holds twelve changes. Two of them are renames and one is a copy. `fixtures/demo/README.md` lists each change. `jj diff --summary` names the same renames and copy as triad. Try these:

- `triad-merge diff`: the directory window, against `@-`. Open `invoice/io/parser.py`. The left side is `invoice/parser.py` at `@-`, read-only. Copy a line to the right, save and close. The list shows again, read again after a snapshot.
- `jj diff --tool triad`: the dir mode of jj gives two directories of the changed files. The same list opens.

### split: one change to divide

```
@        (no description)       six files changed
○  base  Add the upload client  a.txt, c.txt, e.txt, image.bin, run.sh, same.txt
```

| File | Change | What there is to choose |
|---|---|---|
| `a.txt` | a3, and a8 with a9 | Two changes. The second change has two lines |
| `c.txt` | Deleted | The deletion. If you drop it, the file stays |
| `e.txt` | e2 | One change |
| `image.bin` | Different bytes | The whole file: Parent or Change |
| `new.txt` | Added, n1 to n3 | Each line. If you drop all lines, the file is not added |
| `run.sh` | Line 2, and the executable bit | The line and the bit, each separately |

All changes start as kept. Try these. After each one, use `jj undo` to start again.

- `jj split --tool triad -m first`: one window lists the six files. In `a.txt`, drop a3 with its circle, and `a9 new` with its line number. The status bar shows `1 of 2 changes kept`. Save & Exit. `jj diff -r @-` holds what you kept, and `jj diff` holds the rest. `docs/human-testing.md` §16 gives a full selection and its result.
- `jj split --tool triad -m first a.txt e.txt`: the window lists only those two files.
- `jj squash -i --tool triad`: what you keep moves into `base`.
- Cancel the window. jj reports that the tool failed, and changes nothing.

In a jj repository, `triad-merge stage`, `unstage` and `discard` exit with 3. They name the jj command to use.

### split-functions: two tasks in one change

```
@        (no description)                  four files changed
○  base  Print an invoice with its totals  the invoice project
```

| File | Change | Task |
|---|---|---|
| `invoice/parser.py` | `read_rows`, `parse_amount` and `parse_row` rewritten, `is_comment` deleted | Input checks |
| `invoice/discounts.py` | `discount_rate` rewritten, `describe_discount` added | Output |
| `invoice/report.py` | `render` rewritten | Output |
| `invoice/cli.py` | Added | Output |

`jj split --tool triad -m "Validate invoice rows"`: keep `invoice/parser.py`, and drop the other three files with their circles. Save & Exit. `jj diff -r @-` holds the parser, and `jj diff` holds the rest.

## What test-jj-repos checks

The expected output comes from the design of each scenario, written by hand. Change and commit IDs come from jj, by bookmark. The jj CLI reads each write. The script must have a built binary (`cargo build --workspace`) and the jj release that jj-lib is pinned to. It refuses all other jj releases. `script/checks` runs it on a full run. It also runs it when `gen-jj-repo`, `fixtures/demo/dirs` or `fixtures/demo/absorb` changes. It takes about 7 s.

| Scenario | Checks |
|---|---|
| stack | `stack --list` text and exit 1. `resolve a.txt -r stack-1` with a pick of left, as a dry run and as a write. It checks the report and exit 0, and that a dry run changes nothing. After the write, it checks the conflicts of each commit and the text of `stack-1`. It checks that `@` keeps its change, that there is one head, and one operation, `resolve a.txt in CHANGE in triad` (spec §7.5.1) |
| sides | A headless save exits 1 and writes the snapshot-style markers of jj, with sides and bases in sequence (spec §4.4). jj reads them as the same conflict. Thus `@` keeps its commit and jj writes no operation (spec §7.4) |
| history | `history --list` gives nine versions in sequence with their marks. At each listed operation, jj shows the text that the list gives |
| absorb | `absorb --list` text, and `--apply`: the report, the text of `A` and `B`, what `@` keeps, no commit with a conflict, one operation, `absorb in triad` |
| absorb-functions | `absorb --list` text, and `--apply`: the files of `B` and `C`, the functions that `A` holds, what `@` keeps, no commit with a conflict |
| dirs | `diff --inspect` text and exit 1, with and without `--rev base`. The renames and the copy that `jj diff --summary` names. `jj diff --tool` in dir mode, with `diff --inspect` of triad as the tool, prints the same list |
| split | `jj split --tool` with `edit --headless` of triad as the tool. A selection that triad refuses stops jj: `@` keeps its commit and jj writes no operation. A selection that drops a change, an added line, a deletion, a binary file and a line of a new file. It checks the files and text of each commit, the executable bit in the first commit, and that the tree of `@` is the same as before the split |
| prefixes | The `stack` scenario with 20 more commits that `jj log` does not show. `evolog -r` takes each change prefix and commit prefix that `jj log` highlights. It exits 3 when the prefix is one character shorter |

The Rust tests cover the same features through jj-lib, case by case (`DESIGN.md` part I). These scripts also cover the built binary, its argument parser and report text, and how the jj CLI reads the result.
