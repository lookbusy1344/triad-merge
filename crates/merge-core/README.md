# merge-core

Text decode, line diff, three-way alignment, region classes, resolution state, undo and output. It has no UI and no VCS code.

Public API:

- `text`: `Text::decode` and `Text::encode`, line access, `dominant_ending`, `output_encoding` and `typed_ending` (spec §4.1).
- `diff`: `diff_lines` with three algorithms, four whitespace modes and a line-ending rule. Also `diff_chars`, `intraline_hunks` and `line_key` (spec §4.2).
- `merge3`: `Inputs`, `align` and the classified `Region`s of a merge with n sides and n − 1 bases (spec §4.3).
  - `Alignment` holds the semantics of git or jj (`Semantics`), the same-change rule (`SameChange`), word-level merge (`HunkLevel`), the diff options and refinement (`Refine`). `MergeOptions::alignment` builds it.
  - `align_merged` also keeps the text of each `WordMerged` region. `word_merge` calculates one region from the inputs when a caller asks for it.
- `jj`: `LineDiff`, the line diff of jj for the inputs of a merge. It gives `Hunk`s in line coordinates, under a whitespace mode (`docs/DESIGN.md` §B2).
- `suggest`: the resolutions that triad offers for a conflict. triad never applies them itself (spec §4.4).
- `document`: `MergeDocument`, a merge session: regions, resolutions, the result text, commands and undo (spec §4.4, §4.5).
- `diff2`: `DiffDocument`, the regions and editable buffers of the two-way diff (spec §4.6).
- `edit`: text patches and edit batches. Both documents use them.
- `journal`: the recovery journal, `input_hashes` and restore (spec §6.2).
- `lengths`: region lengths in a Fenwick tree.
- `index`: newtypes for region, line and byte indices.
- `line_pick`: lines that the user picks one at a time in a region (spec §4.4).
- `boundaries`: the `Boundaries` trait. A caller with a grammar uses it to stop refinement inside syntax nodes (`docs/DESIGN.md` §B5.8).
- `markers`: reads conflict markers back into the inputs of a merge (spec §7.4).
- `earlier`: an earlier resolution of a conflict, from the evolog (spec §7.5.5).
- `inherited`: the conflicts that a commit gets from a parent (spec §7.5.1).
- `patch`: unified diffs of a two-way diff, as `git diff` prints them (spec §4.6).
- `pattern`: `ignore-pattern` matches (spec §4.2).
- `rename`: finds renames and copies by content, as the git backend of jj finds them (spec §6.1).
- `line_map`: the new position of each line of a text in a new version of the text, for a reload from disk (spec §6.1).
- `unusual`: the characters that draw as nothing or as a plain space (spec §5).
- `lookalike`: the characters other than ASCII that look like ASCII characters, and the rules that keep text in another script unmarked (spec §5).

The `testing` feature gives `testing::generate`, a seeded generator for large triples.
