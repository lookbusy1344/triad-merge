# Code review and repair plan

Review date: 2026-11-29. Each finding below is checked against the source. R1 and R3–R6 are fixed; R2 waits on the owner.

| ID | Verdict | Finding | Work area |
|---|---|---|---|
| R1 | Done | Save & Exit can drop edits made during the write | `merge-session`, `merge-app` |
| R2 | Owner's choice | A carriage return at a line's end hides with whitespace hidden | spec §5 |
| R3 | Done | Badge layout scans the badge list for each glyph | vendored editor |
| R4 | Done | Rename matching keeps every loaded source to the end of the search | `merge-core` |
| R5 | Done | Output stamps read the whole file to hash it | `merge-session` |
| R6 | Done | CLI stdout errors leave a successful exit status | `merge-cli` |

## R1. Save & Exit can drop edits made during the write

`DiffWindow::saved` finished when no write failed and the save was a Save &
Exit. It checked neither for an edit made while the write ran nor for a later
save still queued, so the window exited with that edit unsaved, or before the
later save wrote.

Fixed: `DiffSession` counts the saves running and holds the exit request. The
last save to land exits only when no write failed and no side is modified; a
failed write or an edit ends the request. Tests:
`diff::save_and_exit_stays_open_for_an_edit_made_during_the_write`,
`diff::save_and_exit_waits_for_a_save_asked_for_after_it` and the
`diff_session` exit tests.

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

`badge_shifts` and `marks_of` also call `LineLayout::x_for_index`, a scan from
the first glyph, twice per badge.

Fixed: `x_for_rising_index` reads offsets in rising order in one pass over the
glyphs, as `tab_stops` does; `widened_layout` sums the shifts once and finds
each glyph's badge by binary search. The existing layout tests cover a glyph
before, at, inside and after a badge and adjacent badges;
`badges_across_runs_shift_each_glyph_by_the_badges_before_it` covers cumulative
shifts across runs. `whitespace_symbols` keeps a scan per space through
`InputLine::x_for_index`, which also serves inline fragments; `PLAN.md` §3
holds it.

## R4. Rename matching keeps every loaded source to the end of the search

`rename::search` caches each loaded source so each loads once. A source stays in
the cache after the last destination that can use it, and the cache fills even
when only one destination is left to compare. The `limit²` cap on sources ×
destinations bounds the comparisons, and through them the bytes held, but the
held bytes reach the sum of every candidate source.

Fixed: the search finds, for each source, the last added file whose size it can
match, and drops the source's bytes after that comparison. Results, the
load-once rule and jj's tie-breaking stay as they are. No byte budget: one that
ends the search with an error would make triad find different renames from jj
and git. Tests: `with_one_added_file_each_deleted_file_goes_after_its_comparison`
and `a_source_goes_once_no_later_added_file_can_match_it_by_size`.

## R5. Output stamps read the whole file to hash it

`Stamp::read` read the whole output file to hash it.

Fixed: it hashes the file 64 KiB at a time. Test:
`a_file_longer_than_a_read_reads_as_the_stamp_of_all_its_bytes`.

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

Fixed: `show` and `deliver` write stdout and flush it; a failure exits 3 with a
message on stderr, and a broken pipe keeps the computed code. `report` writes
stderr best-effort. Tests in `merge-cli`'s `lib.rs` inject a writer that fails
with ENOSPC, at once and after a prefix, and with a broken pipe.

## Order

1. R1: `fix(app): keep the diff window open for edits made during Save & Exit`
2. R6: `fix(cli): exit 3 when a result cannot be written to stdout`
3. R3: `perf: read badge offsets in one pass and find each glyph's shift by binary search`
4. R4: `perf(core): drop a rename source after its last comparison`
5. R5: `perf(session): hash an output stamp through a fixed buffer`
