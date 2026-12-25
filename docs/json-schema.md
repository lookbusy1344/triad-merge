# JSON output of `inspect` and `diff --inspect`, and merge commands

`triad-merge inspect BASE LEFT RIGHT --json`, `triad-merge resolve PATH --inspect --json`, `triad-merge diff --inspect LEFT RIGHT --json` and `triad-merge diff --inspect LEFT_DIR RIGHT_DIR --json` print one JSON object on stdout. `triad-merge --headless … --commands FILE` reads one merge command per line. This file defines both.

## Versioning

Each object has `"schema": 1`. A change that removes or renames a field, or changes the meaning of a field, increases the number. New fields can occur without a new number. Readers must ignore fields that they do not know.

## Common fields

| Field | Type | Meaning |
|---|---|---|
| `schema` | integer | Schema version, `1`. |
| `command` | string | `"inspect"`, `"resolve"`, `"diff"`, `"diff-dirs"`, `"diff-changes"`, `"stage"`, `"unstage"` or `"discard"`. |
| `encodings` | object | The encoding of each input, with the input name as key. |
| `warnings` | array of strings | Warning codes, in the order below. Empty when there are none. |
| `regions` | array of objects | The regions in file order. Together they cover all lines of all inputs. |

Of these fields, `"diff-dirs"` and `"diff-changes"` have only `schema` and `command`. `"resolve"` has only `schema`, `command` and `regions`. `"stage"`, `"unstage"` and `"discard"` have `schema` and `command`, and the regions are in each file. Their section lists their fields.

Encodings: `"utf-8"`, `"utf-8-bom"`, `"utf-16le"`, `"utf-16le-bom"`, `"utf-16be"`, `"utf-16be-bom"`, `"windows-1252"`, `"utf-8-as-windows-1252"`. A `-bom` name has a byte order mark. The other names have no byte order mark. `"utf-8-as-windows-1252"` is a UTF-8 file that triad reads as one byte for each character, because a different input is Windows-1252 (spec §4.1).

Warning codes:

- `"encoding-mismatch"`: the inputs do not all have the same encoding. UTF-8 with a byte order mark and UTF-8 without one are different encodings.

A line range is an array `[start, end]` of two 0-based line numbers. The range is half-open. `[1, 2]` is the second line, and `[3, 3]` is the empty range before the fourth line. A line ends at `\n` and includes it (spec §4.1).

## `inspect`

The regions follow the merge semantics, the same-change rule and the hunk level. `--merge-semantics`, `--same-change`, `--hunk-level`, the settings file and the repository of the working directory, or without one the repository of `-o`, set them (spec §6.1).

| Field | Type | Meaning |
|---|---|---|
| `listing` | string | The token of this merge: 16 hex digits. `BASE LEFT RIGHT -o OUTPUT --commands FILE --listed-at` takes it, with the same flags. Give `inspect` the `-o` and `--title` of that merge: their names can give the language, and the output can give the semantics (spec §6.1). |
| `output_encoding` | string | The encoding of the output: the encoding of base, or of left when base is empty. |
| `line_endings` | string | The line endings of the output under the `output-line-ending` setting: `"lf"`, `"crlf"`, `"mixed"`, or `"none"` if it has no line break. |
| `conflicts` | integer | The number of `conflict` regions. |

`encodings` has the keys `base`, `left` and `right`. Each region has `kind` and the ranges `base`, `left` and `right`. A `word-merged` region also has `text`, its merged text. The kinds are from spec §4.3:

| `kind` | Meaning |
|---|---|
| `"unchanged"` | No side changed the lines of base. |
| `"left-only"` | Only left changed them. |
| `"right-only"` | Only right changed them. |
| `"both-same"` | Both changed them to the same text. |
| `"word-merged"` | Both changed them to different text, and all words merge (`--hunk-level word`). |
| `"conflict"` | Both changed them to different text. |

The regions are the regions of the default merge, with conflict refinement on, under the given `--diff-algorithm` and `--ignore-whitespace`.

`moves` lists the blocks that a side moved from base, sorted by side, then by `base`. Each block has these fields:

- `side`: `"left"` or `"right"`.
- `base`: the lines of the block in base, which that side deletes.
- `lines`: the lines of the block in that side.

A block moves when it holds a line that is not blank. The side must also hold the block in exactly one location among its changed lines. When both sides move one block, each side lists it. If both move it to one location, the merge takes it one time. If they move it to two locations, the merge holds it two times.

`duplicates` lists the blocks that the merge takes two times without a conflict, sorted by `left`. Both sides insert the block at different locations, each in a region that takes the text of that side (`left-only`, `right-only`). Each block has `left` and `right`, its lines in each side. A block that both sides move to different locations is a duplicate. New text that both sides add at different locations is also a duplicate.

Exit code: 0 with no conflicts, 1 with conflicts, 3 on error.

```json
{
  "schema": 1,
  "command": "inspect",
  "listing": "3f9a0c41d27e85b6",
  "encodings": { "base": "utf-8", "left": "utf-8", "right": "utf-8" },
  "output_encoding": "utf-8",
  "line_endings": "lf",
  "warnings": [],
  "conflicts": 1,
  "regions": [
    { "kind": "unchanged", "base": [0, 1], "left": [0, 1], "right": [0, 1] },
    { "kind": "conflict", "base": [1, 2], "left": [1, 2], "right": [1, 2] },
    { "kind": "unchanged", "base": [2, 3], "left": [2, 3], "right": [2, 3] }
  ],
  "moves": [],
  "duplicates": []
}
```

## `resolve --inspect`

The regions of the conflict at PATH, with the index that `--commands` gives each region (spec §7.4). A jj conflict can have more than two sides, so each region gives a list of ranges for the bases and a list for the sides.

| Field | Type | Meaning |
|---|---|---|
| `path` | string | The conflicted path, relative to the root of the repository, with `/` between its names. |
| `listing` | string | The token of this merge: 16 hex digits. `resolve PATH --commands FILE --listed-at` takes it. |
| `sides` | integer | The number of sides. The conflict has one base less than this number. |
| `conflicts` | integer | The number of `conflict` regions. |
| `regions` | array of objects | The regions in file order. |

Each region has these fields:

- `kind`: as in `inspect`.
- `bases`: one line range for each base, in the order of the bases.
- `sides`: one line range for each side, in the order of the sides. Side `i` is the source `{"Side":i}` of a merge command, and base `i` is `{"Base":i}`.
- `text`: only in a `word-merged` region, its merged text.

Exit code: 0 with no conflicts, 1 with conflicts, 3 on error.

```json
{
  "schema": 1,
  "command": "resolve",
  "path": "src/a.txt",
  "listing": "3f9a0c41d27e85b6",
  "sides": 2,
  "conflicts": 1,
  "regions": [
    { "kind": "unchanged", "bases": [[0, 1]], "sides": [[0, 1], [0, 1]] },
    { "kind": "conflict", "bases": [[1, 2]], "sides": [[1, 2], [1, 3]] }
  ]
}
```

## `diff --inspect`

| Field | Type | Meaning |
|---|---|---|
| `changes` | integer | The number of `changed` regions. |

`encodings` has the keys `left` and `right`. Each region has `kind` and the ranges `left` and `right`. `kind` is `"unchanged"`, `"changed"` or `"ignored"`. One range of a `changed` or `ignored` region can be empty, for an insertion or a deletion alone. An `ignored` region is different only in blank lines, under `diff-ignore-blank-lines` (spec §4.2). `changes` does not count it. Identical inputs give one `unchanged` region.

`moves` lists the moved blocks (spec §4.6), sorted by `from`. Each block has these fields:

- `from`: the index of the `changed` region with the left lines that moved.
- `to`: the index of the `changed` region that holds them in right.
- `left`: the left lines of region `from`.
- `right`: the lines of the block in right, in the right lines of region `to`.

One region can be the `from` of one move and the `to` of other moves.

Exit code, as for `diff(1)`: 0 if the inputs are equal, 1 if they are different, 3 on error. The comparison uses the whitespace mode, `diff-ignore-line-endings`, `ignore-case`, `ignore-pattern` and `diff-ignore-blank-lines` (spec §4.2).

```json
{
  "schema": 1,
  "command": "diff",
  "encodings": { "left": "utf-8", "right": "utf-8" },
  "warnings": [],
  "changes": 1,
  "regions": [
    { "kind": "unchanged", "left": [0, 1], "right": [0, 1] },
    { "kind": "changed", "left": [1, 2], "right": [1, 2] },
    { "kind": "unchanged", "left": [2, 3], "right": [2, 3] }
  ],
  "moves": []
}
```

## `diff --inspect` on two directories, or with no file

`"diff-dirs"` lists two directories. `"diff-changes"`, with no file, lists the changes of the working copy against a revision (spec §6.1). Both have these fields.

| Field | Type | Meaning |
|---|---|---|
| `changes` | integer | The number of entries in `files`. |
| `files` | array of objects | The files that are different, sorted by path, one component at a time (spec §6.1). |

Each file has these fields:

- `path`: relative to both directories, or to the root of the repository. `/` is between components on all platforms.
- `change`: `"added"` (only in right, or new since the revision), `"deleted"` (only in left, or not on disk), `"modified"`, `"renamed"` or `"copied"`.
- `from`: for a rename, its old path. For a copy, the path of its source. It has the same form as `path`.
- `content`: `"text"`, `"image"`, `"binary"`, `"undecodable"` or `"special"` (spec §6.1).

If a path component is not UTF-8, U+FFFD replaces its bad bytes.

Exit code: 0 if no file is different, 1 if a file is different, 3 on error.

```json
{
  "schema": 1,
  "command": "diff-dirs",
  "changes": 2,
  "files": [
    { "path": "img.png", "change": "added", "content": "binary" },
    { "path": "src/a.rs", "change": "modified", "content": "text" }
  ]
}
```

## `stage --inspect`, `unstage --inspect` and `discard --inspect`

The changes of a git repository that the command chooses among, with the index that `--commands` gives each region (spec §7.6). `command` is `"stage"`, `"unstage"` or `"discard"`.

| Field | Type | Meaning |
|---|---|---|
| `listing` | string | The token of these changes: 16 hex digits. The same command with the same paths and `--commands FILE --listed-at` takes it. |
| `changes` | integer | The number of entries in `files`. |
| `files` | array of objects | The changed paths, sorted by path, one component at a time. |
| `skipped` | array of objects | The changed paths that the command leaves out. Each has `path` and `reason`. |

Each file has these fields:

- `path`: relative to the root of the repository. `/` is between components on all platforms.
- `change`: `"added"`, `"modified"` or `"deleted"`.
- `file`: how the file itself changes, in addition to its lines. `"none"`: only its lines change. `"executable"` and `"plain"`: it gets or loses the executable bit. `"whole"`: it has no lines to choose from, as a binary file, a link or a file whose executable bit alone changes.
- `regions`: each region has `kind` (`"unchanged"` or `"changed"`) and the line ranges `left` and `right`. `left` is `{"Side":0}`, the version of the Parent pane. `right` is `{"Side":1}`, the version of the Change pane. For a `"whole"` file, the array is empty. `{"PickAll":{"scope":"All","sources":[{"Side":0}]}}` drops the change of such a file.
- `left` and `right`: only for a `"whole"` file, what stands before and after the change. Each has `kind`: `"text"`, `"binary"`, `"too-large"` for a file over `max-file-size-mib`, `"link"` or `"absent"`. A file also has `executable`, a boolean. If only the executable bit changes, the two have the same `kind` and a different `executable`.

Exit code: 0 with no change, 1 with changes, 3 on error.

```json
{
  "schema": 1,
  "command": "stage",
  "listing": "3f9a0c41d27e85b6",
  "changes": 1,
  "files": [
    {
      "path": "src/a.rs",
      "change": "modified",
      "file": "none",
      "regions": [
        { "kind": "unchanged", "left": [0, 1], "right": [0, 1] },
        { "kind": "changed", "left": [1, 2], "right": [1, 3] }
      ]
    }
  ],
  "skipped": []
}
```

## Merge commands

`--headless --commands FILE` (spec §6.1) reads FILE as JSON Lines: one command on each line. Under `edit`, LEFT is both base and `{"Side":0}`, and RIGHT is `{"Side":1}`. Thus a pick of side 0 drops a change. `stage`, `unstage` and `discard` read the file in the same way. Side 0 is the version of the Parent pane, and side 1 is the version of the Change pane (spec §7.6). The recovery journal keeps its commands in the same encoding. The format follows the schema number above.

| Command | JSON | Effect (spec §4.4) |
|---|---|---|
| Pick | `{"Pick":{"region":1,"sources":[{"Side":1},{"Side":0}]}}` | The region takes the texts of these sources in this order, each at most one time. |
| Toggle | `{"Toggle":{"region":1,"source":{"Base":0}}}` | Adds the source to the end of the pick of the region, or removes it. If the command removes the last source of a conflict, the conflict becomes unresolved. |
| ToggleLines | `{"ToggleLines":{"region":1,"source":{"Side":1},"lines":{"start":0,"end":2}}}` | Picks these lines of the source. If all of them are picked, it removes the pick. `lines` is half-open and counts from the first line of the source in the region. Under `edit`, the text of the region is the lines of side 0, then the lines of side 1, each in their own order. In a merge, the text is in the order of the picks. |
| SetLines | `{"SetLines":{"region":1,"source":{"Side":1},"lines":{"start":0,"end":2},"picked":false}}` | Picks these lines, or removes their pick, as `picked` tells. Lines that already have that state do not change. |
| Clear | `{"Clear":{"region":1}}` | The region gives no text. |
| PickAll | `{"PickAll":{"scope":"Unresolved","sources":[{"Side":0}]}}` | Each region that the scope names takes these sources, as one command. `"Unresolved"`: each unresolved conflict. `"All"`: all regions. Thus one source gives the text of that input, and under `edit` the file itself also comes from it. Regions that already hold the pick do not change. |
| PickFile | `{"PickFile":{"source":{"Side":0}}}` | Under `edit`, this side gives the file itself, its executable bit, or all of a path chosen whole (spec §6.1). triad refuses the command when the file itself has no change. |
| Edit | `{"Edit":[{"range":{"start":2,"end":3},"text":"B"}]}` | Replaces byte ranges of the result text. |
| Undo | `"Undo"` | Cancels the last command. |
| Redo | `"Redo"` | Does the last cancelled command again. |

- `edit` on three directories, and `stage`, `unstage` and `discard`, take the path with each command: `{"path":"src/a.rs","command":{"Pick":{"region":1,"sources":[{"Side":0}]}}}`. `path` is relative to the trees, or to the root of the repository for the git commands. `/` is between its names. Each path counts its own regions and has its own undo.
- `region` is a 0-based index into the `regions` of `inspect` for the same inputs and options. Picks, clears and edits can merge or split regions. Thus each command sees the regions that the commands before it gave.
- A source is `{"Side":0}` (left), `{"Side":1}` (right) or `{"Base":0}` (base).
- The patches of an edit are sorted and do not overlap. Each `range` is a half-open byte range `[start, end)` of the result text in UTF-8, on character boundaries. The range applies to the text before all patches of the batch. The result text is the text of the result pane: an unresolved conflict shows the text of each side in sequence, without markers. Inserted line breaks take the line ending of the result (spec §4.1).

## Text output

Without `--json`, the same data prints as one region on each line, then a count. A warning prints first, as `warning: <code>`. Ranges print as `start..end`.

```
unchanged base 0..1 left 0..1 right 0..1
conflict base 1..2 left 1..2 right 1..2
unchanged base 2..3 left 2..3 right 2..3
conflicts: 1
```

```
unchanged left 0..1 right 0..1
changed left 1..2 right 1..2
unchanged left 2..3 right 2..3
changes: 1
```

Moves print after the regions, then duplicates. In a merge, a move names its side, its base lines and its lines in that side. A duplicate names its lines in each side:

```
both-same base 0..2 left 0..0 right 0..0
unchanged base 2..5 left 0..3 right 0..3
right-only base 5..5 left 3..3 right 3..5
unchanged base 5..7 left 3..5 right 5..7
left-only base 7..7 left 5..7 right 7..7
move left base 0..2 to 5..7
move right base 0..2 to 3..5
duplicate left 5..7 right 3..5
conflicts: 0
```

In a two-way diff, a move names the regions at both ends:

```
changed left 0..2 right 0..0
unchanged left 2..5 right 0..3
changed left 5..5 right 3..5
move from 0 left 0..2 to 2 right 3..5
changes: 2
```

`stage --inspect`, `unstage --inspect` and `discard --inspect` print the token, then each file with its regions below it. A line `file executable` or `file plain` gives the change of the executable bit. A line `file whole` gives the kind of each version of a file that has no lines to choose from:

```
at listing 3f9a0c41d27e85b6
modified bit.sh
  file whole left text right text executable
modified image.bin
  file whole left binary right binary
modified run.sh
  file executable
  unchanged left 0..1 right 0..1
  changed left 1..2 right 1..3
files: 3
```

Two directories print one file on each line, with change, content and path, then a count:

```
added binary img.png
modified text src/a.rs
files: 2
```

The text form is for people. Scripts use `--json`.
