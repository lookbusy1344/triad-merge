# Human testing

This is a script for tests of triad by hand. It starts with plain diff and merge, then each jj feature. It ends with stacks, absorb and the split of a change. Each step gives the commands, the output that they print, and what the window shows. If the output of a step is different from this page, the step fails. Record the step number and what you saw.

Each printed result below is real output from the fixtures and the scenario repositories. Window behaviour follows `docs/USER-GUIDE.md`. git is not in the scope of this page. `docs/release-checklist.md` covers it.

Keys are macOS keys. On Linux and Windows, ⌘ is Ctrl and ⌥ is Alt.

## Contents

0. [Set up](#0-set-up)
1. [Diff two files](#1-diff-two-files)
2. [Merge three files](#2-merge-three-files)
3. [Unusual characters](#3-unusual-characters)
4. [Moved and duplicated blocks](#4-moved-and-duplicated-blocks)
5. [Diff two directories](#5-diff-two-directories)
6. [jj and git merge rules](#6-jj-and-git-merge-rules)
7. [Resolve conflicts in the jj working copy](#7-resolve-conflicts-in-the-jj-working-copy)
8. [Resolve from `jj resolve`](#8-resolve-from-jj-resolve)
9. [Diff the jj working copy](#9-diff-the-jj-working-copy)
10. [A three-sided conflict](#10-a-three-sided-conflict)
11. [File history from the operation log](#11-file-history-from-the-operation-log)
12. [Compare a change with an earlier version](#12-compare-a-change-with-an-earlier-version)
13. [Reuse an earlier resolution](#13-reuse-an-earlier-resolution)
14. [Conflicts across a stack](#14-conflicts-across-a-stack)
15. [Absorb](#15-absorb)
16. [Split a change](#16-split-a-change)
17. [Clean up](#17-clean-up)

## 0. Set up

This page must have `jj` 0.48.0, the release that jj-lib is pinned to, on `PATH`. Run all commands of this page in one shell. The variables go from step to step.

```sh
cd path/to/triad-merge          # the repository root
jj --version                    # jj 0.48.0
cargo build --workspace

export TRIAD_ROOT=$PWD
export PATH="$TRIAD_ROOT/target/debug:$PATH"
export TEST=$(mktemp -d "${TMPDIR:-/tmp}/triad-human.XXXXXX")

# A jj config and a triad config of their own, so neither your settings nor
# `install` touch your real ones.
export JJ_CONFIG=$TEST/jj-config.toml
export TRIAD_CONFIG=$TEST/config.triad
cat >"$JJ_CONFIG" <<'EOF'
[user]
name = "triad Tester"
email = "tester@example.invalid"
[ui]
paginate = "never"
EOF

triad-merge install --jj
```

`install` prints `triad-merge: installed in …/jj-config.toml` and a hint about `--diff-editor`, and adds to that file:

```toml
[ui]
merge-editor = "triad"

[merge-tools.triad]
program = "…/target/debug/triad-merge"
merge-args = ["$base", "$left", "$right", "-o", "$output", "--title", "$path", "--marker-length", "$marker_length", "--merge-semantics", "jj"]
merge-tool-edits-conflict-markers = true
merge-conflict-exit-codes = [1]
conflict-marker-style = "git"
diff-args = ["diff", "$left", "$right"]
diff-invocation-mode = "dir"
diff-do-chdir = false
edit-args = ["edit", "$left", "$right", "$output"]
edit-invocation-mode = "dir"
```

The scenario repositories come from `script/gen-jj-repo` and `script/gen-conflict-repo`. Their commits carry the author `fixture@example.invalid` and fixed change and commit IDs, so the IDs on this page match yours. Two kinds of ID differ per run: operation IDs, and the commit IDs and timestamps of commits rewritten during a test. Steps that use an operation ID read it from the output of triad.

`echo $?` after a command prints its exit code. triad's codes: 0 done or resolved, 1 conflicts left or files differ, 2 cancelled, 3 error.

## 1. Diff two files

### 1.1 Equal files

```sh
cd "$TRIAD_ROOT"
triad-merge diff --inspect fixtures/demo/base.txt fixtures/demo/base.txt; echo $?
```

```
unchanged left 0..980 right 0..980
changes: 0
0
```

Ranges count lines from 0, end excluded.

### 1.2 A moved block

`moved_base.py` is a 70-line module of four-line functions. `moved_left.py` moves four of them: `parse_header`, `tax_rate`, `round_cents` and `apply_discount`.

```sh
cp fixtures/demo/moved_{base,left}.py "$TEST/"
triad-merge diff --inspect "$TEST"/moved_{base,left}.py; echo $?
```

```
unchanged left 0..6 right 0..6
changed left 6..10 right 6..6
unchanged left 10..14 right 6..10
changed left 14..18 right 10..10
unchanged left 18..22 right 10..14
changed left 22..26 right 14..14
unchanged left 26..30 right 14..18
changed left 30..34 right 18..18
unchanged left 34..46 right 18..30
changed left 46..46 right 30..38
unchanged left 46..50 right 38..42
changed left 50..50 right 42..46
unchanged left 50..54 right 46..50
changed left 54..54 right 50..54
unchanged left 54..58 right 54..58
changed left 58..58 right 58..62
unchanged left 58..70 right 62..74
move from 1 left 6..10 to 15 right 58..62
move from 3 left 14..18 to 9 right 30..34
move from 5 left 22..26 to 11 right 42..46
move from 7 left 30..34 to 13 right 50..54
changes: 8
1
```

`move from 1 left 6..10 to 15 right 58..62` is `parse_header`. Base lines 7–10 (1-based) go to right lines 59–62, after `close_file`. Region 9, `left 46..46 right 30..38`, is the new `clamp` and the moved `tax_rate`. Only the four lines of `tax_rate` are a move.

Open the window on the copies, so saves leave the fixtures alone:

```sh
triad-merge diff "$TEST"/moved_{base,left}.py
```

- [ ] Two panes, aligned. The status bar starts `no repo · 8 differences`.
- [ ] `parse_header` (left lines 7–10) is teal, with an `M` and a pill `R59 →`. The right copy at lines 59–62 is teal with a pill back to `L7`.
- [ ] Click the pill: the view jumps to the other end. ⇧⌘M with the caret in the block does the same.
- [ ] Copy a block from left to right with the arrow, then ⌘Z: the right pane goes back. Each side has its own undo.
- [ ] Type in the right pane and press ⌘S: `$TEST/moved_left.py` holds the edit and the window stays open.
- [ ] ⌘W closes the window.

## 2. Merge three files

`fixtures/demo/base.txt` is a 980-line Rust source. Left and right each change about 30% of it.

### 2.1 The regions

```sh
cd "$TRIAD_ROOT"
triad-merge inspect fixtures/demo/{base,left,right}.txt > "$TEST/demo-inspect.txt"; echo $?
awk '{print $1}' "$TEST/demo-inspect.txt" | sort | uniq -c
tail -1 "$TEST/demo-inspect.txt"
```

```
1
  15 both-same
  20 conflict
   1 conflicts:
  50 left-only
  52 right-only
 138 unchanged
conflicts: 20
```

The first lines of the inspect output:

```
unchanged base 0..3 left 0..3 right 0..3
left-only base 3..8 left 3..8 right 3..8
unchanged base 8..15 left 8..15 right 8..15
conflict base 15..15 left 15..16 right 15..16
unchanged base 15..19 left 16..20 right 16..20
```

### 2.2 The automatic merge, without a window

```sh
triad-merge --headless fixtures/demo/{base,left,right}.txt -o "$TEST/demo-merged.txt"; echo $?
grep -c '^<<<<<<<' "$TEST/demo-merged.txt"
sed -n '15,22p' "$TEST/demo-merged.txt"
```

```
1
20
/// Side index of left in a three-way merge.
<<<<<<<
// Checked against git merge-file.
|||||||
=======
tracing::trace!("right path");
>>>>>>>
pub const LEFT: usize = 0;
```

Both sides insert a line after line 15, so the base section is empty. Outside a repository triad writes markers as `git merge-file` does.

### 2.3 Reference results

Two headless runs that take one side in every conflict, to compare against the window's saves:

```sh
echo '{"PickAll":{"scope":"Unresolved","sources":[{"Side":0}]}}' > "$TEST/all-left.jsonl"
echo '{"PickAll":{"scope":"Unresolved","sources":[{"Side":1}]}}' > "$TEST/all-right.jsonl"
triad-merge --headless fixtures/demo/{base,left,right}.txt -o "$TEST/ref-left.txt" --commands "$TEST/all-left.jsonl"; echo $?
triad-merge --headless fixtures/demo/{base,left,right}.txt -o "$TEST/ref-right.txt" --commands "$TEST/all-right.jsonl"; echo $?
wc -l < "$TEST/ref-left.txt"; wc -l < "$TEST/ref-right.txt"
```

```
0
0
     938
     951
```

### 2.4 The merge window

```sh
triad-merge fixtures/demo/{base,left,right}.txt "$TEST/window-left.txt"; echo $?
```

- [ ] Left and right are next to each other. The result is below them.
- [ ] The status bar reads `no repo · git merge · 137 differences · 20 conflicts · 20 unresolved · UTF-8 · LF · whitespace significant`.
- [ ] ⌘] goes to the first conflict, result line 16. The badge reads `Conflict 1 of 20 · 20 unresolved`. Left shows `// Checked against git merge-file.`, right `tracing::trace!("right path");`.
- [ ] The conflict's first row carries `◐` targets: both sides previewed, none picked.
- [ ] ⌘1 picks left: the target changes to `●`, the result holds the left line, and the badge changes to `19 unresolved`. ⌘Z cancels the pick. ⇧⌘Z does it again.
- [ ] ⌘4 takes left, then right. ⌘5 takes right, then left. ⌘0 clears the pick.
- [ ] ⌘B shows the base pane. ⌘U folds the unchanged regions. ⌘L 500 goes to line 500.
- [ ] Click a mark on the ruler at the right: the view goes there.
- [ ] Use the toolbar to take left for every conflict left. The status bar reads `0 unresolved`. Press ⌘Q to save and exit. The shell prints `0`.

```sh
cmp "$TEST/window-left.txt" "$TEST/ref-left.txt" && echo same
```

```
same
```

Repeat with the toolbar's right side into `$TEST/window-right.txt` and compare with `ref-right.txt`.

- [ ] Open the merge again, pick left in one conflict and close with ⌘W. A prompt offers Discard, which writes nothing. Choose it. The shell prints `2` and the output file is not written.
- [ ] A later run on the same files can ask `Restore the previous session?`. Restore gives the picks back. Start Over drops them.
- [ ] Open again, resolve two conflicts, press ⇧⌘S and save a copy to `$TEST/copy.txt`. The status bar says `Copy saved with 18 conflicts` and the merge stays open.

## 3. Unusual characters

`unusual_base.py` is a 15-line Python module with CRLF line endings. Line 4 of each file, with invisible characters written as escapes:

```
base:  '    if access_level != "user":  # Check if admin\r\n'
left:  '    if access_level != "none‮ ⁦# Check if admin⁩ ⁦":\r\n'
right: '    if access_level　!= "user":  # Check if admin\r\n'
```

Left hides a Trojan Source trick: a right-to-left override and isolates move the comment, so the string reads as `"user"`. Left also puts a zero-width space in `is_ad​min`, and a run of tag characters after the comment of the first line. Right adds these characters:

- an ideographic space on line 4
- no-break-space indentation on line 10
- a byte order mark and a zero-width joiner on line 13
- a carriage return alone and an escape sequence on lines 14–15
- 40 zero-width spaces on its last line

```sh
cd "$TRIAD_ROOT"
triad-merge inspect fixtures/demo/unusual_{base,left,right}.py; echo $?
```

```
left-only base 0..2 left 0..2 right 0..2
unchanged base 2..3 left 2..3 right 2..3
conflict base 3..4 left 3..4 right 3..4
unchanged base 4..9 left 4..9 right 4..9
right-only base 9..10 left 9..10 right 9..10
unchanged base 10..12 left 10..12 right 10..12
right-only base 12..15 left 12..15 right 12..15
conflicts: 1
1
```

```sh
triad-merge fixtures/demo/unusual_{base,left,right}.py "$TEST/unusual-merged.py"
```

- [ ] The status bar ends `· 1 unresolved · UTF-8 · CRLF · …`. The CRLF endings draw nothing.
- [ ] Left line 4 reads in its true order: `"none`, then a grey badge `U+202E`, a space, `U+2066`, `# Check if admin`, `U+2069`, a space, `U+2066`, `":`. The comment is in the string.
- [ ] Left line 2 shows `is_ad`, a `U+200B` badge, `min`. The caret steps over the badge in one move.
- [ ] Left line 1 ends with a run of `U+E00xx` tag badges.
- [ ] Right line 4 shows the ideographic space on grey. The four no-break spaces of right line 10 are shaded grey.
- [ ] Right line 13 shows `U+FEFF` and `U+200D` badges. Line 14 shows a `U+000D` badge in the middle of the line. Line 15 shows `U+001B` before `[2J`.
- [ ] The last line's 40 `U+200B` badges wrap in a narrow result pane.
- [ ] Cancel with ⌘W.

The diff window shows the same badges:

```sh
triad-merge diff --inspect fixtures/demo/unusual_{left,right}.py; echo $?
```

```
changed left 0..2 right 0..2
unchanged left 2..3 right 2..3
changed left 3..4 right 3..4
unchanged left 4..9 right 4..9
changed left 9..10 right 9..10
unchanged left 10..12 right 10..12
changed left 12..15 right 12..15
changes: 4
1
```

### Lookalike characters

`lookalike_base.rs` is a 16-line Rust module. `script/gen-lookalike-demo` writes the three files. Left puts a Cyrillic `а` in `is_аdmin`, a minus sign in `discount` and a curly quote in the first comment. Right puts a Cyrillic `о` in `user.rоle`, an en dash in `discount`, an em dash in a string and a fullwidth `ｘ` in a name.

```sh
triad-merge fixtures/demo/lookalike_{base,left,right}.rs "$TEST/lookalike-merged.rs"
```

- [ ] Left line 2 marks the `а` of `is_аdmin` with an amber frame and fill. Right line 3 marks the `о` of `user.rоle`.
- [ ] The minus sign on left line 7 and the en dash on right line 7 are marked.
- [ ] Right line 16 marks the fullwidth `ｘ`.
- [ ] The curly quote in the comment on left line 1 and the em dash in the string on right line 12 are marked.
- [ ] The Ukrainian comment on line 10 and the string on line 15 are not marked.
- [ ] Point at the `а` on left line 2. The tooltip reads `U+0430 CYRILLIC SMALL LETTER A, not ASCII a`. Point at a mark in the result: the hover reads the same for its character.
- [ ] The result marks the same characters. Type `о` (Cyrillic) into a word of the result: a mark shows at once.
- [ ] Cancel with ⌘W.

## 4. Moved and duplicated blocks

The same 70-line module as §1.2. Each function is four lines. `script/gen-moved-demo --layout` prints the position of each function.

| Function | Left | Right | Merge shows |
|---|---|---|---|
| `parse_header` | moves it after `close_file` | leaves it | A left move |
| `format_total` | leaves it | moves it to the top | A right move |
| `round_cents` | moves it after `log_line` | the same | Taken once |
| `apply_discount` | moves it after `open_file` | moves it after `count_rows` | Taken twice: a duplicate |
| `clamp` | adds it after the moved `tax_rate` | adds it after `parse_args` | Taken twice: a duplicate |
| `tax_rate` | moves it after `write_report` | changes `0.2` to `0.25` in place | The one conflict |

```sh
cd "$TRIAD_ROOT"
triad-merge inspect fixtures/demo/moved_{base,left,right}.py > "$TEST/moved-inspect.txt"; echo $?
tail -10 "$TEST/moved-inspect.txt"
```

```
1
move left base 6..10 to 58..62
move left base 14..18 to 30..34
move left base 22..26 to 42..46
move left base 30..34 to 50..54
move right base 22..26 to 42..46
move right base 30..34 to 58..62
move right base 38..42 to 2..6
duplicate left 34..38 right 66..70
duplicate left 50..54 right 58..62
conflicts: 1
```

The headless merge holds `tax_rate` twice: the conflict at its old place, and left's moved copy after `write_report`.

```sh
triad-merge --headless fixtures/demo/moved_{base,left,right}.py -o "$TEST/moved-merged.py"; echo $?
sed -n '15,26p;43,46p' "$TEST/moved-merged.py"
```

```
1
<<<<<<<
|||||||
def tax_rate(region):
    """The tax rate for a region."""
    return RATES.get(region, 0.2)

=======
def tax_rate(region):
    """The tax rate for a region."""
    return RATES.get(region, 0.25)

>>>>>>>
def tax_rate(region):
    """The tax rate for a region."""
    return RATES.get(region, 0.2)

```

```sh
triad-merge fixtures/demo/moved_{base,left,right}.py "$TEST/moved-window.py"
```

- [ ] The status bar reads `no repo · git merge · 12 differences · 1 conflict · 2 duplicated blocks · 1 unresolved · UTF-8 · LF · …`.
- [ ] In the left pane, `parse_header` is teal at both ends, with pills such as `↓ L59` and `↑ B7`. Click a pill: the view goes to the other end. A `B` pill shows the base pane.
- [ ] In the right pane, `format_total` is teal at the top and at its old place.
- [ ] The result shows no teal: moved text carries the colour of the side it came from.
- [ ] The ruler outlines both copies of `apply_discount` and both copies of `clamp` in the conflict colour.
- [ ] Right-click a copy of `apply_discount`: the menu offers `Suggested: Drop Duplicate of Line N`, N the other copy's line. Choose it: one copy goes, the status bar shows `1 duplicated block`. ⌘Z brings it back in one step.
- [ ] Right-click the `tax_rate` conflict: the menu offers `Suggested: Carry Right's Edit to Line N`. Choose it: the moved copy takes `0.25`, the conflict resolves, the status bar shows `0 unresolved`.
- [ ] Press ⌘Q. triad saves and exits with code 0.

## 5. Diff two directories

`fixtures/demo/dirs/left` and `right` are a small Python project before and after a change.

```sh
cd "$TRIAD_ROOT"
cp -R fixtures/demo/dirs "$TEST/dirs"
triad-merge diff --inspect "$TEST"/dirs/{left,right}; echo $?
```

```
added image assets/icon.png
modified image assets/logo.png
added text docs/design.md
deleted text docs/notes.md
added text invoice/cli.py
renamed text invoice/util.py => invoice/helpers.py
renamed text invoice/parser.py => invoice/io/parser.py
copied text invoice/totals.py => invoice/summary.py
modified text invoice/totals.py
deleted text legacy.txt
added undecodable names-bad-mark.txt
added text names-latin1.txt
files: 12
1
```

`README.md` is the same on both sides and is left out.

```sh
triad-merge diff "$TEST"/dirs/{left,right}
```

- [ ] The header counts 12 files. Each row shows an icon for added, modified, deleted or moved. Hover over an icon to see the name of the change. The file name comes first, then its directory.
- [ ] `parser.py` in `invoice/io` ends with `from invoice/parser.py`. `summary.py` ends with `copied from invoice/totals.py`.
- [ ] `names-bad-mark.txt` is greyed. Enter on it opens nothing.
- [ ] Open `assets/logo.png`: the image window shows the blue stripes, 96 × 48, against the green, 128 × 48, on a checkerboard. Escape closes it, and the list comes back.
- [ ] Open `names-latin1.txt`: the status bar names `Windows-1252`.
- [ ] Open `invoice/io/parser.py`: the left pane holds `left/invoice/parser.py`. Close the diff window: the list comes back.
- [ ] Escape or ⌘W closes the list.
- [ ] Compare the two logos through a pipe:

  ```sh
  triad-merge diff <(cat "$TEST"/dirs/left/assets/logo.png) "$TEST"/dirs/right/assets/logo.png
  ```

  The image window shows both logos. The left heading is a `/dev/fd/` path.

## 6. jj and git merge rules

The same three files merge with one conflict under jj's rules and none under git's.

```sh
mkdir "$TEST/rules" && cd "$TEST/rules"
printf 'a\nb\nc\na\nb\nc\na\nb\nc\n' > b
printf 'a\nb\n a\na\nb\n c\n' > l
printf 'a \nb\nc\na\nb\n c\n' > r
triad-merge inspect --merge-semantics jj b l r; echo $?
triad-merge inspect --merge-semantics git b l r; echo $?
```

```
conflict base 0..9 left 0..3 right 0..3
both-same base 9..9 left 3..6 right 3..6
conflicts: 1
1
right-only base 0..1 left 0..1 right 0..1
unchanged base 1..2 left 1..2 right 1..2
left-only base 2..3 left 2..3 right 2..3
unchanged base 3..5 left 3..5 right 3..5
both-same base 5..9 left 5..6 right 5..6
conflicts: 0
0
```

```sh
triad-merge --headless --merge-semantics git b l r -o out; echo $?; cat out
```

```
0
a 
b
 a
a
b
 c
```

Under jj's rules the conflict's last three lines, `a`, `b` and ` c`, are the same on both sides. triad splits them off as a `both-same` region, which the window shows apart from the conflict (spec §4.3). The saved markers take them back in, since jj reads text outside markers into every term (spec §4.4). The output matches jj's own merge of these files:

```sh
triad-merge --headless --merge-semantics jj b l r -o out; echo $?; cat out
```

```
1
<<<<<<<
a
b
 a
a
b
 c
|||||||
a
b
c
a
b
c
a
b
c
=======
a 
b
c
a
b
 c
>>>>>>>
```

In a jj repository triad uses jj's rules only (§7.6).

## 7. Resolve conflicts in the jj working copy

`script/gen-conflict-repo` builds a small Rust crate, `warehouse`, with a merge of two branches in the working copy. Each of its two files holds four conflicts.

### 7.1 What jj shows

```sh
cd "$("$TRIAD_ROOT/script/gen-conflict-repo" "$TEST/conflicts")"
jj log
```

```
@    vruxwmqv fixture@example.invalid 2026-01-01 12:00:00 4580eab1 (conflict)
├─╮  (empty) merge left and right
│ ○  mzvwutvl fixture@example.invalid 2026-01-01 12:00:00 right eddb9f83
│ │  right: quoted values, duplicate-line report, SKU charset, field rename
○ │  qpvuntsm fixture@example.invalid 2026-01-01 12:00:00 left b6b63e96
├─╯  left: INI sections, zero-count check, sorted SKUs
○  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 base a6c265d7
│  base: warehouse crate with inventory and config modules
◆  zzzzzzzz root() 00000000
```

```sh
jj resolve --list
sed -n '15,24p' src/inventory.rs
```

```
src/config.rs       2-sided conflict
src/inventory.rs    2-sided conflict
<<<<<<< conflict 1 of 4
%%%%%%% diff from: oxmtprsl a6c265d7 "base: warehouse crate with inventory and config modules"
\\\\\\\        to: qpvuntsm b6b63e96 "left: INI sections, zero-count check, sorted SKUs"
-        if code.is_empty() || code.len() > 12 {
+        let code = code.trim();
+        if code.is_empty() || code.len() > MAX_SKU_LEN {
+++++++ mzvwutvl eddb9f83 "right: quoted values, duplicate-line report, SKU charset, field rename"
        let valid = code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if code.is_empty() || code.len() > 12 || !valid {
>>>>>>> conflict 1 of 4 ends
```

That is jj's own marker style: a diff from base to left, then right's text. triad reads the conflict from the commit, not from these markers.

### 7.2 The regions triad sees

`jj file show` gives each input, and `inspect` numbers the regions. The line number `nl -v0` prints is the region's index, which merge commands name.

```sh
mkdir "$TEST/inv"
for r in base left right; do jj file show -r $r src/inventory.rs > "$TEST/inv/$r.rs"; done
triad-merge inspect "$TEST"/inv/{base,left,right}.rs | nl -v0 | grep conflict
```

```
     6	conflict base 11..12 left 14..16 right 11..13
    24	conflict base 85..85 left 94..96 right 86..89
    27	conflict base 89..91 left 102..103 right 95..97
    32	conflict base 140..140 left 154..159 right 148..157
    35	conflicts: 4
```

### 7.3 The automatic merge, without a window

```sh
triad-merge resolve --headless src/inventory.rs; echo $?
sed -n '15,23p' src/inventory.rs
jj resolve --list
```

```
1
<<<<<<< qpvuntsm b6b63e96 "left: INI sections, zero-count check, sorted SKUs"
        let code = code.trim();
        if code.is_empty() || code.len() > MAX_SKU_LEN {
||||||| oxmtprsl a6c265d7 "base: warehouse crate with inventory and config modules"
        if code.is_empty() || code.len() > 12 {
=======
        let valid = code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if code.is_empty() || code.len() > 12 || !valid {
>>>>>>> mzvwutvl eddb9f83 "right: quoted values, duplicate-line report, SKU charset, field rename"
src/config.rs       2-sided conflict
src/inventory.rs    2-sided conflict
```

triad wrote git-style markers with jj's labels. jj reads them back as the same conflict: `jj st` shows no change and `jj op log` no new operation.

### 7.4 Scripted picks

Take left in each of the four conflicts, by region index:

```sh
for i in 6 24 27 32; do echo "{\"Toggle\":{\"region\":$i,\"source\":{\"Side\":0}}}"; done > "$TEST/inv-left.jsonl"
triad-merge resolve --headless --commands "$TEST/inv-left.jsonl" src/inventory.rs; echo $?
jj st
jj op log -n 1 --no-graph -T 'description ++ "\n"'
```

```
0
Working copy changes:
M src/inventory.rs
Working copy  (@) : vruxwmqv … (conflict) merge left and right
Parent commit (@-): qpvuntsm b6b63e96 left | left: INI sections, zero-count check, sorted SKUs
Parent commit (@-): mzvwutvl eddb9f83 right | right: quoted values, duplicate-line report, SKU charset, field rename
Warning: There are unresolved conflicts at these paths:
src/config.rs    2-sided conflict
save src/inventory.rs in triad
```

The result is left's file plus right's changes outside the conflicts:

```sh
diff <(jj file show -r left src/inventory.rs) src/inventory.rs
```

```
45c45
<                 write!(f, "item {sku}: wanted {wanted}, only {held} held")
---
>                 write!(f, "cannot take {wanted} of {sku}: {held} in stock")
57c57
<     reorder_at: u32,
---
>     reorder_threshold: u32,
61c61
<     pub fn new(reorder_at: u32) -> Self {
---
>     pub fn new(reorder_threshold: u32) -> Self {
64c64
<             reorder_at,
---
>             reorder_threshold,
69c69
<         *self.levels.entry(sku).or_insert(0) += count;
---
>         *self.levels.entry(sku).or_default() += count;
```

Each save is its own jj operation:

```sh
jj undo
jj resolve --list
```

`jj undo` names `save src/inventory.rs in triad`, and both files are conflicted again.

### 7.5 The merge window

```sh
triad-merge resolve; echo $?
```

- [ ] The window opens on `src/config.rs`, the first conflicted file. The status bar starts `jj repo · jj merge`. The badge, at the first conflict, reads `Conflict 1 of 4 · 4 unresolved`.
- [ ] Line origins (⌘I) show the change ID, author and commit next to each line. They show `qpvuntsm` for the lines of left, `mzvwutvl` for right and `oxmtprsl` for base.
- [ ] Use the toolbar to take left for every conflict. Press ⌘Q. The next merge window opens `src/inventory.rs`.
- [ ] Resolve one conflict in `inventory.rs`. Press ⌘Q. The prompt `Save with unresolved conflicts?` offers Save with Conflicts and Keep Editing. Choose Save with Conflicts. The shell prints `1`.

```sh
jj resolve --list
jj op log -n 2 --no-graph -T 'description ++ "\n"'
```

```
src/inventory.rs    2-sided conflict
save src/inventory.rs in triad
save src/config.rs in triad
```

- [ ] `grep -c '^<<<<<<<' src/inventory.rs` prints `3`: jj holds the rest as a conflict with fewer hunks.
- [ ] Build on it and come back. `jj new`, then `jj edit @-`, then `triad-merge resolve src/inventory.rs`: the window shows three conflicts.

### 7.6 Refusals

```sh
triad-merge resolve --headless --merge-semantics git src/inventory.rs; echo $?
```

```
triad-merge: …/conflicts is a jj repository, where triad merges with jj's semantics only; resolve with `jj resolve`
3
```

## 8. Resolve from `jj resolve`

`install --jj` made triad jj's merge editor (§0). Start from a fresh copy:

```sh
cd "$("$TRIAD_ROOT/script/gen-conflict-repo" "$TEST/jj-resolve")"
jj resolve src/inventory.rs
```

- [ ] The window title is `src/inventory.rs`. The four conflicts match §7.5.
- [ ] Take left for all from the toolbar and Save & Exit. jj prints:

```
Resolving conflicts in: src/inventory.rs
Working copy  (@) now at: vruxwmqv … (conflict) merge left and right
…
Warning: There are unresolved conflicts at these paths:
src/config.rs    2-sided conflict
```

```sh
jj resolve src/config.rs
```

- [ ] Resolve one conflict, Save & Exit, and choose Save with Conflicts. triad exits 1. jj reads the markers and keeps the other three conflicts. `jj resolve --list` still lists `src/config.rs`, and `grep -c '^<<<<<<<' src/config.rs` prints `3`.
- [ ] `jj resolve src/config.rs` again, pick a side, close with ⌘W and choose Discard. triad exits 2 and jj prints the lines below. `src/config.rs` keeps its three conflicts.

```
Resolving conflicts in: src/config.rs
Error: Failed to resolve conflicts
Caused by: Tool exited with exit status: 2 (run with --debug to see the exact invocation)
```

## 9. Diff the jj working copy

The `dirs` scenario commits `fixtures/demo/dirs/left` as `base` and puts `right` in the working copy.

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" dirs "$TEST/jj-dirs")"
jj log
jj diff --summary
```

```
@  qpvuntsm fixture@example.invalid 2026-01-01 12:00:00 c54c4cab
│  (no description set)
○  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 base 90cea740
│  base: the demo's left directory
◆  zzzzzzzz root() 00000000
A assets/icon.png
M assets/logo.png
A docs/design.md
D docs/notes.md
A invoice/cli.py
R invoice/{util.py => helpers.py}
R invoice/{ => io}/parser.py
C invoice/{totals.py => summary.py}
M invoice/totals.py
D legacy.txt
A names-bad-mark.txt
A names-latin1.txt
```

### 9.1 The changed files

```sh
triad-merge diff --inspect; echo $?
triad-merge diff --inspect --rev base; echo $?
```

Both print the list of §5, ending `files: 12`, and exit `1`. triad pairs the same renames and copy as `jj diff --summary`.

```sh
triad-merge diff
```

- [ ] The directory window of §5, against `@-`.
- [ ] Open `invoice/io/parser.py`: `invoice/parser.py` at `@-` sits on the left, read-only. Copy a line from left to right, ⌘S, close the diff window. The list loads again.
- [ ] `jj diff invoice/io/parser.py` shows the copied line: the edit went to the working copy.

### 9.2 One file

```sh
jj diff --git invoice/totals.py
```

```
@@ -1,4 +1,4 @@
-from invoice.parser import parse
+from invoice.io.parser import parse
 
 TAX_RATE = 0.2
 
@@ -7,10 +7,11 @@ def total(invoices):
     return sum(invoice["amount"] for invoice in invoices)
 
 
-def with_tax(amount):
-    return amount * (1 + TAX_RATE)
+def with_tax(amount, rate=TAX_RATE):
+    return amount * (1 + rate)
 
 
 def report(path):
     invoices = parse(path)
     print(f"{len(invoices)} invoices, total {with_tax(total(invoices)):.2f}")
+    print(f"largest {max(invoice['amount'] for invoice in invoices):.2f}")
```

```sh
triad-merge diff invoice/totals.py
triad-merge diff invoice/totals.py --rev base
triad-merge diff legacy.txt --rev base
```

- [ ] `totals.py` shows the three changes `jj diff` shows: line 1, lines 10–11, and the line added at 17. The status bar starts `jj repo · 3 differences`.
- [ ] The left side is read-only. The right side is the working-copy file, and ⌘S writes there.
- [ ] `legacy.txt`, deleted in the working copy, shows its text on the left and an empty right whose title ends `(no file)`.

### 9.3 From `jj diff --tool`

```sh
jj diff --tool triad
jj diff --tool triad invoice/totals.py
jj diff --tool triad --from 'root()' --to base
```

- [ ] The first opens the same directory window, 12 files. Edits to a right-side file save to the working copy.
- [ ] The second lists only `invoice/totals.py`.
- [ ] The third lists every file of `base` as added. Each opens read-only under a banner that names `jj diff --tool`, because neither side is the working copy.

## 10. A three-sided conflict

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" sides "$TEST/sides")"
jj log
jj resolve --list
```

```
@      kmkuslsw fixture@example.invalid 2026-01-01 12:00:00 59f80491 (conflict)
├─┬─╮  (empty) Merge the pricing branches
│ │ ○  yostqsxw fixture@example.invalid 2026-01-01 12:00:00 three 3c1006d8
│ │ │  Drop discontinued products
│ ○ │  royxmykx fixture@example.invalid 2026-01-01 12:00:00 two 23b7a2a0
│ ├─╯  Include VAT in prices
○ │  kkmpptxz fixture@example.invalid 2026-01-01 12:00:00 one 97e23cca
├─╯  Round prices to whole pence
○  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 base 597aca62
│  Add the price list
◆  zzzzzzzz root() 00000000
s.txt    3-sided conflict
```

`s.txt` is `s1` to `s9`. All three sides change `s2`. `one` and `two` change `s7`. `three` keeps it, so jj cancels that side there:

```sh
sed -n '18,28p' s.txt
```

```
<<<<<<< conflict 2 of 2
%%%%%%% diff from: oxmtprsl 597aca62 "Add the price list"
\\\\\\\        to: kkmpptxz 97e23cca "Round prices to whole pence"
-s7
+s7 one
+++++++ royxmykx 23b7a2a0 "Include VAT in prices"
s7 two
%%%%%%% diff from: oxmtprsl 597aca62 "Add the price list"
\\\\\\\        to: yostqsxw 3c1006d8 "Drop discontinued products"
 s7
>>>>>>> conflict 2 of 2 ends
```

```sh
triad-merge resolve s.txt
```

- [ ] Three top panes, one per side: `s2 one`, `s2 two` and `s2 three` at the first conflict.
- [ ] The badge of the first conflict reads `Conflict 1 of 2 · 3 of 3 sides · 2 unresolved`. The badge of the second reads `Conflict 2 of 2 · 2 of 3 sides · 2 unresolved`.
- [ ] At the second conflict, the pane of `three` has no band and no `!`.
- [ ] Collapse `three` with the button in its heading. It becomes a strip with `3` and one `!`, at the first conflict, and the other panes get wider. Click the strip. The pane opens again.
- [ ] ⌘B shows one `BASE` pane at the far left, with the change ID chip of `Add the price list`. Collapse it. It becomes a strip with `B` and two `!`. ⌘B hides it.
- [ ] ⌘W with no picks closes at once: exit `2`, `s.txt` unchanged.

Without a window, more than two sides write jj's snapshot style:

```sh
triad-merge resolve s.txt --headless; echo $?
sed -n '1,14p' s.txt
jj st
```

```
1
s1
<<<<<<< conflict
+++++++ kkmpptxz 97e23cca "Round prices to whole pence"
s2 one
------- oxmtprsl 597aca62 "Add the price list"
s2
+++++++ royxmykx 23b7a2a0 "Include VAT in prices"
s2 two
------- oxmtprsl 597aca62 "Add the price list"
s2
+++++++ yostqsxw 3c1006d8 "Drop discontinued products"
s2 three
>>>>>>> conflict ends
The working copy has no changes.
…
s.txt    3-sided conflict
```

jj reads the markers back as the same conflict: `@` keeps commit `59f80491` and no operation is written.

## 11. File history from the operation log

jj snapshots the working copy at each command, and its operation log keeps every snapshot. The `history` scenario takes `notes.txt` through nine states.

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" history "$TEST/history")"
jj log
jj op log --no-graph -T 'description ++ "\n"'
```

```
@    kpqxywon fixture@example.invalid 2026-01-01 12:00:00 77a31d47 (conflict)
├─╮  (empty) Merge both versions of the release notes
│ ○  vruxwmqv fixture@example.invalid 2026-01-01 12:00:00 other 9daa589c
│ │  Shorten the release notes
○ │  qpvuntsm fixture@example.invalid 2026-01-01 12:00:00 four 632323ab
├─╯  Finish the release notes
○  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 one ef655bed
│  Draft the release notes
◆  zzzzzzzz root() 00000000
new empty commit
create bookmark other pointing to commit 9daa589cc9ee047e53059ff99b826b2db499b7b6
commit 910f096262ef9a8cc9eac15b6b3505e844381199
snapshot working copy
new empty commit
create bookmark four pointing to commit 632323abd51af120e834334bb7f13694eea1574a
commit 25a8d34101863454ac5b049bce5d99d53cf1dac8
snapshot working copy
snapshot working copy
snapshot working copy
snapshot working copy
create bookmark one pointing to commit ef655bed01b4d2f1832fd8f184544628cd9e9bab
commit b69732a69ecb9a763bf0bfead86101e109f090cd
snapshot working copy
add workspace 'default'
```

`jj log` holds only `v1`, `v4` and `other`. `v2` and `v3` never reached a commit, but the snapshots keep them.

```sh
triad-merge history notes.txt --list; echo $?
```

```
<op>     2026-01-01T12:00:00+00:00 new empty commit (conflict)
<op>     2026-01-01T12:00:00+00:00 snapshot working copy
<op>     2026-01-01T12:00:00+00:00 new empty commit
<op>     2026-01-01T12:00:00+00:00 snapshot working copy
<op>     2026-01-01T12:00:00+00:00 snapshot working copy (absent)
<op>     2026-01-01T12:00:00+00:00 snapshot working copy
<op>     2026-01-01T12:00:00+00:00 snapshot working copy
<op>     2026-01-01T12:00:00+00:00 snapshot working copy
b6c48cf7 2026-01-01T12:00:00+00:00 add workspace 'default' (absent)
0
```

`<op>` is an 8-character operation ID that differs per run. Read each version with jj itself:

```sh
for n in 1 2 3 4 5 6 7 8 9; do
  op=$(triad-merge history notes.txt --list | sed -n ${n}p | cut -d' ' -f1)
  printf '%s: ' $n; jj --at-op $op file show -r @ notes.txt 2>&1 | paste -sd'|' - | cut -c1-40
done
```

```
1: notes|<<<<<<< conflict 1 of 1|%%%%%%% di
2: notes|other
3: notes|v1
4: notes|v4
5: Error: No such path: notes.txt
6: notes|v3
7: notes|v2
8: notes|v1
9: Error: No such path: notes.txt
```

- [ ] `triad-merge history notes.txt --limit 3 --list` prints the first three rows only.

```sh
triad-merge history notes.txt
```

- [ ] A window lists the nine versions newest first, each under its operation. Rows 5 and 9 are marked absent, row 1 conflict.
- [ ] Select row 7 (`v2`) with ↓ and press Enter. The diff window opens on the change of `v2`, with `v1` on the left and `v2` on the right. Both are read-only. Close it.
- [ ] Click row 1, the conflict: a read-only merge window opens on it, every region unresolved, under the banner `Read-only: the conflict in …`. **Show as diff** shows the version before it on the left and jj's markers on the right; **Show as merge** comes back. Close it.
- [ ] Select row 7 again and press Space, or click its compare button (tooltip `Compare with the current file`). The merge window opens on the conflict of the working-copy file, editable, under the banner `notes.txt holds a conflict, so it opens here to resolve.` **Show as diff** shows `notes` / `v2` on the left and the file's markers on the right, both read-only.
- [ ] Show the merge again, pick a side and press ⌘Q. The list loads again with a new version at the top.
- [ ] Escape closes the window. The shell prints `0`.

One version without the window, with row 7's ID:

```sh
OP=$(triad-merge history notes.txt --list | sed -n 7p | cut -d' ' -f1)
triad-merge diff notes.txt --op "$OP"
```

- [ ] The diff window shows `v2` on the left against the working copy.

## 12. Compare a change with an earlier version

jj's evolog keeps each version of a change: every snapshot, describe, rebase and squash. Build the conflict repository of §7 again, resolve `src/inventory.rs` with §7.4's picks and describe the change:

```sh
cd "$("$TRIAD_ROOT/script/gen-conflict-repo" "$TEST/evolog")"
triad-merge resolve --headless --commands "$TEST/inv-left.jsonl" src/inventory.rs; echo $?
jj describe --quiet -m 'merge left and right, inventory resolved'
triad-merge evolog --list; echo $?
```

```
0
<commit> <op>     <time> describe commit <commit ID> (conflict)
<commit> <op>     <time> save src/inventory.rs in triad (conflict)
4580eab1 <op>     <time> new empty commit (conflict)
0
```

Each line gives the commit of the version, the operation that wrote it, and the time and description of that operation. For the two rewritten versions, `<commit>` and `<time>` change at each run. `4580eab1` is the commit that the script built. All versions are `(conflict)`, because `src/config.rs` has a conflict in all of them.

```sh
triad-merge diff --since 4580eab1 --inspect; echo $?
triad-merge evolog --limit 2 --list | wc -l
```

```
modified text src/inventory.rs
files: 1
1
       2
```

```sh
triad-merge evolog
```

- [ ] A window lists the three versions, newest first, each marked `(conflict)`. The top row carries `@` on the lime band. The middle row, which `jj describe` replaced, is muted and ends `(conflict, no changes)`.
- [ ] Before any selection, the lower half says `Select a version to see what the change edited since`
- [ ] Select the oldest, `4580eab1`: the lower half lists one file, `src/inventory.rs`, under `1 file since 4580eab1`.
- [ ] Press Enter, then Enter again. A read-only merge window opens on the conflict of the earlier version, under the banner. Each region has the resolution of the current version. The banner is `Read-only: the conflict in …, as … resolved it.` **Show as diff** shows the markers of the earlier version on the left and the resolved file on the right, both read-only. Close it.
- [ ] Escape goes back to the versions. Select the newest version: the lower half says `No difference from the current version.`
- [ ] Escape closes the window. The shell prints `0`.

## 13. Reuse an earlier resolution

In the same repository, put back the conflict the first version held. The evolog still holds the resolution of §12.

```sh
jj restore --quiet --from 4580eab1 src/inventory.rs
jj resolve --list
triad-merge resolve src/inventory.rs --reuse --headless --dry-run; echo $?
triad-merge resolve src/inventory.rs --reuse --headless; echo $?
jj resolve --list
jj op log -n 1 --no-graph -T 'description ++ "\n"'
```

```
src/config.rs       2-sided conflict
src/inventory.rs    2-sided conflict
would reuse 4 earlier resolutions
0
reused 4 earlier resolutions
0
src/config.rs    2-sided conflict
save src/inventory.rs in triad
```

- [ ] `diff <(jj file show -r left src/inventory.rs) src/inventory.rs` prints the five differences of §7.4: the reuse took left in each conflict, as the earlier save did.

In a git repository the jj-enabled commands refuse:

```sh
mkdir "$TEST/git" && cd "$TEST/git" && git init -q
triad-merge evolog --list; echo $?
```

```
triad-merge: evolog needs a jj repository
3
```

## 14. Conflicts across a stack

jj stores conflicts in commits, so a rebase never stops halfway. The `stack` scenario writes three commits on `base` and rebases them onto `left`, which changed the same lines.

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" stack "$TEST/stack")"
jj log
```

```
@  znkkpsqq fixture@example.invalid 2026-01-01 12:00:00 c440ccc7 (conflict)
│  (empty) (no description set)
×  vruxwmqv fixture@example.invalid 2026-01-01 12:00:00 stack-3 332c193f (conflict)
│  Log each failed upload
×  royxmykx fixture@example.invalid 2026-01-01 12:00:00 stack-2 9fd9a489 (conflict)
│  Retry uploads after a timeout
×  mzvwutvl fixture@example.invalid 2026-01-01 12:00:00 stack-1 a7d8c394 (conflict)
│  Raise the request timeout
○  qpvuntsm fixture@example.invalid 2026-01-01 12:00:00 left 7efc6837
│  Lower the default limits
○  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 base 1bbd4173
│  Add the upload client
◆  zzzzzzzz root() 00000000
```

```sh
jj resolve --list -r stack-1
jj resolve --list -r stack-3
jj file show -r stack-1 a.txt
```

```
a.txt    2-sided conflict
a.txt    2-sided conflict
b.txt    2-sided conflict
a1
a2
<<<<<<< conflict 1 of 1
%%%%%%% diff from: oxmtprsl 1bbd4173 "Add the upload client" (parents of rebased revision)
\\\\\\\        to: qpvuntsm 7efc6837 "Lower the default limits" (rebase destination)
-a3
+a3 left
+++++++ mzvwutvl b8359361 "Raise the request timeout" (rebased revision)
a3 stack
>>>>>>> conflict 1 of 1 ends
a4
a5
a6
a7 left
a8
```

`stack-2` and `stack-3` inherit `a.txt`'s a3 conflict from `stack-1`. `stack-2` adds a conflict of its own at a7 in the same file, and `stack-3` one in `b.txt`. In plain jj, a fix of `stack-1` takes `jj new stack-1`, `jj resolve`, `jj squash`. triad resolves it in place.

### 14.1 The list

```sh
triad-merge stack --list; echo $?
```

```
znkkpsqq c440ccc7
  a.txt (inherited)
  b.txt (inherited)
vruxwmqv 332c193f Log each failed upload
  a.txt (inherited)
  b.txt
royxmykx 9fd9a489 Retry uploads after a timeout
  a.txt (inherited)
mzvwutvl a7d8c394 Raise the request timeout
  a.txt
1
```

`(inherited)` marks a path whose parent holds the conflict too. Resolve the oldest first.

### 14.2 A dry run

Region 1 of `a.txt` in `stack-1` is the a3 conflict. Pick left there:

```sh
echo '{"Toggle":{"region":1,"source":{"Side":0}}}' > "$TEST/pick-left.jsonl"
triad-merge resolve a.txt -r stack-1 --headless --dry-run; echo $?
triad-merge resolve a.txt -r stack-1 --headless --dry-run --commands "$TEST/pick-left.jsonl"; echo $?
jj resolve --list -r stack-1
```

```
would save with conflicts a.txt in mzvwutvl
1
would resolve a.txt in mzvwutvl
  royxmykx: a.txt -> a.txt
  vruxwmqv: a.txt, b.txt -> a.txt, b.txt
  znkkpsqq: a.txt, b.txt -> a.txt, b.txt
0
a.txt    2-sided conflict
```

Each descendant line gives its conflicted paths before and after. `a.txt` stays conflicted in each descendant: `stack-2`'s own a7 conflict remains. The dry run writes nothing: `stack-1` still conflicts.

### 14.3 The write

```sh
triad-merge resolve a.txt -r stack-1 --headless --commands "$TEST/pick-left.jsonl"; echo $?
```

```
resolved a.txt in mzvwutvl
  royxmykx: a.txt -> a.txt
  vruxwmqv: a.txt, b.txt -> a.txt, b.txt
  znkkpsqq: a.txt, b.txt -> a.txt, b.txt
0
```

```sh
jj log
jj op log -n 1 --no-graph -T 'description ++ "\n"'
jj file show -r stack-1 a.txt | paste -sd' ' -
triad-merge stack --list; echo $?
```

```
@  znkkpsqq fixture@example.invalid … (conflict)
│  (empty) (no description set)
×  vruxwmqv fixture@example.invalid … stack-3 … (conflict)
│  Log each failed upload
×  royxmykx fixture@example.invalid … stack-2 … (conflict)
│  Retry uploads after a timeout
○  mzvwutvl fixture@example.invalid … stack-1 …
│  (empty) Raise the request timeout
○  qpvuntsm fixture@example.invalid 2026-01-01 12:00:00 left 7efc6837
│  Lower the default limits
○  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 base 1bbd4173
│  Add the upload client
◆  zzzzzzzz root() 00000000
resolve a.txt in mzvwutvl in triad
a1 a2 a3 left a4 a5 a6 a7 left a8
znkkpsqq …
  a.txt (inherited)
  b.txt (inherited)
vruxwmqv … Log each failed upload
  a.txt (inherited)
  b.txt
royxmykx … Retry uploads after a timeout
  a.txt
1
```

- [ ] `stack-1` is now `(empty)`, because the pick of left cancelled its only change.
- [ ] `royxmykx`'s `a.txt` is no longer inherited: the a7 conflict is its own.
- [ ] `@` keeps its change ID `znkkpsqq`. `jj log -r 'heads(all())'` shows one head.
- [ ] `jj undo` names `resolve a.txt in mzvwutvl in triad`, and `jj log -r 'conflicts()'` lists all four commits again. Run §14.3's write again before going on.

### 14.4 The rest of the stack

Region 3 of `a.txt` in `stack-2` is the a7 conflict. Keep the side of `stack-2` there. Then keep the side of `stack-3` in `b.txt`:

```sh
echo '{"Toggle":{"region":3,"source":{"Side":1}}}' > "$TEST/a7-right.jsonl"
echo '{"Toggle":{"region":1,"source":{"Side":1}}}' > "$TEST/pick-right.jsonl"
triad-merge resolve a.txt -r stack-2 --headless --commands "$TEST/a7-right.jsonl"; echo $?
jj file show -r stack-2 a.txt | paste -sd' ' -
triad-merge stack --list; echo $?
triad-merge resolve b.txt -r stack-3 --headless --commands "$TEST/pick-right.jsonl"; echo $?
triad-merge stack --list; echo $?
```

```
resolved a.txt in royxmykx
  vruxwmqv: a.txt, b.txt -> b.txt
  znkkpsqq: a.txt, b.txt -> b.txt
0
a1 a2 a3 left a4 a5 a6 a7 stack a8
znkkpsqq …
  b.txt (inherited)
vruxwmqv … Log each failed upload
  b.txt
1
resolved b.txt in vruxwmqv
  znkkpsqq: b.txt -> none
0
no conflicted commits
0
```

- [ ] `jj log -r 'conflicts()'` prints nothing. `jj file show -r @ b.txt` shows `b5 stack` on line 5.

### 14.5 Refusals

```sh
triad-merge resolve a.txt -r base --headless; echo $?
triad-merge resolve a.txt -r 'stack-1|stack-2' --headless --dry-run; echo $?
```

```
triad-merge: a.txt is not conflicted
3
triad-merge: revision stack-1|stack-2 is ambiguous
3
```

### 14.6 The stack window

Start from a fresh copy:

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" stack "$TEST/stack-window")"
triad-merge stack
```

- [ ] The window lists the four commits of §14.1, newest first. `znkkpsqq` carries `@` on lime. Each path shows `(inherited)` as in the list.
- [ ] Hover `mzvwutvl`: a tooltip shows the full change and commit IDs, the date and the description.
- [ ] Open `a.txt` under `Retry uploads after a timeout`. A banner names `mzvwutvl` as the commit where a conflict arises. The a3 conflict shows grey side colours and an `inherited` pill. The a7 conflict shows the side colours. Close it with ⌘W.
- [ ] Open `a.txt` under `Raise the request timeout`: left `a3 left`, right `a3 stack`. Pick left, then Preview Save. It shows the three descendants of §14.2 and writes nothing.
- [ ] Save & Exit. No descendant changes its paths with conflicts, so the save asks no question. The list loads again. The `a.txt` of `royxmykx` is not inherited now.
- [ ] Open `a.txt` under `Retry uploads after a timeout`, pick right at the a7 conflict, and Save & Exit. The save changes the conflicts of `vruxwmqv` and `znkkpsqq`. Thus a prompt lists `vruxwmqv: a.txt, b.txt -> b.txt` and `znkkpsqq: a.txt, b.txt -> b.txt`, with Save and Keep Editing. Keep Editing writes nothing. Then Save & Exit again and choose Save.
- [ ] The list loads again with two commits, `znkkpsqq` and `vruxwmqv`. Each holds `b.txt`.
- [ ] Open `b.txt` under `Log each failed upload`, pick right (`b5 stack`), and Save & Exit. The prompt lists `znkkpsqq: b.txt -> none`. Choose Save.
- [ ] The window says no conflicted commit is left. Close it: the shell prints `0`.
- [ ] `jj log -r 'conflicts()'` prints nothing. `jj file show -r @ b.txt` shows `b5 stack` on line 5.

`stack` takes all revsets. On a new copy, `triad-merge stack 'stack-2::' --list` lists `znkkpsqq`, `vruxwmqv` and `royxmykx`, without `stack-1`.

## 15. Absorb

Fix lines across a stack in the working copy, then send each hunk to the commit that last wrote the lines it replaces.

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" absorb "$TEST/absorb")"
jj log
```

```
@  vruxwmqv fixture@example.invalid 2026-01-01 12:00:00 ae1a5f76
│  (no description set)
○  royxmykx fixture@example.invalid 2026-01-01 12:00:00 C 32050aaa
│  Report the line of a parse error
○  zsuskuln fixture@example.invalid 2026-01-01 12:00:00 B f2e7571e
│  Skip blank lines
○  qpvuntsm fixture@example.invalid 2026-01-01 12:00:00 A 41b0ed9a
│  Parse quoted values
◆  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 base e4000543
│  Add the config parser
◆  zzzzzzzz root() 00000000
```

The repository's config makes `base` immutable (`◆`). Who wrote each line, and what the working copy changes:

```sh
jj file annotate -r @- f.txt -T 'commit.change_id().short(8) ++ " " ++ content'
jj diff --git f.txt | tail -n +6
```

```
oxmtprsl f1
oxmtprsl f2
qpvuntsm f3 A
oxmtprsl f4
oxmtprsl f5
qpvuntsm f6 A
oxmtprsl f7
oxmtprsl f8
zsuskuln f9 B
oxmtprsl f10
oxmtprsl f11
qpvuntsm f12 A
royxmykx f13 C
oxmtprsl f14
-f1
+f1 fixed
 f2
-f3 A
+f3 A fixed
 f4
 f5
-f6 A
+f6 A fixed
 f7
 f8
-f9 B
+f9 B fixed
 f10
 f11
-f12 A
+f12 A fixed
 f13 C
 f14
```

The working copy also adds `new.txt`.

### 15.1 The list

```sh
triad-merge absorb --list; echo $?
```

```
at operation <op>
1 f.txt left 0..1 right 0..1 stays: no one commit in --into wrote its lines
2 f.txt left 2..3 right 2..3 -> qpvuntsm 41b0ed9a
3 f.txt left 5..6 right 5..6 -> qpvuntsm 41b0ed9a
4 f.txt left 8..9 right 8..9 -> zsuskuln f2e7571e
5 f.txt left 11..12 right 11..12 stays: would conflict in qpvuntsm
0
```

| Hunk | Line | Goes | Why |
|---|---|---|---|
| 1 | f1 | stays | `base` wrote it, and `base` is outside `--into` (`mutable()`) |
| 2, 3 | f3, f6 | `A` | `A` wrote them |
| 4 | f9 | `B` | `B` wrote it |
| 5 | f12 | stays | `A` wrote it, but `C` changed f13 next to it: in `A` it would conflict |
| — | `new.txt` | stays, unlisted | New files stay |

`--keep` changes the plan and writes nothing:

```sh
triad-merge absorb --list --keep 3
```

Hunk 3 now reads `3 f.txt left 5..6 right 5..6 stays: kept`.

### 15.2 Apply

```sh
triad-merge absorb --apply; echo $?
```

```
1 f.txt left 0..1 right 0..1 stays: no one commit in --into wrote its lines
2 f.txt left 2..3 right 2..3 -> qpvuntsm 41b0ed9a
3 f.txt left 5..6 right 5..6 -> qpvuntsm 41b0ed9a
4 f.txt left 8..9 right 8..9 -> zsuskuln f2e7571e
5 f.txt left 11..12 right 11..12 stays: would conflict in qpvuntsm
absorbed 3 hunks into 2 commits
  qpvuntsm: none -> none
  zsuskuln: none -> none
  royxmykx: none -> none
0
```

```sh
jj op log -n 1 --no-graph -T 'description ++ "\n"'
jj file show -r A f.txt | paste -sd' ' -
jj diff --git f.txt | grep -E '^[-+][^-+]'
jj log -r 'conflicts()'
```

```
absorb in triad
f1 f2 f3 A fixed f4 f5 f6 A fixed f7 f8 f9 f10 f11 f12 A f13 f14
-f1
+f1 fixed
-f12 A
+f12 A fixed
```

`A` holds f3 and f6 fixed, `B` f9, and the working copy keeps f1, f12 and `new.txt`. No commit conflicts. `jj undo` reverts the whole absorb.

### 15.3 Force a hunk, and a stale listing

Start from a fresh copy:

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" absorb "$TEST/absorb-force")"
OP=$(triad-merge absorb --list | head -1 | cut -d' ' -f3)
triad-merge absorb --move 5=A --apply; echo $?
```

```
triad-merge: --move and --keep with --apply need --listed-at OP, the operation the listing printed
3
```

```sh
triad-merge absorb --move 5=A --apply --listed-at "$OP"; echo $?
jj log -r 'conflicts()' --no-graph -T 'change_id.short(8) ++ " " ++ bookmarks ++ "\n"'
```

```
1 f.txt left 0..1 right 0..1 stays: no one commit in --into wrote its lines
2 f.txt left 2..3 right 2..3 -> qpvuntsm 41b0ed9a
3 f.txt left 5..6 right 5..6 -> qpvuntsm 41b0ed9a
4 f.txt left 8..9 right 8..9 -> zsuskuln f2e7571e
5 f.txt left 11..12 right 11..12 -> qpvuntsm 41b0ed9a
absorbed 4 hunks into 2 commits
  qpvuntsm: none -> f.txt
  zsuskuln: none -> f.txt
  royxmykx: none -> none
0
zsuskuln B
qpvuntsm A
```

`A` and `B` now have a conflict, as the list warned. `C` removes it again, because its own f13 change resolves the conflict there.

A list is out of date after the repository changes:

```sh
jj undo
echo x >> new.txt
triad-merge absorb --keep 1 --apply --listed-at "$OP"; echo $?
```

```
triad-merge: checking the listing's operation: the repository changed since operation <op>; list the hunks again
3
```

Plain `jj absorb` moves hunk 5 without a question, and leaves a conflict in `A` and `B`:

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" absorb "$TEST/absorb-jj")"
jj absorb
```

```
Absorbed changes into 2 revisions:
  zsuskuln … B* | (conflict) Skip blank lines
  qpvuntsm … A* | (conflict) Parse quoted values
Rebased 2 descendant commits.
…
New conflicts appeared in 2 commits:
…
```

### 15.4 The absorb window

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" absorb "$TEST/absorb-window")"
triad-merge absorb
```

- [ ] The left list holds hunks 1–5 with their lines and targets, as in §15.1. The right list holds `@`, `C`, `B` and `A`, newest first. Each has its change ID and the count of hunks that go there: `A` 2, `B` 1.
- [ ] Click the diff button of hunk 3, the icon at the end of the row. The diff window opens on the f6 hunk, with `@-` on the left and `@` on the right. Text that you type in either side changes nothing. ⌘W returns to the list. Space on the selected hunk and a double click on its lines do the same. Open one again and click the Diff button of a different hunk. The open window comes to the front.
- [ ] Click each hunk in turn. An outline on the right marks where it goes: `@` for hunks 1 and 5, `A` for 2 and 3, `B` for 4.
- [ ] Select hunk 5 with ↓, press Enter, pick `A` with ↑ or ↓ and press Enter. `A`'s count becomes 3.
- [ ] Select hunk 3, Enter, pick `@`, Enter: `A` drops to 2.
- [ ] Done. The window stays open, because two commits have new conflicts. A warning banner tells these facts:
  - 3 hunks went into 2 commits, and 2 hunks stay in `@`.
  - `A` and `B` now have a conflict in `f.txt`.
  - How to resolve or undo.

  The terminal shows the same. The CLI form, on a new copy, reports the same result:

```sh
OP=$(triad-merge absorb --list | head -1 | cut -d' ' -f3)
triad-merge absorb --move 5=A --keep 3 --apply --listed-at "$OP"
```

```
absorbed 3 hunks into 2 commits
  qpvuntsm: none -> f.txt
  zsuskuln: none -> f.txt
  royxmykx: none -> none
```

- [ ] Click Undo in the window. It says `The absorb is undone.`, and the terminal says the same. The five hunks are back, the Undo button is gone, and `jj log` shows no conflict. Choose and take Done as before, for the next steps.
- [ ] What is left is listed: the f1 and f6 hunks. `jj diff --git f.txt` in the working copy shows the same two.
- [ ] `jj op log -n 1` names `absorb in triad`. `jj undo` reverts it.
- [ ] On a new repository, send all hunks to `@`. Done becomes grey. Close the window, run `absorb` again and take Done immediately. The window closes. The terminal says that 3 hunks went into 2 commits and 2 hunks stay in `@`.
- [ ] On another fresh repository, run `triad-merge absorb`, then in another terminal `touch new.txt; jj st`. Done refuses: Refresh and choose again.
- [ ] Escape in the hunk list closes the window. The shell prints `0`.
- [ ] `cd "$("$TRIAD_ROOT/script/gen-jj-repo" absorb-functions "$TEST/absorb-functions")"` and run `triad-merge absorb`: seven hunks of whole Python functions and one new file, which scroll. ↓ brings each selected hunk into view. `docs/test-repos.md` lists where each goes. Open hunk 6 in the diff window: it opens on `parse_amount`.

### 15.5 Absorb from Split into commits

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" absorb-functions "$TEST/absorb-split")"
triad-merge split
```

- [ ] The header holds Refresh, **Absorb**, Undo, Save and Done.
- [ ] Send `cli.py` to commit 1 and type `Add a command line for invoices` as its description. Click **Absorb**. The title becomes `Absorb`. New commit 1 holds `cli.py` and keeps its description. The other hunks go to their commits, as in §15.4.
- [ ] Done. `jj log` shows the new commit under `@`, and `jj op log -n 1` names `absorb in triad`. `jj undo` reverts all of it.
- [ ] On a new copy, send `cli.py` to commit 1, describe it and click Save. Then click **Absorb**. The saved commit lists as a commit that a hunk can go into. Click Undo. It says `The split is undone.`, and the new commit is gone.
- [ ] On a new copy, send a change to commit 1. In another terminal, run `touch new.txt; jj st`. Click **Absorb**. Split into commits stays open with the change sent, and says that the repository changed. Refresh lists `new.txt`.

## 16. Split a change

Divide one change that mixes edits, an added file, a deleted file, a binary file and an executable bit.

```sh
cd "$("$TRIAD_ROOT/script/gen-jj-repo" split "$TEST/split")"
jj log
jj diff --summary
```

```
@  qpvuntsm fixture@example.invalid 2026-01-01 12:00:00 86e8f349
│  (no description set)
○  oxmtprsl fixture@example.invalid 2026-01-01 12:00:00 base c27dda2d
│  Add the upload client
◆  zzzzzzzz root() 00000000
M a.txt
D c.txt
M e.txt
M image.bin
A new.txt
M run.sh
```

### 16.1 Cancel

```sh
jj split --tool triad -m first; echo $?
```

- [ ] One window lists the six files, each kept. The note above the list starts `You are splitting a commit into two`. `a.txt` is open, and the status bar starts `jj repo · 2 of 2 changes kept`.
- [ ] Cancel (⌘W). jj prints `Error: Failed to edit diff` and the shell prints `1`. `jj log` is as before.

### 16.2 Split

Run the same command again, and drop these:

- [ ] `a.txt`: press the circle beside a3 in the Parent pane, then click line number 9 in the Change pane. The Selected pane holds `a3` and `a8 new`, and neither `a9` nor `a9 new`. The status bar says `1 of 2 changes kept`, and the file's circle is half filled.
- [ ] `c.txt`: press its circle in the list. The circle empties.
- [ ] `image.bin`: select the Parent row.
- [ ] `new.txt`: click line number 2 in the Change pane.
- [ ] `run.sh`: press the toolbar button for the executable bit. Its text change stays.
- [ ] Save & Exit (⌘Q).

```sh
jj diff -r @- --summary
jj diff --summary
```

```
M a.txt
M e.txt
A new.txt
M run.sh
M a.txt
D c.txt
M image.bin
M new.txt
M run.sh
```

```sh
jj file show -r @- a.txt | paste -sd' ' -
jj file show -r @- new.txt | paste -sd' ' -
jj diff --git run.sh
```

```
a1 a2 a3 a4 a5 a6 a7 a8 new a10 a11 a12
n1 n3
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
```

- [ ] `jj diff --git a.txt` adds `a3 new` and `a9 new`, and removes only `a3`.
- [ ] `jj undo` puts the one change back.

### 16.3 Named files, and squash

```sh
jj split --tool triad -m first a.txt e.txt
jj undo
jj squash -i --tool triad
```

- [ ] The first window lists `a.txt` and `e.txt` alone. Drop `e.txt` and Save & Exit: `jj diff -r @- --summary` prints `M a.txt`, and `jj diff --summary` still lists the other five files.
- [ ] After `jj undo`, the squash window lists all six. Drop every file but `e.txt` and Save & Exit: `jj file show -r base e.txt` holds `e2 new`, and `jj diff --summary` lists the other five.

### 16.4 git's commands

```sh
triad-merge stage; echo $?
```

- [ ] It opens no window, names `jj split` and prints `3`: a jj repository has no index.

## 17. Clean up

```sh
cd "$TRIAD_ROOT"
rm -rf "$TEST"
unset JJ_CONFIG TRIAD_CONFIG
```

The fixtures under `fixtures/demo` are unchanged: every step that writes works on copies under `$TEST`. `docs/residue.md` lists the logs triad leaves behind.
