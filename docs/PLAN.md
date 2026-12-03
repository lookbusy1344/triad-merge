# triad — plan

[SPEC.md](SPEC.md) sets the behaviour. [DESIGN.md](DESIGN.md) holds the built design and measurements. This file holds the remaining work. [PLAN-diff-editor.md](PLAN-diff-editor.md) holds the deferred diff editor proposal, part H. Part and section numbers stay stable where other documents cite them. jj holds the history.

## 1. Status

As of 2026-12-03.

The merge and diff tool is built. v0.4.0, the workspace version, is the latest release. The focus is reliability, release checks and packaging.

| Area | State | Design |
|---|---|---|
| Engine and front ends | Headless CLI, merge and diff windows, directory diff, native saves, recovery, file watches and bounded reads built | Parts A, B, D |
| Review tools | Folding, comparison filters, line picks, unified diff, patch export, moved blocks and duplicate suggestions built | §A4, §A6; spec §4–§6 |
| Line origins and syntax | Revision chips and 20 highlighted languages built | Parts C, F |
| jj-native tools | Stack resolution, operation history, absorb, evolog, interdiff and headless resolution reuse built | Part I |
| Platforms | macOS, Linux and Windows builds; GNOME Wayland checked in a software-rendered VM; Windows x64 windows and tool integration checked on hardware | §E7 |
| Accessibility and languages | Labelled controls and 14 UI languages built; spoken screen-reader checks and native-speaker review remain | §A6.6, §E3.6; part J below |
| Release checks | Manual checks remain in §3.2. VoiceOver work is deferred by the owner | §A7; `release-checklist.md` |
| Beta, macOS | Open: testers build `triad.app` and install it in `/Applications` | §A7.4 |
| Diff editor | Proposal only; no `edit`, `stage`, `unstage` or `discard` command | Part H |

The conformance suite covers git, jj and internal jj repositories, with six checks on jj's experimental simple store. Recorded measurements meet spec §9 on the macOS reference machine (`DESIGN.md` §A6.7); Linux and Windows reference-machine measurements remain.

Toolchain: stable Rust 1.100, `rust-version` 1.100. Dependencies: jj-lib and jj-core 0.47.1, gix 0.90, gpui-kit 0.8.1. The vendored `gpui-base` editor patch and test-only `jj-local-util` flush patch are documented in their `PATCHES.md` files. Dependency issues live in `gpui-kit-issues.md` and `gix-issues.md`.

Build profiles and their sizes are in `DESIGN.md` §A13.8. CI tests Linux, macOS and Windows. Release checks include Linux and Windows ARM64. Weekly workflows run benchmarks and security audits. The recorded full suite takes 17 s on macOS (`DESIGN.md` §A13.5); the Windows jj-test slowdown needs a fresh measurement with the flush patch (§3.1). CI results and release history belong in GitHub and jj.

## 2. Next steps

1. **Make failed diff reloads visible.** Keep the pane's text and edits, show the read error, and allow a later file change to reload. Cover unreadable files, byte limits and recovery after failure.
2. **Bound whitespace layout cost.** Reproduce the long-line slow path, remove repeated glyph scans and measure with whitespace shown.
3. **Add the interdiff oracle.** Check `diff --since` against the pinned `jj interdiff --git`, including rebased parents, renames and conflicted trees (`DESIGN.md` §I6).
4. **Close release gaps.** Bundle Linux licence notices, check ARM64 workflow results and rerun jj diff-save integration. Batch the manual checks in §3.2 when the machines and reviewers are available.

Investigate the measured diff slow paths in §3.1 after these fixes. New features in §3.3 need a concrete use case before entering this queue. VoiceOver and part J remain deferred at the owner's request.

## 3. Outstanding work

### 3.1 Reliability and validation

| Work | Evidence or completion check | Where |
|---|---|---|
| Report failed diff reloads | `DiffSession::disk_text` logs a read failure and returns no change; test the visible error, unchanged text and a later successful reload | spec §6.1; `merge-session::diff_session` |
| Remove repeated scans while drawing whitespace | A line of spaces costs O(spaces × glyphs) per layout; compare long-line layout with whitespace shown and hidden | `vendor/gpui-base`: `char_marks::whitespace_symbols`, `InputLine::x_for_index` |
| Add the `diff --since` CLI oracle | Generate with pinned jj and compare interdiff output, with each known semantic difference stated | `script/gen-jj-cli-oracle`; `DESIGN.md` §I6 |
| Remeasure Windows jj tests with the flush patch | Recorded `vcs-jj` test time is 292 s against Linux's 7 s. If still slow, check fixtures on D: through `TMP`/`TEMP`, then lock contention | `DESIGN.md` §A13.5; `triad.yml` |
| Fix histogram diff's repeated-line slow path | `diff-load-braced`: 2.1 s at 100k lines, Myers 29 ms; deep triple: 1.5 s, jj 70 ms. Keep the oracle's hunk choices | `DESIGN.md` §A4.7, §B6 |
| Investigate single-core deep refinement cost | `load-deep-rust` at 1M lines: 517 ms; comparison on the same toolchain: 491 ms. Parallel cost: 458 ms. Bisect before changing code | `DESIGN.md` §B6 |
| Refresh the jj annotate benchmark | Building its 10k-commit history takes over 25 minutes; check git export per fixture commit. The recorded jj row dates from 2026-10-29 | `DESIGN.md` §C5.5 |
| Extend VCS boundary coverage | Absorb oracle: renames, executable bits, symlinks, conflicts and immutable commits. Audit jj-cli defaults triad relies on. Check concurrent internal-jj commits that leave two operation heads | `DESIGN.md` §I5, §D5.5 |

### 3.2 Release checks and packaging

Each check is open until run. Use `release-checklist.md` and `test-repos.md`; record findings as bugs with reproducing tests.

| Work | Needs | Where |
|---|---|---|
| macOS jj diff-save integration, checklist step 6 | Owner at the machine | `release-checklist.md` |
| Screen checks of directory, stack, history, absorb and evolog windows: layout, keys, focus and accessibility tree | Scenario repositories; owner at the machine. Linux directory rendering is checked; the full interaction audit remains | `test-repos.md`; `DESIGN.md` §A6.9, part I |
| Whitespace symbols and unusual characters, including masked bidirectional controls | Platform shapers on screen; check chrome and editor panes | `DESIGN.md` §A6.8, §A6.10 |
| Translations, non-English macOS dialogs and menus, CJK font fallback on Linux and Windows | Native speakers and platform machines | `DESIGN.md` §E3.6 |
| Spoken VoiceOver baseline and follow-up support | Owner; deferred | Part J; `release-checklist.md` |
| Linux licence file and dependency notices in packages | Package contents check | `script/package`; `DESIGN.md` §E7.1 |
| Linux X11, accessibility tree, config path, file watching, release checklist and spec §9 | Linux desktop; GPU reference hardware for timings | `DESIGN.md` §E7.1 |
| Windows icon resources in both binaries, IME and file watching on x64/ARM64, ARM64 rendering and tool integration, release checklist and spec §9 | Windows machines; ARM64 hardware | `DESIGN.md` §E7.2 |
| Confirm ARM64 release workflow jobs pass; add Windows ARM64 to per-push CI before 1.0 | Existing run results or `workflow_dispatch` | `release.yml`, `triad.yml` |
| Windows MSI, signing and winget distribution | Certificate and permission to install `cargo-wix`; separate from the existing zip release | `DESIGN.md` §E7.2 |

### 3.3 Deferred work

Unordered. An item moves to §2 when a user need, a reproducing bug or a measurement calls for it.

| Work | Trigger or constraint | Where |
|---|---|---|
| Diff editor for jj; git staging parity | Choose the scope and settle §H13 before implementation; line-level absorb can share its selection model | `PLAN-diff-editor.md` |
| Alignment points, swap sides, merge-input reload, stdin/clipboard inputs | A workflow that needs them | §G7, §G12–§G14 |
| Fold navigation and ruler behaviour; partially edited unchanged regions | A navigation issue; edited regions need a line diff | §G2 |
| Blank-line filtering in a merge; edited moves; aligned intra-line pairing | Define the merge/filter semantics or show a bad pairing; exact output bytes remain invariant. Pairing by similarity keeps an inserted line from shifting every pair after it. It does not fix a file whose every line changes indentation: the line diff anchors on blank lines there and faces each function with the next; `ignore-whitespace = amount` aligns such files | §G4, §G5; `DESIGN.md` §A4.7 |
| Ruby, PHP, SQL; Razor | Requested language; Razor needs a grammar for code blocks | `DESIGN.md` §F1, §F9 |
| Top-pane horizontal scrollbar | A navigation need | `DESIGN.md` §E4.4 |
| Origin-column and search-open measurement modes; command scans and whole-text copies | A measured UI or memory cost. Current pick cost at 1M lines: 4.4 / 6.3 ms mean / max | `DESIGN.md` §A6.7, §C5.4, §A14 |
| Broader mutation testing | `cargo mutants` leaves only an equivalent mutant (`jj.rs`, `LineKeys::hash`) in `merge-core`'s `markers`, `journal`, `jj`, `unusual`, `suggest`, `rename` and `patch`. Next: the rest of `merge-core`, then `merge-session`, `vcs-git` and `vcs-jj`. A full `merge-core` run takes 15–20 min at `-j 4`. Fuzzing waits for a stable-toolchain route: `cargo-fuzz` needs nightly | spec §8; `script/checks` |
| Windows-1252 opt-out; confusable-letter warnings; restrictions on OUTPUT symlink targets | A reported need and a defined policy | §G17; `DESIGN.md` §A6.8; `merge-session::io` |
| Typed errors across app background-task boundaries | Work in the affected error paths | `dir_window`, `open_dialog`, `evolog_window`, `history_window`, `stack_window` |
| gpui-kit upgrade, editor search styling, fork of the editor patch | A needed fix and upgrade measurements; moving the patch needs an owner decision | `gpui-kit-issues.md`; `vendor/gpui-base/PATCHES.md` |
| Offer the editor patch's generic fixes upstream: tab stops, the search anchor, the double line-tree build, the idle cursor, the README test. The patch would then hold only triad's features: spacers, gutter marks, line labels, hidden lines, char marks | The owner; triad's rules forbid agent reports upstream | `vendor/gpui-base/PATCHES.md` |
| git resolve-undo records | A gix writer that preserves and writes `REUC` | `gix-issues.md` |

## 4. Risks

| Risk | Guard |
|---|---|
| Save or reload loses edits, stages or repository state | Session and VCS conformance tests; visible failures; manual tool integration checks |
| triad departs from jj's CLI on rewrites, absorb or interdiff | Version-pinned CLI oracles; `jj-upgrade.md` |
| Editor patch or dependency upgrade breaks rendering, accessibility or performance | Exact pins, documented patches, full gate and on-screen checks |
| Platform packages pass CI but fail on hardware | §3.2; reference-machine measurements for spec §9 |
| Build and test costs impede iteration | Gate limits and recorded timings in `DESIGN.md` §A13.5 |

## G. Review and diff features

Built behaviour belongs in the spec and design. These stable sections point to it and retain only the open scope. All open features are deferred under §3.3.

### G2 Collapse unchanged regions

Built: spec §5, `DESIGN.md` §A6.5. Open: a key to open the fold by the caret; ruler marks in display rows; folding untouched lines in an edited unchanged region.

### G3 Bulk resolution

Built: spec §6.3, `DESIGN.md` §A4.4.

### G4 Comparison filters

Built: spec §4.2, §4.6. Blank-line filtering in a merge needs a design: it changes which hunks touch and conflict. Filters preserve output bytes.

### G5 Moved code in the two-way diff

Built: spec §4.6, `DESIGN.md` §A4.7, §A6.5. Open: near matches and moved blocks with edits.

### G6 Directory diff

Built: spec §6.1, §7.1, `DESIGN.md` §A6.9. Folder merges stay outside the release-1 scope.

### G7 Alignment points

Proposal: session-local links between lines constrain the diff. Refuse crossing links; journal and undo links. Merge links alter conflict boundaries and need the same semantic warning as comparison filters.

### G8 Line picks inside a conflict

Built: spec §4.4, §5, `DESIGN.md` §A4.4, §A6.2. Line picks retain source origins and follow pick order.

### G9 Unified view in the diff window

Built: spec §5, `DESIGN.md` §A6.11.

### G10 Visible whitespace

Built: spec §5, `DESIGN.md` §A6.10. Layout cost is tracked in §3.1; screen checks in §3.2.

### G11 Patch export

Built: spec §6.1, `DESIGN.md` §A4.7. Patch bytes are checked against git's corpus where hunk choices agree.

### G12 Swap sides

Proposal: swap the diff panes, read-only flags, titles and undo histories. Merge sides retain their VCS roles.

### G13 Merge window reload

Proposal: watch merge inputs and offer Keep Mine or Reload. Reload drops resolutions. OUTPUT watching is built (spec §6.2).

### G14 Standard input

Proposal: `diff - FILE` reads a read-only side from stdin; the open dialog accepts clipboard text.

### G16 Moved code in the merge window

Built: spec §4.3, §5, `DESIGN.md` §A4.4, §A6.2. Move pills, duplicate marks and Drop Duplicate suggestions share the move matcher.

### G17 Windows-1252 fallback

Built: spec §4.1, §6.2, `DESIGN.md` §A4.2. An opt-out setting waits for someone who needs it.

### G15 Decisions

Shipped rules are in spec §4–§6; the decisions and their reasons are in `DESIGN.md` §A11. The open semantic choice is blank-line filtering in a merge (§G4).

## J. Screen-reader support

triad gives every control a role and a label (spec §6.5, `DESIGN.md` §A6.6). The gaps are in `docs/gpui-kit-issues.md`. None needs a change to GPUI except §J5: `A11ySubtreeBuilder::parent_node` hands an element's raw `accesskit::Node` to `a11y_synthetic_children`, so triad can set any AccessKit property, and `Window::on_a11y_action` takes any AccessKit action. Zed's GPUI has the same API and no more; Zed's editor exposes nothing to a screen reader, so it gives triad no pattern for its panes.

Deferred by the owner. Start with §J1 when this work resumes.

### J1 Baseline

Run the spoken VoiceOver steps of `docs/release-checklist.md` before any accessibility change. Record what VoiceOver reads for the status bar, a conflict in the result, and the row table past the visible rows.

### J2 Status announcements

The status bars and the conflict badge take `Live::Polite`; the jj banner and the open dialog's error take `Live::Assertive`. AccessKit's macOS adapter (`accesskit_macos` 0.26.3, `src/event.rs`) announces a live node when it is added with a value or when its value changes; a change of label alone is silent. These nodes therefore carry their text as value as well as label. Tests: the node's `live` and `value` after a pick, a save and an error. Check by ear on macOS; check AT-SPI and UIA on the platform machines in §3.2.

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

Built: spec §7.5.4–§7.5.5, `DESIGN.md` §I6–§I7. The remaining validation is the interdiff oracle (§3.1).

### K1 The evolog walk

Built: `DESIGN.md` §I6.

### K2 Interdiff on the command line

Built: `DESIGN.md` §I6. The pinned `jj interdiff --git` oracle remains open.

### K3 Interdiff in the windows

Built: `DESIGN.md` §I6. Manual window checks remain in §3.2.

### K4 The resolution index

Built: `DESIGN.md` §I7.

### K5 Reuse

Headless reuse is built (`DESIGN.md` §I7). GUI reuse is out of scope: matching conflicts mainly arise when a change returns to a conflicted version.
