# triad — plan

[SPEC.md](SPEC.md) sets the behaviour. [DESIGN.md](DESIGN.md) holds the built design and measurements. This file holds the remaining work. [PLAN-diff-editor.md](PLAN-diff-editor.md) holds the open sections of the diff editor, part H. Part and section numbers stay stable where other documents cite them. jj holds the history.

## 1. Status

As of 2026-12-12.

The merge and diff tool is built and stable in regular use. v0.6.0, the workspace version, is the latest release. No open work blocks 1.0.

| Area | State | Design |
|---|---|---|
| Engine and front ends | Headless CLI, merge and diff windows, directory diff, native saves, recovery, file watches and bounded reads built | Parts A, B, D |
| Review tools | Folding, comparison filters, line picks, unified diff, patch export, moved blocks and duplicate suggestions built | §A4, §A6; spec §4–§6 |
| Line origins and syntax | Revision chips and 20 highlighted languages built | Parts C, F |
| jj-native tools | Stack resolution, operation history, absorb, evolog, interdiff and headless resolution reuse built | Part I |
| Platforms | macOS, Linux and Windows builds; GNOME Wayland checked in a software-rendered VM; Windows x64 windows and tool integration checked on hardware | §E7 |
| Accessibility and languages | Labelled controls and 14 UI languages. Catalogues share the English message IDs and arguments. Merge menus distinguish region picks, unresolved conflicts and whole-file picks. The release checklist calls for native-speaker review. Spoken screen-reader checks are deferred. | §A6.6, §E3.6, part J below |
| Release checks | Routine checks live in `release-checklist.md`. VoiceOver work is deferred by the owner | §A7 |
| Beta, macOS | Open: testers build `triad.app` and install it in `/Applications` | §A7.4 |
| Diff editor | `edit` chooses changes across files down to single lines. `install --jj` configures jj's directory mode, and `--diff-editor` makes it the default. `stage`, `unstage` and `discard` choose changes for git's index and working tree. Scoped commands check the named paths, and discard checks each replacement before it lands. The read-only directory view (§H10) is optional | `DESIGN.md` part H; §2 |

The conformance suite covers git, jj and internal jj repositories, with six checks on jj's experimental simple store. Recorded measurements meet spec §9 on the macOS reference machine (`DESIGN.md` §A6.7); Linux and Windows reference-machine measurements run from `release-checklist.md`.

Toolchain: stable Rust 1.100, `rust-version` 1.100. Dependencies: jj-lib and jj-core 0.48.0, gix 0.90, gpui-kit 0.13.0. The vendored `gpui-base` editor patch and test-only `jj-local-util` flush patch are documented in their `PATCHES.md` files. Dependency issues live in `gpui-kit-issues.md` and `gix-issues.md`.

Build profiles and their sizes are in `DESIGN.md` §A13.8. CI tests Linux, macOS and Windows. Release checks include Linux and Windows ARM64. Weekly workflows run benchmarks and security audits. The recorded full suite takes 19 s on macOS and 89 s on CI's Windows runner (`DESIGN.md` §A13.5). CI results and release history belong in GitHub and jj.

## 2. Next steps

1. Show a stored jj conflict as a merge, not as markers, where a diff side holds one. Diff sides write a conflict in jj's `snapshot` style (`DESIGN.md` §A7.1).
   1. A conflicted version against the resolved version after it, in the evolog and history windows and `diff --since`: the merge window, read-only, on the older version's terms, with the newer file in the result pane. `JjRepository::earlier_resolutions` already pairs conflict regions with their resolutions (spec §7.5.4).
   2. A conflicted side at a revision in `diff PATH --rev` and the `diff` listing: a **Show as merge** button in the side's banner.
2. Prepare 1.0.

Dependency upgrades follow `jj-upgrade.md` and `gpui-kit-upgrade.md`. `script/check-pins` checks the jj-lib and gpui-kit pins against crates.io. Optional work in §3.3 enters this queue only for a reported need, a reproducing bug or a measured cost. VoiceOver and part J remain deferred at the owner's request.

## 3. Outstanding work

### 3.1 Reliability and validation

Discovery refuses two operation heads and leaves them unchanged in jj and internal jj repositories (`vcs-jj/tests/main.rs`, `DESIGN.md` §A7.1).

### 3.2 Release checks and packaging

Routine release checks live in `release-checklist.md` and `test-repos.md`. They guide checks when a release or an affected change calls for them. They are not a separate 1.0 backlog.

ARM64 runs in release CI. Per-push ARM64 CI is optional. Spoken screen-reader work remains deferred under part J; MSI, signing and winget are optional distribution work (§3.3).

### 3.3 Deferred work

Unordered. An item moves to §2 when a user need, a reproducing bug or a measurement calls for it.

| Work | Trigger or constraint | Where |
|---|---|---|
| File list beside the panes of `diff` on two directories | The owner's word, once the diff editor's window has seen use | `PLAN-diff-editor.md` §H10 |
| Restore of choices made after Save in `stage`, `unstage` and `discard` | A reported need. The limit is accepted and documented | spec §7.6; `DESIGN.md` §H9 |
| Line-level absorb | After the diff editor's line selection (§H6), whose model it can share | `PLAN-diff-editor.md` |
| Review conveniences: alignment points, swap sides, merge-input reload, stdin/clipboard inputs, fold navigation and a top-pane horizontal scrollbar | A workflow or navigation problem that needs them | §G2, §G7, §G12–§G14; `DESIGN.md` §E4.4 |
| Blank-line filtering in a merge; edited moves; aligned intra-line pairing | Define the merge/filter semantics or supply a bad pairing. Output bytes remain invariant. Whole-file indentation changes can use `ignore-whitespace = amount` | §G4, §G5; `DESIGN.md` §A4.7 |
| Ruby, PHP, SQL; Razor | Requested language; Razor needs a grammar for code blocks | `DESIGN.md` §F1, §F9 |
| Refresh the jj annotate benchmark | Fresh annotation figures are needed. Its 10k-commit fixture takes over 25 minutes to build; check git export per fixture commit first. The recorded figures date from 2026-10-29; spec §9 sets no annotation target | `DESIGN.md` §C5.5 |
| Broader mutation testing or fuzzing | A weakly tested change or an escaped bug identifies a target; use the stable toolchain | spec §8; `script/checks` |
| Windows-1252 opt-out; confusable-letter warnings; restrictions on OUTPUT symlink targets | A reported need and a defined policy | §G17; `DESIGN.md` §A6.8; `merge-session::io` |
| Windows MSI, signing and winget distribution | Demand for an installer; certificate and permission to install `cargo-wix` | `DESIGN.md` §E7.2 |
| gpui-kit upgrade or relocation of the editor patch | A needed dependency fix; relocation and upstream submissions need the owner | `gpui-kit-issues.md`; `vendor/gpui-base/PATCHES.md` |
| Adopt jj's `WorkspaceOperationRunner` for snapshot, import/export, transaction end and stale recovery | The runner becomes public in `jj-frontend`; check at each jj upgrade | `jj-upgrade.md` §5; `DESIGN.md` part I |
| `diff --since` with several revisions on each side, as `jj interdiff` 0.48 takes them | A workflow that compares a rewritten stack | spec §7.5.4; `DESIGN.md` §I6 |
| Term-by-term diff of two conflicted versions; they show as `snapshot` markers | A workflow where the marker diff hides which term changed | spec §6.1; `DESIGN.md` §A7.1 |
| git resolve-undo records | A gix writer that preserves and writes `REUC` | `gix-issues.md` |

Performance tuning follows a measured failure. Error-type cleanup follows work in the affected path. Neither needs a separate project-wide task.

## 4. Maintenance

Reported bugs get reproducing tests. Dependency upgrades run the gate, the version-pinned oracles and the relevant platform checks. `jj-upgrade.md` covers jj and `gpui-kit-upgrade.md` gpui-kit; the dependency issue files and vendored patches record the other known constraints. Gate limits and timings are in `DESIGN.md` §A13.5.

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

Built: spec §5, `DESIGN.md` §A6.10. Screen checks are in `release-checklist.md`.

### G11 Patch export

Built: spec §6.1, `DESIGN.md` §A4.7. Patch bytes and hunk choices are checked against every pair in git's patch corpus.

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

The status bars and the conflict badge take `Live::Polite`; the temporary-copy banner and the open dialog's error take `Live::Assertive`. AccessKit's macOS adapter (`accesskit_macos` 0.26.3, `src/event.rs`) announces a live node when it is added with a value or when its value changes; a change of label alone is silent. These nodes therefore carry their text as value as well as label. Tests: the node's `live` and `value` after a pick, a save and an error. Check by ear on macOS; check AT-SPI and UIA on the platform machines (`release-checklist.md`).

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

Built: spec §7.5.4–§7.5.5, `DESIGN.md` §I6–§I7. `jj interdiff --git` checks the interdiff (§I5).

### K1 The evolog walk

Built: `DESIGN.md` §I6.

### K2 Interdiff on the command line

Built: `DESIGN.md` §I6; checked against `jj interdiff --git` (§I5).

### K3 Interdiff in the windows

Built: `DESIGN.md` §I6. Manual window checks are in `release-checklist.md`.

### K4 The resolution index

Built: `DESIGN.md` §I7.

### K5 Reuse

Headless reuse is built (`DESIGN.md` §I7). GUI reuse is out of scope: matching conflicts mainly arise when a change returns to a conflicted version.
