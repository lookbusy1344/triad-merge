# Code review and repair plan

Review date: 2026-11-29. Each finding below is checked against the source.

| ID | Verdict | Finding | Work area |
|---|---|---|---|
| R1 | Fix | Save & Exit can drop edits made during the write | `merge-session`, `merge-app` |
| R2 | Owner's choice | A carriage return at a line's end hides with whitespace hidden | spec §5 |
| R3 | Fix | Badge layout scans the badge list for each glyph | vendored editor |
| R4 | Fix | Rename matching keeps every loaded source to the end of the search | `merge-core` |
| R5 | Partial | Output stamps read the whole file to hash it | `merge-session` |
| R6 | Fix | CLI stdout errors leave a successful exit status | `merge-cli` |

## R1. Save & Exit can drop edits made during the write

`DiffWindow::saved` finishes when no write failed and `after == AfterSave::Exit`.
`save` sends the editors' edits to the session once, when the save starts. The
editors stay writable while the write runs. An edit typed in that time sits in
the editor's patch recorder when the write lands, so the session can mark the
side clean while the editor holds newer text, and the window exits. `exit`
waits for the running save and checks only `save_failed`, so it has the same
gap. A Save queued after a Save & Exit never writes, since the first finishes
the window.

Fix: when a save lands, send the editors' edits to the session first. The
session decides the outcome: exit only when no side is modified and no later
save is queued. An edit after the request keeps the window open; the user can
ask again. Test: type, Save & Exit, type again before the write lands; the file
holds the first text, the window stays open with the second, and no exit code is
recorded.

## R2. A carriage return at a line's end hides with whitespace hidden

`tabs::split_ending` takes every `\r` at a line's end as part of the ending, and
the editor's `marked_part` takes a final `\r`. Spec §5 says "a carriage return
at a line's end belongs to the line ending", so the code follows the spec. With
whitespace shown, each such `\r` draws as `␍`. With whitespace hidden, a lone
`\r` at the end of the file draws nothing, while a `\r` inside a line draws a
badge. The diff still marks such a line as changed.

Making a `\r` without a following `\n`, or a second `\r` before CRLF, draw as a
badge is a change to spec §5. It waits on the owner.

## R3. Badge layout scans the badge list for each glyph

`widened_layout` in `vendor/gpui-base/src/input/base/char_marks.rs` calls
`shift_at` for each glyph, and `shift_at` walks the badge list from its start.
A line of G glyphs and B badges costs O(G × B) on each paint and wrap
measurement. A long line of zero-width characters makes it quadratic.

Fix: a prefix sum of the badge shifts, built once, and a binary search over the
badge starts for each glyph. Glyph order within a run need not follow logical
order, so the search makes no assumption about it. Exact layout tests cover a
glyph before, at, inside and after a badge, and adjacent badges.

## R4. Rename matching keeps every loaded source to the end of the search

`rename::search` caches each loaded source so each loads once. A source stays in
the cache after the last destination that can use it, and the cache fills even
when only one destination is left to compare. The `limit²` cap on sources ×
destinations bounds the comparisons, and through them the bytes held, but the
held bytes reach the sum of every candidate source.

Fix: cache a source only while a later destination can still compare with it,
by the same size test the search applies, and drop it after its last use. The
search's results, its load-once rule and its jj and git tie-breaking stay as
they are. A byte budget that ends the search with an error would make triad find
different renames from jj and git, so this plan adds none.

## R5. Output stamps read the whole file to hash it

`Stamp::read` reads the whole output file to hash it. A fixed-size buffer
hashes it in constant memory.

The rest of the original finding is set aside:

- Rejecting FIFOs and other special files breaks process substitution,
  `triad-merge diff <(jj file show -r A f) <(jj file show -r B f)`, which passes
  pipes, as `git diff --no-index` accepts. A FIFO with no writer blocks, as
  every reader of a FIFO does.
- A cap on input bytes stays in `PLAN.md` §3 as an owner's choice against spec
  §9's largest inputs.

## R6. CLI stdout errors leave a successful exit status

`report` in `crates/merge-cli/src/lib.rs` discards write errors and returns the
computed exit code, as does the raw unified-patch branch of `diff --inspect`. A
full disk or an I/O error on stdout exits 0 with no message, and a script takes
the partial report as complete.

Fix: a failed write of a command's result exits 3 with a message on stderr. A
broken pipe keeps the computed exit code: the reader chose to stop. Writes to
stderr stay best-effort. Tests inject a writer that fails with ENOSPC, with
`BrokenPipe`, and after a prefix.

## Order

1. R1: `fix(app): keep the diff window open for edits made during Save & Exit`
2. R6: `fix(cli): exit 3 when a result cannot be written to stdout`
3. R3: `perf(style): find each glyph's badge shift by binary search`
4. R4: `perf(core): drop a rename source after its last comparison`
5. R5: `perf(session): hash an output stamp through a fixed buffer`
