# triad — plan

[SPEC.md](SPEC.md) sets the behaviour. [DESIGN.md](DESIGN.md) holds the built design and the measurements. This file holds the work that is not done. [PLAN-diff-editor.md](PLAN-diff-editor.md) holds the open sections of the diff editor, part H. Part and section numbers do not change where other documents cite them. jj holds the history.

## 1. Status

At 2026-12-26.

The merge and diff tool is built and stable in regular use. v0.9.0, the workspace version, is the latest release. All features for 1.0 are built.

| Area | State | Design |
|---|---|---|
| Engine and front ends | Built: headless CLI, merge and diff windows, directory diff, a read-only image window, native saves, recovery, file watches and bounded reads | Parts A, B, D |
| Review tools | Built: folds, comparison filters, line picks, unified diff, patch export, moved blocks, duplicate suggestions and marks on lookalike characters | §A4, §A6. Spec §4–§6 |
| Line origins and syntax | Built: revision chips and 20 highlighted languages | Parts C, F |
| Agent review | Built: split, absorb, converge and merge windows open with the proposal of an agent. Split, absorb and converge show its reasons, and JSON lines report what the user accepted | `DESIGN.md` §A15. `USER-GUIDE.md` §6 |
| jj-native tools | Built: stack resolution, operation history, absorb and split into commits on one routing, with Absorb in the split window, evolog, interdiff, converge and headless reuse of resolutions. Conflicts in diffs open as merges | Part I |
| Platforms | macOS, Linux and Windows builds. GNOME Wayland checked in a software-rendered VM. Windows x64 windows and tool integration checked on hardware | §E7 |
| Accessibility and languages | Labelled controls and 14 UI languages. The catalogues share the English message IDs and arguments. Merge menus identify region picks, picks for all unresolved conflicts and whole-file picks. Diff menus identify the unified view. Labels for git stage and unstage identify changes to the index. The release checklist asks for a review by native speakers. Spoken screen-reader checks are postponed. | §A6.6, §E3.6, part J below |
| Release checks | Routine checks are in `release-checklist.md`. The owner postponed the VoiceOver work | §A7 |
| Beta, macOS | Open: testers install `triad.app` from a release, or build it with `script/macos-app` | §A7.4 |
| Select changes | `edit` selects changes in many files, down to single lines. When an input tree is OUTPUT, it keeps the original inputs through saves. `install --jj` configures the directory mode of jj, and `--diff-editor` makes it the default. `stage`, `unstage` and `discard` select changes for the index and working tree of git. Scoped commands check the named paths. `discard` checks each replacement before it writes it. The read-only directory view (§H10) is optional | `DESIGN.md` part H. §2 |

The conformance suite covers git, jj and internal jj repositories, with six checks on the experimental simple store of jj. The recorded measurements meet spec §9 on the macOS reference machine (`DESIGN.md` §A6.7). The measurements on the Linux and Windows reference machines run from `release-checklist.md`.

Toolchain: stable Rust 1.100, `rust-version` 1.100. Dependencies: jj-lib and jj-core 0.48.0, gix 0.90, gpui-kit 1.1.0 on GPUI 0.3.0. Their `PATCHES.md` files document the vendored `gpui-base` editor patch and the test-only `jj-local-util` flush patch. Dependency issues are in `gpui-kit-issues.md` and `gix-issues.md`.

Another GPUI application can open the windows in its own process through `triad-embed` ([embedding.md](embedding.md)).

`DESIGN.md` §A13.8 gives the build profiles and their sizes. CI tests Linux, macOS and Windows. The release checks include Linux and Windows ARM64. Weekly workflows run benchmarks and security audits. The recorded full suite takes 19 s on macOS and 89 s on the Windows runner of CI (`DESIGN.md` §A13.5). CI results and the release history are in GitHub and jj.

## 2. Next steps

Performance has the highest priority.

1. `SharedCheck` has one use, the colours of an input. Measure whether its `Relay` can go.
2. Bring each window to the rules of `STYLE.md` § Errors (§3.4).
3. Prepare 1.0.

Dependency upgrades follow `jj-upgrade.md` and `gpui-kit-upgrade.md`. `script/check-pins` compares the jj-lib and gpui-kit pins with crates.io. Optional work in §3.3 goes into this list only for a reported need, a bug that a test shows, or a measured cost. At the request of the owner, VoiceOver and part J stay postponed.

## 3. Outstanding work

### 3.1 Reliability and validation

Escape and Return in the macOS alerts have only a manual check with a hardware keyboard. Unit tests examine the cancel flag of a button only. A synthetic Escape from automation does not reach an AppKit sheet, also in TextEdit. Thus no automatic test can press these keys.

The questions with a cancel button (`strings::prompt::button`) pass the manual check in these windows: merge, diff, Select changes, Split and converge. One question has no check: a save into a commit that changes the conflicts of its descendants. Escape keeps the work, and Return does nothing when Escape takes the first button. Repeat the check after a change to the prompts or to `gpui_platform_macos`.

### 3.1.2 Peak RSS of the diff window after recomputes

With 50 recomputes at 1M lines, `TRIAD_MEASURE=diff-recompute` has a peak RSS of 3658 MB on macOS 27.3.1. This is more than the memory target of the merge window in spec §9. The idle window has 1300 MB, and the live heap stays near 761 MB. The macOS allocator keeps the freed large blocks of each recompute resident, up to 2.6 GB (`DESIGN.md` §A6.7). With `MallocLargeCache=0` in the environment, the same run has a peak RSS of 1100 MB. triad 0.9.0 has 3706 MB on the same macOS, so no later change to triad causes the high figure. A resident `Text` of each side lowers the peak by 44 MB only, because the cache fills to its limit all the same. `malloc_zone_pressure_relief` after each recompute gives back 0 bytes on macOS 27.3, so it does not empty this cache.

mimalloc 0.1.52 as the global allocator of both binaries (macOS, 2026-12-20) fails spec §9. The merge window with `rs` output at 100k lines has a peak RSS of 333–348 MB, against the 300 MB target. The system allocator gives 271–277 MB. The cost comes from the parse threads, and `v2`, `MIMALLOC_PURGE_DELAY=0` and `MIMALLOC_ARENA_EAGER_COMMIT=0` do not change it. Its gains, for a later allocator or a later version of mimalloc:

- Peak RSS of the diff window after 50 recomputes: 1214 MB against 2979 MB at 1M lines.
- Peak RSS of the merge window at 1M lines, plain text: 800–830 MB against 950 MB.
- Load and merge at 1M lines: 488–502 ms against 534–548 ms. First frame: 676–777 ms against 732–874 ms.
- The pick maximum at 1M lines is 1 ms higher, and the other command times do not change.

The system allocator with `MallocLargeCache=0` decreases the peak RSS everywhere. At 1M lines: the diff window 1154 MB against 2979 MB, the merge window 813 MB against 948 MB. With `rs` output at 100k lines: 259 MB against 277 MB. It costs time at 1M lines: load and merge 582–597 ms against 548–561 ms, first frame 778–954 ms against 762–894 ms, and 0.3 ms more for each keystroke and pick. The variable must be in the environment before the process starts. Thus the binary must start itself again on macOS, or the release must set it in the launcher of `triad.app` and in the configuration that `install` writes for jj and git.

Decision of the owner, 2026-12-20: no change until a user reports the memory. Each fix makes the usual case slower, for a diff of 1M lines after many edits. If a user reports it, the binary starts itself again on macOS with `MallocLargeCache=0`, because a launcher does not reach a `triad-merge` that the user starts by hand.

Watch these merge window figures at 1M lines (`DESIGN.md` §A6.7). Each passes its target. A pick has a maximum of 4.5 ms, against an 8.3 ms frame at 120 Hz. Bands, placeholders and status counts scan every region for each command. A keystroke has a maximum of 4.1 ms, against the 8 ms target. A regression in one of them is a measured failure.

### 3.2 Release checks and packaging

Routine release checks are in `release-checklist.md` and `test-repos.md`. They tell which checks to do for a release or for a change that affects them. They are not a separate list of work for 1.0.

CI tests Linux ARM64 and Windows ARM64 for release tags only. Spoken screen-reader work stays postponed under part J. MSI, signing and winget are optional distribution work (§3.3).

### 3.3 Postponed work

The items have no sequence. An item moves to §2 when a user need, a bug that a test shows, or a measurement asks for it.

| Work | Trigger or constraint | Where |
|---|---|---|
| File list next to the panes of `diff` on two directories | The decision of the owner, after users have used the window of the diff editor | `PLAN-diff-editor.md` §H10 |
| Restore of choices made after Save in `stage`, `unstage` and `discard` | A reported need. The limit is accepted and documented | spec §7.6. `DESIGN.md` §H9 |
| `op-diff`: the changes that a range of operations made in the repository | After 1.0. A read-only window lists the changes, then the files of each change. It shows what an agent did after the fact | §O1 |
| Lines of a hunk into an existing commit in absorb | The first feature after 1.0. Lines into new commits are built | §L6. `DESIGN.md` §I4 |
| `squash` of hunks and lines into a mutable commit | After 1.0, on the backend of §L6 | §O2 |
| Forecast of the conflicts of a rebase | After 1.0. Headless output first | §O4 |
| The files beside embedded panes in the evolog and directory windows, as in split and absorb | The embedded diff view must keep the toolbar, the status line and the merge view of a conflict. The directory window must also own the save of an editable side | spec §7.5.4. `DESIGN.md` §I6, §I8 |
| Review conveniences: alignment points, swap sides, reload of merge inputs, stdin and clipboard inputs, fold navigation, and a horizontal scrollbar in the top panes | A workflow or navigation problem that they solve | §G2, §G7, §G12–§G14. `DESIGN.md` §E4.4 |
| Merges of more than two sides: `Take side N` in the menu and the keys, and a colour for each side | A reported need. Each side has its own pane, and the mouse picks from it | `DESIGN.md` §I2 |
| Blank-line filter in a merge. Edited moves. Aligned intra-line pairs | Define the semantics of the merge and filter, or supply a bad pair. Output bytes do not change. For indentation changes in a whole file, use `ignore-whitespace = amount` | §G4, §G5. `DESIGN.md` §A4.7 |
| Ruby, PHP, SQL. Razor | A request for the language. Razor must have a grammar for code blocks | `DESIGN.md` §F1, §F9 |
| Refresh the jj annotate benchmark | New annotation figures are necessary. Its 10k-commit fixture takes more than 25 minutes to build. First examine the git export for each fixture commit. The recorded figures are from 2026-10-29. Spec §9 sets no annotation target | `DESIGN.md` §C5.5 |
| More mutation tests or fuzz tests | A change with weak tests or a bug that got through identifies a target. Use the stable toolchain | spec §8. `script/checks` |
| Windows-1252 opt-out. Warnings for letters that look the same. Limits on the targets of OUTPUT symlinks | A reported need and a defined policy | §G17. `DESIGN.md` §A6.8. `merge-session::io` |
| Windows MSI, signing and winget distribution | Requests for an installer. A certificate, and permission to install `cargo-wix` | `DESIGN.md` §E7.2 |
| gpui-kit upgrade, or a new location for the editor patch | A dependency fix that is necessary. A new location and upstream submissions must have the approval of the owner | `gpui-kit-issues.md`. `vendor/gpui-base/PATCHES.md` |
| Use the `WorkspaceOperationRunner` of jj for snapshot, import and export, transaction end and stale recovery | The runner becomes public in `jj-frontend`. Check at each jj upgrade | `jj-upgrade.md` §5. `DESIGN.md` part I |
| `diff --since` with more than one revision on each side, as `jj interdiff` 0.48 takes them | After 1.0. A comparison of a stack with its pushed version, with commits paired by change ID | §O3. Spec §7.5.4. `DESIGN.md` §I6 |
| A diff of two versions with conflicts, one term at a time. The later version opens as a merge, and Show as diff shows `snapshot` markers | A workflow where the marker diff hides which term changed | spec §6.1, §7.5.4. `DESIGN.md` §A7.1 |
| A separate region state for a resolution that a read-only merge takes from a later version. It shows as edited (`E`) | A reader who thinks that the mark shows their own edit | spec §7.5.4. `DESIGN.md` §I6 |
| Peak RSS of the diff window after recomputes at 1M lines | A reported need. The owner chose the fix | §3.1.2 |
| git resolve-undo records | A gix writer that keeps and writes `REUC` | `gix-issues.md` |

Performance work starts only after a measured failure. Error-type cleanup occurs together with work in the affected path. Neither is a separate task for the whole project.

### 3.4 Messages that do not follow the style rules

`STYLE.md` § Errors gives the place of each message. These messages have a different place now:

| Window | Message | Now | Work |
|---|---|---|---|
| Split, absorb | A list, a write or an undo that fails | One cut line in the title bar | Card |
| Directory, stack, history, evolog, converge | An action that fails | Status line without a copy button | Card |
| Diff | Resolve that fails | Banner without a close button | Card |
| Diff | Two sides that cannot be saved | One prompt for each side | One prompt, with Try Again |
| Merge | A save that the repository did not record | Muted text in the status bar | Card |
| Merge | Save Copy As that fails | Prompt | Card |
| Merge, diff | A file dialog that fails | No message | Card |
| Merge | A search in the inputs that fails | `No matches` | Error next to the field |
| All | Settings… that does not open the file | Standard error only | Card |
| Merge, diff | A file watch that stops, or line origins that cannot be read | Log only | Status bar |
| Diff | A snapshot or a read of a file that fails | Banner | Status bar |
| Split, absorb | A file whose panes cannot load | Muted text | Alert text |

`triad_embed::diff_view` has no status bar, so it must give its later problems to the host.

## 4. Maintenance

Each reported bug gets a test that makes it occur. Dependency upgrades run the gate, the version-pinned oracles and the related platform checks. `jj-upgrade.md` covers jj, and `gpui-kit-upgrade.md` covers gpui-kit. The dependency issue files and the vendored patches record the other known constraints. `DESIGN.md` §A13.5 gives the gate limits and times.

## G. Review and diff features

The spec and the design describe the built behaviour. These stable sections point to them and keep only the open scope. All open features are postponed under §3.3.

### G2 Collapse unchanged regions

Built: spec §5, `DESIGN.md` §A6.5. Open: a key that opens the fold at the caret. Ruler marks in display rows. Folds of untouched lines in an edited unchanged region.

### G3 Bulk resolution

Built: spec §6.3, `DESIGN.md` §A4.4.

### G4 Comparison filters

Built: spec §4.2, §4.6. A blank-line filter in a merge must have a design, because it changes which hunks touch and have conflicts. Filters do not change output bytes.

### G5 Moved code in the two-way diff

Built: spec §4.6, `DESIGN.md` §A4.7, §A6.5. Open: near matches, and moved blocks with edits.

### G6 Directory diff

Built: spec §6.1, §7.1, `DESIGN.md` §A6.9. Folder merges are not in the scope of release 1.

### G7 Alignment points

Proposal: links between lines, for one session only, constrain the diff. Refuse links that cross. Put links in the journal and in undo. Merge links change conflict boundaries. Thus they must have the same semantic warning as comparison filters.

### G8 Line picks inside a conflict

Built: spec §4.4, §5, `DESIGN.md` §A4.4, §A6.2. Line picks keep their source origins and follow the pick sequence.

### G9 Unified view in the diff window

Built: spec §5, `DESIGN.md` §A6.11.

### G10 Visible whitespace

Built: spec §5, `DESIGN.md` §A6.10. The screen checks are in `release-checklist.md`.

### G11 Patch export

Built: spec §6.1, `DESIGN.md` §A4.7. The patch bytes and hunk choices are checked against each pair in the patch corpus of git.

### G12 Swap sides

Proposal: swap the diff panes, the read-only flags, the titles and the undo histories. Merge sides keep their VCS roles.

### G13 Merge window reload

Proposal: watch the merge inputs and offer Keep Mine or Reload. Reload drops the resolutions. The watch of OUTPUT is built (spec §6.2).

### G14 Standard input

Proposal: `diff - FILE` reads a read-only side from stdin. The open dialog accepts clipboard text.

### G16 Moved code in the merge window

Built: spec §4.3, §5, `DESIGN.md` §A4.4, §A6.2. Move pills, duplicate marks and Drop Duplicate suggestions use the same move matcher.

### G17 Windows-1252 fallback

Built: spec §4.1, §6.2, `DESIGN.md` §A4.2. An opt-out setting waits for a user who asks for it.

### G15 Decisions

Spec §4–§6 gives the released rules. `DESIGN.md` §A11 gives the decisions and their reasons. The open semantic choice is the blank-line filter in a merge (§G4).

## J. Screen-reader support

triad gives each control a role and a label (spec §6.5, `DESIGN.md` §A6.6). `docs/gpui-kit-issues.md` lists the gaps. Only §J5 must have a change to GPUI:

- `A11ySubtreeBuilder::parent_node` gives the raw `accesskit::Node` of an element to `a11y_synthetic_children`. Thus triad can set all AccessKit properties.
- `Window::on_a11y_action` takes all AccessKit actions.

The GPUI of Zed has the same API and no more. The editor of Zed exposes nothing to a screen reader, so it gives triad no pattern for its panes.

The owner postponed this work. Start with §J1 when the work starts again.

### J1 Baseline

Do the spoken VoiceOver steps of `docs/release-checklist.md` before an accessibility change. Record what VoiceOver reads for the status bar, for a conflict in the result, and for the row table past the visible rows.

### J2 Status announcements

The status bars and the conflict badge take `Live::Polite`. The temporary-copy banner and the error of the open dialog take `Live::Assertive`. The macOS adapter of AccessKit (`accesskit_macos` 0.26.3, `src/event.rs`) announces a live node when the node is added with a value, or when its value changes. It does not announce a change of label alone. Thus these nodes have their text as value and as label.

Tests: the `live` and `value` of the node after a pick, a save and an error. Check by ear on macOS. Check AT-SPI and UIA on the platform machines (`release-checklist.md`).

### J3 Conflict regions in the result

The result pane adds one synthetic node for each region. The node has the kind of the region, its number ("region 2 of 3"), its state (resolved, unresolved, edited) and the line range. The gutter letters come from the same node. The change bands of the diff window get the same nodes. Next and previous conflict move the focus of the screen reader to the node of the region.

Tests: the count, names and sequence of the nodes for `fixtures/demo`. The names after a pick and after an undo.

### J4 Scroll of the row table

`uniform_list` builds only the rows on the screen. The row table answers `ScrollDown`, `ScrollUp` and `ScrollIntoView` through `on_a11y_action`. It moves the scroll of the merge window as a key does. Row and column indices stay in the terms of the whole file.

Tests: send each action, and check the first visible row and the indices.

### J5 The tree in headless tests

The test window of GPUI never sets accessibility on. Thus `Window::debug_a11y_tree_json` stays empty, and tests read `test_support()` records. A patch to the test platform that sets accessibility on lets `tests/a11y.rs` check the real tree, with `live`, values and synthetic nodes. Optional: §J2–§J4 can test through `test_support()` and a captured node, as `vendor/gpui-base/src/button.rs` does.

### J6 Keyboard and contrast audit

Make sure that each action in each window operates without the mouse: merge, diff, open dialog, stack, history, absorb, settings banner. Check the region colours and gutter letters against WCAG 2.2 AA contrast (4.5:1 for text, 3:1 for other elements) in both themes. Each problem that you find becomes a row in §3.

### J7 Order

J1, J2, J3, J4, J6. Then J5, when a test of J2–J4 must have the real tree.

## K. Evolog features

Built: spec §7.5.4–§7.5.5, `DESIGN.md` §I6–§I7. `jj interdiff --git` checks the interdiff (§I5).

### K1 The evolog walk

Built: `DESIGN.md` §I6.

### K2 Interdiff on the command line

Built: `DESIGN.md` §I6. Checked against `jj interdiff --git` (§I5).

### K3 Interdiff in the windows

Built: `DESIGN.md` §I6. The window checks to do by hand are in `release-checklist.md`.

### K4 The resolution index

Built: `DESIGN.md` §I7.

### K5 Reuse

Headless reuse is built (`DESIGN.md` §I7). Reuse in the GUI is not in scope: matching conflicts occur mainly when a change goes back to a version with conflicts.

## L. Split into commits

Spec §7.5.6. `split` divides the changes of `@` between new commits, in one window. It routes hunks and whole paths. The change ID stays with `@`. In git, it divides the working tree against `HEAD`.

### L1 Backend

Built: `JjRepository::split`, `DESIGN.md` §I8. Tests in `vcs-jj/tests/jj/split.rs`.

### L2 Command line

Built: `split --list`, `--json` and `--apply`, with `-m`, `--to`, `--parallel` and `--listed-at`. `script/test-jj-repos split-functions` checks it.

### L3 Window

Built: `merge-app::split_window`: the file list with a dot for each change, the embedded panes of the diff window with a gutter mark for each change, and the commits. Tests in `merge-app/tests/split.rs`.

### L4 Other commits and later work

Built: `-r REV` splits a mutable commit other than `@`, and its descendants rebase onto it.

Built: `--to N:+A-B=K` and `N:-A-B=K` send lines of a hunk, with the line rule of `DESIGN.md` §H6 (§I8).

The split window routes the lines of a selection.

Open: placement onto, before and after a revision, which rebases and can conflict.

### L5 New commits in absorb

Built: `absorb -m` and `--to` send hunks and whole paths into new commits under `@`, in the operation of the absorb. The absorb listing has whole paths. The absorb window adds new commits after the existing commits, with a description field each. `--move`, the menus and the keys also send a whole path into an existing commit when no later commit changes the path. Spec §7.5.3, `DESIGN.md` §I4.

### L6 Lines in absorb

Built: `absorb --to N:+A-B=K` and `N:-A-B=K` send lines of a hunk that stays or goes into a new commit (`DESIGN.md` §I4).

The absorb window routes the lines of a selection into its new commits.

Open, the first feature after 1.0: lines of a hunk into an existing commit. When a hunk replaces lines of two commits, absorb keeps it in the source. The user must then divide it by hand.

- Now, a selection that the user sends to an existing commit in the window moves the whole hunk. The command line refuses the line choice. The alternative is to send the lines into a new commit, then absorb that commit.
- `jj absorb` has no rule for lines, but `jj squash -i --into` sets the semantics, through `rewrite::squash_commits` and `CommitWithSelection` of jj-lib.
- The rebase of the commits above can conflict where absorb's trial merge does not look. Thus a preview must show the conflicts of the descendants before the write, as `resolve -r` does.

### L7 Split in git

Built: `GitRepository::split` (`vcs-git::split`) divides the files on disk against `HEAD` into commits on `HEAD`, through the command line and the window. `-r` and `--parallel` must have jj. Spec §7.5.6, `DESIGN.md` §I8. Tests in `vcs-git/tests/split.rs`.

### L8 Parity of split and absorb

Built: both windows have Save, which writes and keeps the window, and Undo of the last write that kept the window (split: jj only). Both have the placement button and its footer, rows for the new commits that a Save wrote, and the footer of skipped paths. `absorb --parallel` puts each new commit on the parents of `@`. `absorb -r REV` absorbs from another commit, as `split -r` splits one. Both skip binary files. Spec §7.5.3, §7.5.6. `DESIGN.md` §I4, §I8. Tests in `vcs-jj/tests/jj/absorb.rs`, `vcs-jj/tests/jj/split.rs`, `merge-app/tests/absorb.rs` and `merge-app/tests/split.rs`.

### L9 One routing tool

Built: split and absorb are two presets of one routing tool. Split is absorb with no existing commits, and with each change in the source at the start. Spec §7.5.3, §7.5.6. `DESIGN.md` §I4, §I8.

- Commands: `split` and `absorb` take the same source option, `-r REV`, and the same `-m` and `--to` choices. `absorb -m MSG --to N=K` absorbs some changes and splits the others in one operation. In git, `split` has no existing commits, and `absorb` is jj-only.
- Listing: one change model. A deleted text file gives hunks, so its lines can go into the commit that wrote them. A tree that takes all its hunks removes the path. A deleted empty file and a deleted binary file are whole `deleted` changes. The two presets give the same change numbers for one source, in jj and in git.
- Backend: `JjRepository::route` lists and writes for both presets. `split` calls it with `--into none()` and `Start::Source`, so it reads no annotation. A split moves no hunk, so the write merges equal trees with the chosen tree and cannot conflict. The two presets share their errors: `no change N; there are M` and `SOURCE has children; --parallel splits only a commit without children`.
- Window: the split and absorb windows are two views over `route_host` and `route_view`, one for each preset. In jj, **Absorb** in the split window lists the source for absorb with the choices of the split view as `--to`, at the operation of the split listing. The absorb view then takes the same window with the new commits, their descriptions, the placement and the writes, so its Undo takes back the last Save of the split view. git has no Absorb button.
- Tests in `vcs-jj/tests/jj/split.rs`, `vcs-jj/tests/jj/absorb.rs`, `vcs-git/tests/split.rs`, `merge-cli/src/args.rs` and `merge-app/tests/split.rs`.

Open: lines of a hunk into an existing commit (§L6).

## M. Review of agent proposals

Built: `--review`, `--note` and `--json` on split, absorb and converge, and `--commands` in the merge window and in the window of `stage`, `unstage` and `discard`. Spec §6.1, §7.5.3, §7.5.6, §7.5.7, §7.6. `DESIGN.md` §A15. `USER-GUIDE.md` §6. `agent-skill/triad-merge` is a skill that tells an agent how to use triad. `resolve PATH --inspect` prints the regions of a conflicted file, numbered as `--commands` numbers them (spec §7.4).

## N. Converge divergent changes

Built. A change is divergent when two or more visible commits have its change ID. `converge` replaces these copies with one commit, as `jj converge` does. It is jj-native: in a git repository it exits with 3.

`jj_lib::converge` supplies the rules: `TruncatedEvolutionGraph`, `converge_change` and `apply_solution`. The base of the merge comes from the evolog of the change, and the sides are the copies.

### N1 Specification

Written: spec §7.5.7 and `DESIGN.md` §I9. The owner approved them on 2026-12-22.

### N2 Backend

Built. `JjRepository::divergences` lists the divergent changes. `JjRepository::converge` previews the solution or writes it, with the choices of the user. The report shows the conflicted paths of the solution and of each rebased descendant. Ten oracle cases compare the result with `jj converge` (`DESIGN.md` §I5).

### N3 Command line

Built. `--list`, `--json`, `--headless` and `--dry-run` operate on §N2, with the choices as flags.

### N4 Window

Built. The window lists the divergent changes and their copies. It shows the choices of spec §7.5.7 and the files of the merged commit. The user resolves the conflicts and edits the merged files there. Done then writes all the changes in one operation. `--review` opens it with the choices and the reasons of an agent.

### N5 Limit of the scope

`--headless` writes what `jj converge` writes, conflicts included. Only the window resolves conflicts before the write.

### N6 Line origins in the conflicts of the window

Built. Spec §7.3, `DESIGN.md` §C3. The merged files that open in the diff window have no line origins, because their text is a draft that no commit holds.

## O. jj-native features after 1.0

Each is a proposal. Write its spec section before the code. Lines of a hunk into an existing commit in absorb (§L6) come first.

### O1 Changes of an operation range

`op-diff --from OP [--to OP]` lists the changes that are different between two operations: new, rewritten and abandoned. For a rewritten change, it shows the interdiff of its files, so a rebase alone shows no difference. The window is read-only and uses the layout of the evolog window.

### O2 Squash by hunk and line

`squash` moves hunks and lines of a commit into one mutable commit, also a commit that is not an ancestor. It uses the backend and the preview of §L6, and adds the other destinations.

### O3 Interdiff of a stack

`diff --since` compares a stack with an earlier version of it, such as its remote bookmark. It pairs the commits by change ID, and shows commits that are new, removed or in a different sequence. `jj interdiff` treats each side as one squashed commit and does not show these.

### O4 Forecast of a rebase

A dry run rebases a stack onto a destination, such as `trunk()`, in an operation that it does not publish. It reports the conflicted paths of each commit before and after, as `resolve -r --dry-run` does.
