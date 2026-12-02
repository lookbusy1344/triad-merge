# triad — plan

Where the project stands and what comes next. [SPEC.md](SPEC.md) sets the behaviour, [DESIGN.md](DESIGN.md) holds the design of what is built (parts A–F), [PLAN-diff-editor.md](PLAN-diff-editor.md) holds part H while it is open; part I, the jj-native features, is in `DESIGN.md`. Parts G, J and K are below. A reference such as §B5.8 names part B, section 5.8, in whichever file holds that part. jj holds the history.

## 1. Status

As of 2026-12-02.

Every read of content, files, pipes and repository blobs, stops at `max-file-size-mib`, default 256 MiB (`DESIGN.md` §A4.2).

Each git save stages the current resolution or restores the original conflict stages, while the index and the stopped operation are still triad's. A jj snapshot of an immutable `@` writes a new commit on it, as jj does. Every jj save of a working-copy file is snapshotted, including one jj holds as text. A jj save with markers after a resolved save of the same merge puts the conflict back while `@` is the same change and holds that resolution. A jj save holds one snapshot and locks the session through preview, confirmation and write, and writes only while the repository is at the operation its preview read. A jj save that leaves the working copy stale offers to update it through jj-lib, as `jj workspace update-stale` does. A diff save refuses both sides when they name one file and hold different text. File watches follow each file's symlink chain, retain watches on its links and update subscriptions when a link changes.

| Milestone | State | Part |
|---|---|---|
| M1 `merge-core` and headless CLI | Done | §A4 |
| M2 `merge-view` | Done | §A5 |
| M3 GUI release 1, macOS | Done, except the spoken VoiceOver steps of the release checklist | §A6 |
| M4 tool integration, local macOS release | Done; release checklist step 6 needs a rerun on jj, since `jj diff --tool` saves the right side to the working copy (§A6.5) | §A7 |
| Beta, macOS | Open: testers build `triad.app` and install it in `/Applications` | §A7.4 |
| M4b Linux and Windows | Linux test machine and packages build. Linux checked on screen on GNOME Wayland, in an Ubuntu 24.04 ARM64 VM on software Vulkan (§E7.1): the full test suite passes, and the merge, diff, directory, open and About windows draw, size and take input correctly. The stack, history, absorb and evolog windows share the directory window's frame (`tool_window`). Windows 11 x64 checked on a real machine: the windows on screen, and tool runs from `git mergetool`, `git difftool`, `jj resolve` and `jj diff --tool`. Final checks need hardware, Windows a certificate | §E7, §3 |
| Merge semantics | Done: jj's merge, word level, refinements, syntax-aware boundaries | B |
| M5 chunk origin | Done, with revision chips | C |
| M6 native resolution | Done: git stages a resolved save; jj snapshots before the read and after each save. ⌘S saves and keeps the merge open, each save recorded; ⌘Q saves and exits. A diff-window save in triad's own jj runs snapshots the working copy | D |
| M7 syntax highlighting | Done: Rust, Go, C#, Python, Swift, Java, Kotlin, HTML, JavaScript, TypeScript, TSX, JSON, YAML, TOML, CSS, C, C++, Markdown, Bash, Zig; by extension, else by a script's `#!` line | F |
| p4merge parity | Done | E |
| Review and diff features | Bulk takes (§G3), line endings, case, ignore patterns and two-way blank lines in comparison (§G4), collapsed unchanged regions in both windows (§G2) and moved blocks in the diff window and `diff --inspect` (§G5) done; §G6 done: the files that differ between two directories, or between a revision and the working copy (`diff`, `diff --rev`), in the directory window and printed by `diff --inspect`, and from `jj diff --tool` and `git difftool -d`, with renames and copies paired as jj pairs them; text that is not UTF-8 read and saved as Windows-1252, one fallback for all of a merge's inputs and both sides of a diff (§G17); UTF-16 without a BOM read and saved without one (§A4.2); invisible characters drawn as code points and odd spaces shaded in every pane, and escaped in terminal output and the windows' chrome (§A6.8); conflict markers read up to 16 sides and 8 marker lengths, and a label ends at its first line break (spec §4.4, §7.4); a `--unified` patch into a pipe or a file keeps each line's bytes; moved and duplicated blocks in the merge window and `inspect`, with a suggestion to drop a duplicate (§G16), done; visible whitespace in every pane (§G10) done; line picks inside a region, from the top panes' line numbers and Pick Selected Lines (§G8), done; a reload from disk keeps the caret and the view on their lines, and the merge window warns at once when another program changes OUTPUT (spec §6.1, §6.2), done; patch export (§G11) done: `diff --inspect --unified[=N]`, and Copy as Patch and Copy Difference as Patch in the diff window, matching `git diff` byte for byte wherever the two diffs pick the same hunks; a unified view in the diff window (§G9) done; intra-line marks skip line pairs under the `intraline-similarity` floor, in both windows; the rest open | G |
| Languages | Done: the windows and their error details in English, Spanish, simplified and traditional Chinese, Japanese, Korean, German, French, Brazilian Portuguese, Ukrainian, Polish, Dutch, Swedish and Russian, from Fluent catalogues, set by `ui-language` or the system; gpui-component's own text, such as Replace and a field's right-click menu, from triad's catalogues; on macOS the system's own controls follow the system's language | §E3.6 |
| Look after Zed | Done: chrome in the UI font, the Zed status bar, raised surfaces (Go to Line as Zed's card, the menus, the prompt), a 1 px current-region frame, a softer ruler, one style for errors and warnings, and on macOS the toolbar in the title bar | `docs/STYLE.md` |
| Diff editor: `jj split`, `jj squash -i`; `stage` for git | Planned | H |
| Layering: the session layer under both front ends, whole | Done | `docs/ARCHITECTURE.md` |
| Repository backends: a registry in `merge-session`; a third VCS takes a backend crate, a `Backend` module and a conformance fixture | Done | `docs/ARCHITECTURE.md` §4.3, `DESIGN.md` §A13.6 |
| jj-native features | Done: conflicts across a stack (`stack`, `resolve -r`), operation-log history (`history`, `diff --op`) and absorb by hunk (`absorb`); the stack window, with a preview of a save's effect on the descendants, a confirmation before a save changes them, a banner in the merge window naming the listed commit an inherited conflict arises in, untouched inherited paths muted, and inherited conflict regions in the merge window grey (`color-inherited`); the history window; the absorb window, by hunk; these windows and the directory window share one frame after Zed's panels (`docs/STYLE.md`): a header with a count and the buttons, status icons with tooltips that name each state and file-name-first paths, keys for the lists, and Escape and Cancel to close; the conflict badge names the sides a conflict keeps; absorb, `resolve -r` and the default revset aliases checked against jj's CLI (§I5); `stack`, `resolve -r`, `history`, `absorb` and a three-sided save checked through the built binary in scenario repositories (`script/test-jj-repos`) | I |
| Evolog: versions of a change, interdiff, earlier resolutions | Spec set (§7.5.4, §7.5.5); the evolog walk (§K1), `evolog` and `diff --since` on the command line (§K2) and in the evolog, directory and diff windows (§K3), the resolution index (§K4) and `resolve --reuse --headless` (§K5) done (§I6, §I7); reuse in the merge window dropped (§K5) | K |

The conformance suite runs on git, jj and internal jj repositories, and six of its checks on jj's experimental simple store (§A7.1). Every spec §9 target is met (§A6.7). Toolchain: stable Rust 1.100, with `rust-version` 1.100. Dependencies: jj-lib and jj-core 0.47.1 on gix 0.90; gpui-kit 0.8.1 with the vendored `gpui-base` patch; `jj-local-util` vendored with a test-only feature that leaves out jj's flush to disk, so the full suite takes 17 s on macOS (§A13.5); gpui-kit 0.9 is not adopted (`docs/gpui-kit-issues.md`).

CI: `triad.yml` tests on Linux, macOS and Windows; `bench.yml` and `audit.yml` run weekly. All three pass on GitHub's runners; Linux and macOS also under `act`. On the Windows runner, tests that build jj repositories run about 40 times slower than on Linux: `vcs-jj`'s jj tests take 292 s of test time there and 7 s on Linux, while `vcs-git`'s take 8 s. Defender is off in the runner image. The cause is open (§3). `release.yml` runs on a `v*` tag that matches the workspace version: it runs `triad.yml`'s checks and tests on the three platforms and on Linux and Windows ARM64 runners, and only when they pass builds `triad.app` for macOS ARM64, a zip of both binaries for Windows x64 and ARM64 and the smoke-tested Linux x64 and ARM64 packages, and publishes them as a release. v0.4.0 is the latest.

The commit and push gates run on Windows under Git Bash, without a time limit: the quick profile takes 102 s there (§A13.5). Their script tests pass on Windows and macOS; on Linux CI runs `script/check-workspace`.

Build profiles (root `Cargo.toml`): `release` aborts on panic and strips symbols, 37.5 MB on macOS ARM64, 1 min clean; `script/macos-app`, `script/measure-app` and the benchmarks use it. `dist` adds fat LTO and one codegen unit, 35.4 MB, 3 min; `script/package`, `script/macos-app dist` and `release.yml` use it.

## 2. Next steps

In order. Each is one or more commits.

1. **Close M3.** Skipped for now by the owner. The spoken VoiceOver steps of `docs/release-checklist.md`, with the owner at the machine: every control reachable and named, a pick toggled from VoiceOver, the result's text read. Rerun checklist step 6 on jj.
2. **Screen-reader support** (part J). Skipped for now by the owner: live status, conflict regions, scrolling the row table, in the order of §J7.
3. **Review and diff features** (part G): §G7 and §G12–§G14.
4. **More grammars,** one commit each: Ruby, PHP and SQL.
5. **M4b** (§3) once the owner has the machines and the certificate.
6. **Diff editor** (part H), in the order of §H12: `triad-merge edit`, file by file, first.

## 3. Outstanding work

| Work | Blocked on | Where |
|---|---|---|
| Whitespace symbols in the editors read each space's x with a scan from the line's first glyph: a long line of spaces with whitespace shown costs O(spaces × glyphs) per layout | — | `char_marks::whitespace_symbols`, `InputLine::x_for_index` |
| A diff-window reload that fails, unreadable or past the byte limits, changes nothing and tells the user nothing; the pane goes stale. A banner naming the cause? | Owner's choice | spec §6.1; `DiffSession::disk_text` |
| Release checklist: spoken VoiceOver steps | The owner | §2 |
| Linux: the windows on GNOME X11; the accessibility tree; the config path and file watcher; release checklist and spec §9 on the Linux reference machine | A Linux desktop with a GPU for spec §9 | §E7.1 |
| Linux packages: triad's MIT licence file and dependency notices | The release | §E7.1 |
| Windows: MSI through `cargo-wix`, Authenticode signing, winget manifest; `images/triad.ico` in both binaries as icon resource 1, which GPUI's window class loads, through a build script with a resource crate; IME and file watching on x64 and ARM64; rendering and tool runs on ARM64; release checklist and spec §9 | An ARM64 machine, a certificate, permission to install `cargo-wix` | §E7.2 |
| Windows ARM64 in per-push CI (`windows-11-arm`), before version 1.0; a release tests on it already | — | `.github/workflows/triad.yml` |
| First ARM64 release run: `release.yml` by `workflow_dispatch`, to see the `windows-11-arm` and `ubuntu-24.04-arm` jobs pass | — | `.github/workflows/release.yml` |
| Windows CI: find why jj repository tests run about 40 times slower than on Linux. First check: the next `triad.yml` run, since jj-lib's flush to disk, `FlushFileBuffers` on Windows, is now off in tests (`DESIGN.md` §A13.5); next, fixtures on D: through `TMP` and `TEMP`, then jj-lib's file lock under parallel tests | A CI run per check | §1, `.github/workflows/triad.yml` |
| Per-command scans in `MergeWindow::refresh`: bands, placeholders, status counts; a pick at 1M costs 4.4 / 6.3 ms mean / max | A measurement that calls for them | §A6.7 |
| Whole-text copies: `Recompute::run`, `MergeDocument::output` (both off the UI thread), 8-byte line starts | A measurement that calls for them | §A6.7 |
| A `script/measure-app` mode with the origin column shown, to time the result's labels after a pause at 1M lines | — | §C5.4 |
| Intra-line pairing by alignment: pair a changed region's lines by similarity, not by position, so an inserted line does not shift every pair after it. It does not fix a file whose every line changes indentation: the line diff anchors on blank lines there and faces each function with the next; `ignore-whitespace = amount` aligns such files | The owner's decision | spec §5, §A4.7 |
| `DiffScroll`: the diff window's seven scroll fields in one component, as `PaneScroll` | A diff scroll bug | §A13.3 |
| The two-way diff under histogram on a line repeated on every few lines, such as `}`: 2.1 s at 100k lines against Myers's 29 ms (`diff-load-braced`) | — | §A4.7 |
| A histogram diff that gives git's hunks faster: 1.5 s against jj's 70 ms on the 100k-line `deep` triple | — | §B6 |
| Deep refinement under jj semantics on one core: `load-deep-rust` at 1M lines takes 517 ms at `main` against 491 ms at the 2026-11-09 import, on the same toolchain; `load-jj` moved under 3%. Parallel refinement hides it (458 ms); bisect it as `align`'s was | — | §B6 |
| `cargo bench -p merge-cli --bench annotate`: building the 10 000-commit jj history takes over 25 minutes, so the jj row of §C5.5 dates from 2026-10-29. First check: the colocated default fixture exporting to git on each commit | — | §C5.5 |
| A sideways scrollbar for the top panes: a `ScrollbarHandle` over `Sideways` | — | §E4.4 |
| A `script/measure-app` mode with a search query open | — | §A14 |
| The result's search panel in triad's 12 px chrome | A gpui-component release that styles it, or vendoring the crate | `docs/gpui-kit-issues.md` |
| More grammars | — | §2 |
| Razor | A grammar that covers its code blocks | §F1 |
| Unusual characters checked on screen with the platform shapers: badges and shades in the top panes and the editors, escapes in titles, headings, list rows and tooltips, and no reordering around a masked bidirectional control | The owner at the machine | §A6.8 |
| Lookalike letters, such as Cyrillic а for Latin a: a confusables table and a rule for text in other scripts | Owner's choice | §A6.8 |
| Mutation testing beyond `merge-core`'s `markers`, `journal`, `jj`, `unusual`, `suggest`, `rename` and `patch`, where `cargo mutants` leaves only an equivalent mutant (`jj.rs`, `LineKeys::hash`): the rest of `merge-core`, then `merge-session`, `vcs-git` and `vcs-jj`. A full `merge-core` run takes 15 to 20 minutes at `-j 4` | — | `script/checks` |
| Fuzzing | After release 1; `cargo-fuzz` needs nightly | spec §8.9 |
| Screen-reader support: status announcements, conflict regions, scrolling the row table, the accessibility tree in headless tests, a keyboard and contrast audit | §J1 needs the owner at the machine | J |
| gpui-kit 0.9: build, rebase the patch, measure | — | `docs/gpui-kit-issues.md` |
| A git save keeps no resolve-undo (`REUC`) record and drops those of other paths, so `git checkout -m` cannot recreate the conflict. Record the loaded stages and keep the others once gix writes the extension | A gix release whose index writer writes `REUC` | `docs/gix-issues.md` |
| Move the `gpui-base` patch from `vendor/` to a fork of gpui-kit, as a branch named by `rev` in `[patch.crates-io]`, at the gpui-kit 0.9 rebase. The vendored copy is 108k lines; the patch touches 22 of its 199 files. The fork moves the vendor tests to its CI, needs a git source allowed in `deny.toml`, and splits each editor change into two commits | Owner's choice; the patch settling | `vendor/gpui-base/PATCHES.md` |
| Offer upstream the patch's generic fixes, to shrink it to triad's features (spacers, gutter marks, line labels, hidden lines, char marks): tab stops, the search anchor, the double line-tree build, the idle cursor, the README test | The owner; triad's rules forbid agent reports upstream | `vendor/gpui-base/PATCHES.md` |
| Merge window folds: the untouched lines of an unchanged region whose result is edited | A line diff of the region | §G2 |
| Ruler marks with folds: the marks keep their place in the whole file while the thumb follows display rows | A choice between the two | §G2 |
| A key that opens the fold next to the caret | — | §G2 |
| A `fallback-encoding` setting to turn the Windows-1252 fallback off | Someone who needs it off | §G17 |
| A save through a symbolic link at OUTPUT writes the link's target, wherever it points. Refuse a target outside the repository root under `resolve`? | Owner's choice | `merge-session::io` |
| Typed errors in place of `String` where `merge-app`'s background tasks hand an error to the UI thread: `dir_window`, `open_dialog`, `evolog_window`, `history_window`, `stack_window` | — | §A6 |
| Review and diff features: blank lines in a merge (§G4), §G7, §G12–§G14 | Owner's choice on §G15's open point for §G4 | G |
| Diff editor, §H4–§H10 | Owner's choices on §H13's open points | `PLAN-diff-editor.md` |
| An oracle for `diff --since` from `jj interdiff --git`, through `script/gen-jj-cli-oracle` | — | §K2 |
| The absorb oracle's generator builds text files only: no renames, executable bits, symlinks, conflicted inputs or immutable commits | — | §I5 |
| jj-cli's config defaults other than the revset aliases: none checked for whether triad depends on one | — | §I5 |
| Absorb: split one hunk between commits | Part H's line selection (§H6) | §I4 |
| Internal jj repositories: a jj command that commits between triad's load and its commit leaves two operation heads, which triad refuses until jj's next command merges them | — | §D5.5 |
| The stack, history and absorb windows checked on screen: layout, keys, focus and the accessibility tree; their tests run headless only. `script/gen-jj-repo` builds a repository for each (`docs/test-repos.md`) | — | §I2, §I3, §I4 |
| Translations checked by native speakers | Reviewers | §E3.6 |
| macOS file dialogs and menus seen in a language other than English | A run of the bundled app with the system set to that language | §E3.6 |
| The CJK text checked on screen on Linux and Windows: font fallback in the chrome and the status bar | Linux and Windows machines | §E3.6, §E7 |
| Visible whitespace checked on screen: the symbols' fonts and places in the editors and the top panes | The owner at the machine | §G10 |
| The directory window checked on screen, from `jj diff --tool`, `git difftool -d` and `triad-merge diff`: layout, keys, focus and the accessibility tree | The owner at the machine | §G6 |

## 4. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| gpui-component API churn on upgrade | Rework in `merge-app` | Exact pin; upgrade as a separate task; `merge-app` stays thin |
| The vendored editor patch drifts from new gpui-kit releases | Rework on upgrade | Keep the patch small and listed in `PATCHES.md` |
| Editor slow paths: very long lines, many cursors | Missed spec §9 targets | Benchmarks and `script/measure-app`; intra-line diffs capped |
| Editor and core text drift apart | Wrong output bytes | The core is the source of truth; tests compare the editor's rope with the core's after each command |
| jj-lib API changes between releases | `vcs-jj` breaks on bump | Exact pin; the conformance suite gates each bump |
| `vcs-jj` re-implements jj-cli behaviour: the end of a transaction in `JjRepository::rewrite`, the default revset aliases, absorb's hunk split | A jj upgrade changes jj's behaviour and triad's silently departs from it | Oracles from jj's CLI, pinned to the jj-lib version in `Cargo.lock`, cover the aliases, absorb and `resolve -r` (§I5); regenerating them needs the pinned jj on `PATH` |
| gix and jj-lib disagree on gix version | Two gix copies | `vcs-git` pinned to jj-lib's gix; `script/check-workspace` fails on two |
| Windows GUI and console split surprises git or jj | Lost exit codes or stderr | §A4.13 tests in CI; manual check in M4b |
| Linux desktop rendering | Poor Linux experience | GNOME Wayland checked on screen in a VM (§E7.1); X11 and GPU hardware remain; record in `gpui-kit-issues.md` |
| Build time and disk use grow with the dependency tree | Slow iteration | §A13.5; the quick pre-commit profile |

## G. Review and diff features

Features other merge and diff tools have and triad lacks, from a comparison with Beyond Compare, Araxis Merge, Kaleidoscope, Meld, KDiff3, IntelliJ and VS Code. None blocks the beta.

Order: G2–G6, then G16, then G17 (step 1 done), then G7–G10, then G11–G14. Each section is one or more commits and updates the spec when it lands. Every comparison rule keeps spec §4.2's rule: it changes which lines count as equal, never the output bytes.

Out of scope: image and binary comparison, encodings other than UTF-8, UTF-16 and Windows-1252, printing, HTML reports.

### G2 Collapse unchanged regions

The main way to move through a large file with few changes; every tool compared has it. Spec §5 sets the behaviour; `DESIGN.md` §A6.5 holds the design.

- Diff window: done. Settings `collapse-unchanged` and `context-lines`, View → Collapse Unchanged (⌘U), fold rows that open on a click, edits and search matches that open their fold.
- Merge window: done. One fold row across the top panes, the result's lines hidden behind a spacer row, folds that open on a click in either pane, on Go to Line, and on a search match in hidden lines; ⌘U and the settings as in the diff window.
- Open: a key that opens the fold next to the caret; ruler marks in display rows while folds are collapsed; in the merge window, folding the untouched lines of an unchanged region whose result is edited, which needs a line diff of the region.

### G3 Bulk resolution

Done: `Command::PickAll` with `PickScope::Unresolved` and `PickScope::All` (spec §6.3), one undo step and one journal command each.

### G4 Comparison filters

Each filter applies when lines are interned (`diff::line_key`), under both semantics, beside the whitespace mode. Done: line endings (`merge-ignore-line-endings`, `diff-ignore-line-endings`), `ignore-case`, full Unicode case folding, and `ignore-pattern`, regular expressions whose matches lines drop before comparison; each has its own status bar item in both windows (spec §4.2). `diff-ignore-blank-lines`: in the two-way diff, a change made only of blank lines is an `Ignored` region, no difference (spec §4.2, §4.6).

- Open: blank lines in a merge. There they change which hunks touch, and so which regions conflict.
- Output bytes follow spec §4.2. The status bar shows one item per filter in force, `unlike git` or `unlike jj`. The git oracle runs without filters.
- Tests: per filter, the equality decision and the output bytes; filters with each whitespace mode; an invalid and an empty-matching pattern; a pattern that empties a line.

### G5 Moved code in the two-way diff

Done: the matcher, `diff2::moves` (spec §4.6, `DESIGN.md` §A4.7), recomputed and installed with the regions; `moves` in `diff --inspect` (`docs/json-schema.md`); both ends in the move tone on the bands and the ruler, with an `M` gutter mark and a pill naming the other end's line, each of which, as Go to Other End of Move (⇧⌘M) does, goes to the block's first line at the other end (spec §5, `DESIGN.md` §A6.5).

- Later: near matches, and a moved block that was also edited, with an intra-line diff.

### G6 Directory diff

- Done: `merge_session::dir_diff` lists the files that differ (added, deleted, modified; text, binary, undecodable or special) and `diff --inspect LEFT_DIR RIGHT_DIR` prints them (spec §6.1, `docs/json-schema.md`).
- Done: `triad-merge diff LEFT_DIR RIGHT_DIR` opens the directory window, a list window as the history window is (spec §6.1, `DESIGN.md` §A6.9). A text file opens in the diff window, one at a time; closing it lists the files again. Edits save per file; a right file that copies jj's working copy saves to the working copy.
- Done: `install --jj` writes `diff-invocation-mode = "dir"`, so `jj diff --tool triad` opens the directory window. `git difftool -d` runs git's existing `cmd` with two directories and an empty `$MERGED`, and its right directory links the working-tree files at absolute paths; checked with jj 0.47.1 and git through `diff --inspect` as the tool (spec §7.1).
- Done: `triad-merge diff [--rev REV]` lists the working copy's changes against `@-`, `HEAD` or REV in the directory window, and `diff --inspect` prints them. jj snapshots first; git counts staged and unstaged changes to tracked files. `Repository::changed_paths` gives the candidates, in the conformance suite; the session compares bytes (spec §6.1, `DESIGN.md` §A6.9).
- Done: renames and moves, in every mode, by `merge_core::rename`: jj's rule through gix, ordered by git's blob ID, so the listing matches `jj diff --summary`; checked against jj 0.47.1 on ties, the 50 % boundary, empty and binary files (spec §6.1, `DESIGN.md` §A6.9).
- Done: copies from modified files, as jj finds them, in every mode, by `merge_core::rename::copies`; checked against jj 0.47.1 on 55 copies (spec §6.1, `DESIGN.md` §A6.9).
- Folder merges stay out (spec §1.1).

### G7 Alignment points

- The user links a line in one pane to a line in another (right-click → Align With…, or a key on two carets). The diff runs on the pieces between links; no region crosses one. Links show as gutter marks, last for the session, and the journal records them.
- In a merge, links between base and a side constrain that side's diff, which changes which regions conflict, so the status bar shows `aligned by hand, unlike git` or `unlike jj`.
- A link that crosses another is refused.
- Tests: a link splits a region at the hand-computed place; crossing links; a link on lines already matched changes nothing; undo of a link.

### G8 Line picks inside a conflict

- Each line of a side in a conflict gets a hit target in the top pane. Picked lines go into the result in click order.
- A new resolution, `Lines(Vec<(Source, Range)>)`, toggles line by line and keeps each line's origin (§G15).
- Steps:
  1. Done: `Resolution::Lines`, `Command::ToggleLines` and `MergeDocument::line_selection` in `merge-core` (`line_pick`), the marks and line origins of picked lines in `merge-view`, journal format 13 (spec §4.4).
  2. Done: the top panes. Each line number in a region that differs toggles its line, shift-click the run from the line pressed last, and Pick Selected Lines (⇧⌘L) the lines a top-pane selection touches; a picked line's number is bold in its pane's tone (spec §5, `docs/STYLE.md`). The top panes have no caret, so the key acts on the selection.
- Tests: every order of picks across two sides; toggling a line off; a line without a newline before another pick (spec §4.4); undo.

### G9 Unified view in the diff window

Done: View → Unified and `diff-layout`, a read-only pane with both sides' line numbers (spec §5, `DESIGN.md` §A6.11).

### G10 Visible whitespace

Done: View → Show Whitespace (⌘E), the toolbar's Whitespace button and `show-whitespace`, in every pane (spec §5, `DESIGN.md` §A6.10).

### G11 Patch export

Done: `diff --inspect --unified[=N]` and Edit → Copy as Patch and Copy Difference as Patch in the diff window (spec §6.1, `DESIGN.md` §A4.7). The oracle is `git diff --no-index` on the corpus pairs, histogram with the indent heuristic (`DESIGN.md` §A4.8).

### G12 Swap sides

View → Swap Sides in the diff window: the panes, their read-only flags, titles and undo histories change places. The merge window has none: left and right come from the VCS.

### G13 Merge window reload

The merge window watches its inputs as the diff window does (spec §6.1). A change asks Keep Mine (first) or Reload; Reload rebuilds the merge and drops the resolutions. Low value: git and jj pass copies that do not change. The merge window watches OUTPUT already: a change by another program shows a banner and asks once whether to go on (spec §6.2).

### G14 Standard input

`triad-merge diff - FILE` reads one side from stdin, read-only and titled `stdin`. The open dialog's Diff tab takes `Clipboard` in a slot.

### G16 Moved code in the merge window

Shows how blocks moved, from base to a side or between the sides, in the merge window's top panes, and warns where a clean merge holds a block twice. Builds on §G5's matcher and Carry Edit's rule (spec §4.4), so all three agree on what a move is.

**Kinds of move.**

1. **Base to one side.** A side deletes a block of base lines and inserts it at one other place. `diff2::moves` runs on the base→left changes and on the base→right changes, under the merge's whitespace mode and filters. A block moved on one side and edited on the other is Carry Edit's case and keeps its suggestion; the move shows as well.
2. **The same move on both sides, to different places.** Both sides delete the block, which merges cleanly at the origin, and each inserts it at a different place, each insert clean. The result holds the block twice and no region conflicts; git and jj merge it the same way. Both moves show, and the pair is a duplicate.
3. **The same new text on both sides, at different places.** No origin in base. Left's inserted blocks are matched against right's inserted lines as kind 1 matches; a match at exactly one place is a duplicate. Inserts the merge already joins as `BothSame` are one region and no duplicate.

**Drawing.**

- Each end takes the move tone on the bands, in place of its side's colour, as in the diff window. The merge ruler marks the result's regions, where a conflict's tone must stay readable, so moves leave it.
- No `M` gutter mark: the top panes' gutter holds the pick targets.
- Pills sit in the pane of the side that moved, at both ends: on the origin's first row, `↓ L40`, and on the destination's first row, `↑ B12`. Both ends lie in one pane, so the arrow points up or down by region order. The base pane is hidden by default, so a pill there would rarely show. A move on both sides has a pill in each side's pane. Pill size, place and colours follow spec §5's two-way mode, through the shared `move_pill`.
- A press on a pill, or Go to Other End of Move (⇧⌘M) with the current region at one end, goes to the other end as a jump does, with its blink. Going to an end named by a base line shows the base pane first when it hides.
- While the base pane shows, each move's base lines are an end there, untinted, with a pill to the side's copy; a block both sides move gets both pills on one row.
- The result shows no move; its bands and marks name each line's input. `STYLE.md` § Moved blocks holds the look.
- The result pane draws no move: it is an editor, and its regions follow the edits. A duplicate is the exception, since it is about the result's own text: both copies mark the ruler, their tone inside a conflict-tone outline, and the status bar counts them, `2 duplicated blocks`.

**Data.** A move names its side, its base lines and its lines in the side: input lines, which never change, so edits that join the result's regions leave it. `MergeDocument` finds the moves once at load. `merge-view` places their ends by pane and row. A duplicate names the lines of both copies in their sides. `inspect` prints `moves` and `duplicates` (`docs/json-schema.md`).

**Steps.**

1. Done: kinds 1 and 2 as moves: `merge3::side_moves`, found once at load by input lines; `merge_view::moves`; bands, pills and ⇧⌘M in the merge window; `moves` in `inspect` (spec §4.3, §5, `DESIGN.md` §A4.4, §A6.2).
2. Done: duplicates, kinds 2 and 3: `merge3::duplicates`, found at load, held while each copy's region takes its side's text; outlined ruler marks, the status bar count, `duplicates` in `inspect` (spec §4.3, §5, `DESIGN.md` §A4.4, §E4).
3. A suggestion that drops one copy of a duplicate, if §G15 decides for it.

**Tests.** Expected moves come from hand-built triples, under both semantics: a move on the left, on the right, on both sides to the same place and to different places, a block that matches at two places (no move), a block of blank lines (no move), a move beside the other side's change, a move with an edit on the other side (move and Carry Edit both), a whitespace mode. A merge of more than two sides finds no moves: jj pairs no base with a side. `fixtures/demo/moved_*.py` holds every case for trying by hand (`fixtures/demo/README.md`), and `inspect`'s and Carry Edit's tests pin what it finds. Duplicates: a block moved to two places, new text added at two places, a copy of a block the other side moves, a block inside the other side's larger insert, and none for a move to one place, a block one side adds twice, blank lines or a block inside a conflict.

### G17 Windows-1252 fallback

A file that is not valid UTF-8 and has no byte order mark decodes as Windows-1252, in every mode: merge, diff, `resolve`, `stack`, `history`, `absorb` and the directory listings. git and jj merge its bytes, and so does triad. Legacy files hold it: Java `.properties` before Java 9, Windows-era source with accented comments, SQL scripts, CSV exports.

**Why Windows-1252.** Files called Latin-1 are nearly always Windows-1252: their curly quotes, `€` and dashes sit at 0x80–0x9F, which Latin-1 gives to C1 controls. With its five unassigned bytes (0x81, 0x8D, 0x8F, 0x90, 0x9D) decoded as the C1 controls of the same value, as WHATWG's index and `encoding_rs` do, each of the 256 bytes maps to one character and back. Decoding never fails and loses nothing, so a byte no one edits saves as it was, and a line-level merge of the decoded text gives the bytes git and jj give. Spec §8's reason for refusing, that lossy decoding corrupts the output, does not hold for it.

**Risks.** A file in another legacy encoding, such as Windows-1251 or Shift-JIS, also decodes, and shows garbled; its bytes still round-trip, and the status bar names `windows-1252`. Word-level merging and intra-line diffs on such a file can split a character's bytes; both apply to text that is not Windows-1252 only.

**Steps.**

1. Done: decoding and saving (spec §4.1, §6.2, `DESIGN.md` §A4.2). A `Windows1252` variant of `merge_core::text::Encoding`, tried after UTF-8 fails; `Text::check` takes it, so the listings open such files. `Encoding::encode` returns a `Result`: a character Windows-1252 cannot hold refuses the save, naming the character and its line, in Save & Exit, Save Copy As, the diff window's save and headless output. A conflict marker whose label holds such a character is written without the label. The recovery journal, the own-write check (`own_writes`) and line origins (`origin`) take the fallible encode. Spec §4.1, §6.2, §8 and §13 change with it. triad holds the 32-entry table for 0x80–0x9F; `encoding_rs` checks it in a test.
2. A `fallback-encoding` setting, `"windows-1252"` by default or `"none"` for today's refusal, passed to every decode. Only if someone needs it off: about half a day.

**Tests.** Expected bytes by hand: every byte 0x00–0xFF but NUL decodes and encodes back to itself, the five unassigned bytes included; a Latin-1 file with `ë` and a Windows-1252 file with curly quotes and `€` merge to the bytes `git merge-file` writes; UTF-8 and BOM files decode as before; a file with a NUL stays binary; typing `ł` or an emoji into a Windows-1252 result refuses Save & Exit and Save Copy As and names it, with OUTPUT unchanged; a label with an emoji leaves the marker without its label; mixed inputs warn; the directory demo's `names-latin1.txt` lists as text and opens.

### G15 Decisions

- **G2 default:** `collapse-unchanged` is `false`. The merge window moves by conflict, and next and previous conflict already pass the unchanged text; resolving a conflict needs the code around it. Folding in the result editor carries the most risk: edits in a fold, undo, search and scroll sync.
- **G2 order:** the diff window first, then the merge window. A diff with few changes is where folding helps most, and part H's diff editor needs it. Two editors and no aligned top panes make it the smaller step, and it settles the editor patch the merge window reuses.

- **G4 case:** full Unicode case folding (`CaseFolding.txt` C and F), not ASCII only. Search folds ASCII only; it may follow later.
- **G4 blank lines:** two-way diff only, under the key `diff-ignore-blank-lines`, named as `diff-ignore-line-endings` is. Blank lines in a merge change which regions conflict and wait for their own design.
- **G6 renames:** one matcher in triad for every mode, following jj where jj and git differ: renames, and copies from modified files, at jj's fixed 50 %. jj's dir mode and git's dir diff pass two plain directories with no copy information, so matching by content serves all three.
- **G17 encoding:** Windows-1252 as a fallback after UTF-8, on with no setting; no detection by guessing (`chardetng`), since a wrong guess saves in the wrong encoding, and Windows-1252's exact round trip keeps every byte whatever the file holds. A setting follows only if needed.
- **G6 layout:** a list window that opens the diff window, as the history and stack windows do. An in-window list needs the diff window to swap files in place, and can follow.
- **G5 minimum:** Carry Edit's rule, so the two matchers agree: a block with at least one non-blank line, found at exactly one place. `MOVE_MIN_LINES` is 1.

- **G16 duplicates:** decided. A duplicate is reported in the ruler, the status bar and `inspect`, and each copy suggests `Drop Duplicate of Line N`, which deletes that copy as one edit and one undo, as Carry Edit does; the user picks which place keeps the block.

- **G8 model:** decided. A new resolution, `Lines(Vec<(Source, Range)>)`, not picks that write `Edited` text: the region stays toggleable and keeps each line's origin.
- **G8 rules:** decided.
  - Picked lines go into the result in click order, as whole-side picks follow click order, so the sides' lines may interleave. A line picked just after its predecessor in the same source joins its run; a run picked over lines partly picked moves last, whole.
  - A line pick adds to a whole-side pick: each picked side becomes the run of all its lines, in the pick's order. Runs that are whole sources collapse to `Pick` in the same order, so each state has one form. A region's pick target replaces line picks with its whole source.
  - Base lines can be picked one at a time; their targets show while the base pane shows.
  - Turning off a conflict's last picked line leaves it unresolved, as with whole sources (spec §4.4).
  - A click toggles a line, a shift-click a range, and a key toggles the line under the top pane's caret.

Open: G4's blank lines in a merge.

## J. Screen-reader support

triad gives every control a role and a label (spec §6.5, `DESIGN.md` §A6.6). The gaps are in `docs/gpui-kit-issues.md`. None needs a change to GPUI except §J5: `A11ySubtreeBuilder::parent_node` hands an element's raw `accesskit::Node` to `a11y_synthetic_children`, so triad can set any AccessKit property, and `Window::on_a11y_action` takes any AccessKit action. Zed's GPUI has the same API and no more; Zed's editor exposes nothing to a screen reader, so it gives triad no pattern for its panes.

### J1 Baseline

Run the spoken VoiceOver steps of `docs/release-checklist.md` before any change (§2 step 1). Record what VoiceOver reads for the status bar, a conflict in the result, and the row table past the visible rows.

### J2 Status announcements

The status bars and the conflict badge take `Live::Polite`; the jj banner and the open dialog's error take `Live::Assertive`. AccessKit's macOS adapter (`accesskit_macos` 0.26.3, `src/event.rs`) announces a live node when it is added with a value or when its value changes; a change of label alone is silent. These nodes therefore carry their text as value as well as label. Tests: the node's `live` and `value` after a pick, a save and an error. Check by ear on macOS; check AT-SPI and UIA when M4b has the machines.

### J3 Conflict regions in the result

The result pane adds one synthetic node per region: its kind, its number ("region 2 of 3") and its state (resolved, unresolved, edited), with the line range. Its gutter letters follow from the same node. The diff window's change bands get the same treatment. Next and previous conflict move the screen reader's focus to the region's node. Tests: node count, names and order for `fixtures/demo`; names after a pick and after an undo.

### J4 Scrolling the row table

`uniform_list` builds only the rows on screen. The row table answers `ScrollDown`, `ScrollUp` and `ScrollIntoView` through `on_a11y_action`, and moves the merge window's scroll as a key would. Row and column indices stay in whole-file terms. Tests: dispatch each action and check the first visible row and the indices.

### J5 The tree in headless tests

GPUI's test window never turns accessibility on, so `Window::debug_a11y_tree_json` stays empty and tests read `test_support()` records. A patch to the test platform that turns it on lets `tests/a11y.rs` check the real tree, `live`, values and synthetic nodes included. Optional: §J2–§J4 can test through `test_support()` and a captured node, as `vendor/gpui-base/src/button.rs` does.

### J6 Keyboard and contrast audit

Every action reachable without the mouse in each window: merge, diff, open dialog, stack, history, absorb, settings banner. Region colours and gutter letters against WCAG 2.2 AA contrast (4.5:1 text, 3:1 non-text) in both themes. Findings become rows in §3.

### J7 Order

J1, J2, J3, J4, J6; J5 when a test of J2–J4 needs the real tree.

## K. Evolog features

Spec §7.5.4 and §7.5.5. Both rest on jj's evolog: the predecessors each operation records for the commits it rewrites. jj alone records them, so both ship for jj alone.

### K1 The evolog walk

`JjRepository::evolog(rev, limit)` in `vcs-jj`, outside `vcs::Repository`: snapshot, resolve `rev` to one commit, then jj-lib's `evolution::walk_predecessors` from it. Each version: the commit, its change, its operation's ID, end time and description, and whether it holds a conflict. Tests on colocated and internal repositories: snapshots of `@`, a `describe`, a rebase, a squash with two predecessors, `--limit`, a hidden commit's ID as the start, a revision naming several commits.

### K2 Interdiff on the command line

`JjRepository::interdiff_tree(old, new)`: jj-lib's `rewrite::rebase_to_dest_parent` of `old` onto `new`, as `jj interdiff` builds it. `merge-session` reads a path from the two trees, conflicted paths written with jj's markers, and lists changed paths with the directory diff's rename pairing. `merge-cli`: `diff --since`, `-r`, `evolog --list` and `--json`, with `--inspect` and `--json` for the listing. Done; the oracle from `jj interdiff` stays open (§3).

### K3 Interdiff in the windows

The evolog window from `tool_window` and `pick_list`, after the history window. The directory window and the diff window on two read-only trees, with the titles §7.5.4 gives. `No difference from the current version.` when the listing is empty. Done.

### K4 The resolution index

`merge-session`: walk the evolog for `PATH`, find each run of conflicted versions and the resolved version after it, merge the run's oldest conflict, and give each region its resolution by the neighbour rule. Key the regions as `merge_view::inherited` keys them. Cost: one tree lookup per version, as `history` (§I3), and a merge only per run. Tests: a rebase that brings a conflict back, a partial resolution over several snapshots, a region whose neighbour the resolution edits, two runs with different resolutions of one region, a conflict at the start and end of the file.

### K5 Reuse

`resolve --reuse --headless [--dry-run]`. Done. The merge window's offers (a pill, suggestions, a menu item, a status count) are dropped: jj carries a resolution through later rebases, so a matching conflict comes back only when a change returns to a conflicted version (§I7). The cost of the window parts outweighs that case.

### K6 Order

K1, then K2 and K4, which share K1 only, then K3 and K5. One commit per step, with `USER-GUIDE.md` and `DESIGN.md` part I updated as each command lands.
