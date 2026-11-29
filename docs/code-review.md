# Code review and repair plan

Review date: 2026-11-29. Each finding below is checked against the source. R1–R6 are fixed, including the resource bounds.

| ID | Verdict | Finding | Work area |
|---|---|---|---|
| R1 | Done | Save & Exit can drop edits made during the write | `merge-session`, `merge-app` |
| R2 | Done | Standalone trailing CRs hide with whitespace hidden | `merge-view`, vendored editor |
| R3 | Done | Badge layout scans the badge list for each glyph | vendored editor |
| R4 | Done | Rename matching keeps every loaded source to the end of the search | `merge-core` |
| R5 | Done | Content reads lack byte bounds; stamps allocate whole files | `merge-content`, session and backends |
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

## R2. Standalone carriage returns remain visible

Only the single CR immediately before LF belongs to the line ending. A CR at
EOF, an extra CR before CRLF and an interior CR draw as U+000D badges with
whitespace on or off. `tabs::split_ending` removes one LF and its optional CR.
The editor's paint and wrap paths distinguish LF-followed segments from EOF
and continuation segments. Whitespace symbols mark only the CR in CRLF.

Tests: `standalone_trailing_returns_are_content_with_whitespace_hidden`,
`standalone_trailing_returns_keep_badges_with_whitespace_shown`, and the vendor
GPUI test `standalone_returns_draw_badges_at_eof_and_before_crlf`.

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

The search keeps load-once caching and drops a source after the last added file
whose size it can match. A similarity pass holds at most 256 MiB: the added
file, the source it compares and the sources kept for later comparisons, by
declared length before a load and by actual length after it. A pass that would
hold more stops; the search drops its similar pairs and gives the exact matches
alone, as past the pair limit. An error here would leave `diff DIR DIR` with no
listing where jj lists the files. Results within the budget match jj's.

Tests: `with_one_added_file_each_deleted_file_goes_after_its_comparison`,
`a_source_goes_once_no_later_added_file_can_match_it_by_size`,
`a_pass_past_the_byte_budget_gives_the_exact_matches_alone`,
`similar_pairs_found_before_the_budget_runs_out_go_too`,
`actual_loaded_bytes_count_when_the_length_is_understated` and
`a_comparison_at_the_budget_keeps_its_exact_result`.

## R5. Content reads have byte limits

`merge-content` holds encoded-file, decoded-file and aggregate input limits.
Files are checked on their opened metadata and through a limit-plus-one reader.
Pipes use the same bounded reader; process substitution stays supported. A
named pipe still waits for its writer. gix blob headers are checked before the
blob read, jj's async file reads stop at the same byte bound, and decoded UTF-8
expansion is checked before allocation near the limit. Shared Windows-1252
fallback is checked before conversion; session alignment checks the aggregate.
Reloads check the projected size of both panes before conversion and keep both
when either budget would be exceeded.
Output stamps continue to hash through a fixed 64 KiB buffer.

Tests cover exact boundaries, expansion in Windows-1252 and UTF-16, shared
fallback expansion, aggregate overflow, read failures, a nonterminating reader,
a named pipe with a writer, and process substitution through the binary.

The limits count content bytes. They do not claim to cap total RSS: indexes,
ropes, algorithm state, allocator capacity and dependency internals add memory.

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

Resource-bound and CR regressions are checked by disabling their guards: ten
workspace tests and the vendor EOF badge test fail, then pass with the guards
restored. Disabling the reload guard also fails its own regression. The
headless oversized-file test checks exit 3 and unchanged output.

Validation: 3,919 workspace tests, 1,585 vendor tests and workspace doctests
pass. Light and dark visual checks show standalone CR badges with whitespace
hidden and shown, including wrapping. The 1M-line performance fixture fits the
input budgets. Clippy, the workspace checks and dependency checks pass.
