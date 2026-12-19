# triad — plan

[SPEC.md](SPEC.md) sets the behaviour. [DESIGN.md](DESIGN.md) holds the built design and the measurements. This file holds the work that is not done. [PLAN-diff-editor.md](PLAN-diff-editor.md) holds the open sections of the diff editor, part H. Part and section numbers do not change where other documents cite them. jj holds the history.

## 1. Status

At 2026-12-19.

The merge and diff tool is built and stable in regular use. v0.7.0, the workspace version, is the latest release. No open work prevents 1.0.

| Area | State | Design |
|---|---|---|
| Engine and front ends | Built: headless CLI, merge and diff windows, directory diff, a read-only image window, native saves, recovery, file watches and bounded reads | Parts A, B, D |
| Review tools | Built: folds, comparison filters, line picks, unified diff, patch export, moved blocks, duplicate suggestions and marks on lookalike characters | §A4, §A6. Spec §4–§6 |
| Line origins and syntax | Built: revision chips and 20 highlighted languages | Parts C, F |
| jj-native tools | Built: stack resolution, operation history, absorb and split into commits on one routing, with Absorb in the split window, evolog, interdiff and headless reuse of resolutions. Conflicts in diffs open as merges | Part I |
| Platforms | macOS, Linux and Windows builds. GNOME Wayland checked in a software-rendered VM. Windows x64 windows and tool integration checked on hardware | §E7 |
| Accessibility and languages | Labelled controls and 14 UI languages. The catalogues share the English message IDs and arguments. Merge menus identify region picks, picks for all unresolved conflicts and whole-file picks. Diff menus identify the unified view. Labels for git stage and unstage identify changes to the index. The release checklist asks for a review by native speakers. Spoken screen-reader checks are postponed. | §A6.6, §E3.6, part J below |
| Release checks | Routine checks are in `release-checklist.md`. The owner postponed the VoiceOver work | §A7 |
| Beta, macOS | Open: testers install `triad.app` from a release, or build it with `script/macos-app` | §A7.4 |
| Select changes | `edit` selects changes in many files, down to single lines. When an input tree is OUTPUT, it keeps the original inputs through saves. `install --jj` configures the directory mode of jj, and `--diff-editor` makes it the default. `stage`, `unstage` and `discard` select changes for the index and working tree of git. Scoped commands check the named paths. `discard` checks each replacement before it writes it. The read-only directory view (§H10) is optional | `DESIGN.md` part H. §2 |

The conformance suite covers git, jj and internal jj repositories, with six checks on the experimental simple store of jj. The recorded measurements meet spec §9 on the macOS reference machine (`DESIGN.md` §A6.7). The measurements on the Linux and Windows reference machines run from `release-checklist.md`.

Toolchain: stable Rust 1.100, `rust-version` 1.100. Dependencies: jj-lib and jj-core 0.48.0, gix 0.90, gpui-kit 1.0.0 on GPUI 0.3.0. Their `PATCHES.md` files document the vendored `gpui-base` editor patch and the test-only `jj-local-util` flush patch. Dependency issues are in `gpui-kit-issues.md` and `gix-issues.md`.

`DESIGN.md` §A13.8 gives the build profiles and their sizes. CI tests Linux, macOS and Windows. The release checks include Linux and Windows ARM64. Weekly workflows run benchmarks and security audits. The recorded full suite takes 19 s on macOS and 89 s on the Windows runner of CI (`DESIGN.md` §A13.5). CI results and the release history are in GitHub and jj.

## 2. Next steps

Performance has the highest priority.

1. Stop the dropped frame at each recompute that lands in the diff window at 1M lines, and find the cause of its peak RSS (§3.1.2).
2. Stop the colour check of a large file with parse errors at a limit (§3.1.1).
3. Prepare 1.0.

Dependency upgrades follow `jj-upgrade.md` and `gpui-kit-upgrade.md`. `script/check-pins` compares the jj-lib and gpui-kit pins with crates.io. Optional work in §3.3 goes into this list only for a reported need, a bug that a test shows, or a measured cost. At the request of the owner, VoiceOver and part J stay postponed.

## 3. Outstanding work

### 3.1 Reliability and validation

Discovery refuses two operation heads and does not change them in jj and internal jj repositories (`vcs-jj/tests/main.rs`, `DESIGN.md` §A7.1).

Escape and Return in the macOS alerts have only a manual check with a hardware keyboard. Unit tests examine the cancel flag of a button only. A synthetic Escape from automation does not reach an AppKit sheet, also in TextEdit. Thus no automatic test can press these keys.

- The close question of Split and Absorb passes: Escape takes Keep Editing and keeps the draft, and Return does nothing while Done is off.
- The Refresh question of Split and Absorb has the same Keep Editing cancel button. Test its keys by hand.
- The other prompts, such as the save, output-change and tree-window questions, give Keep Editing or Cancel an ordinary button. Escape probably does nothing in them, but spec §2.2 says that Escape takes Keep Editing. Test each by hand, then make its safe answer the cancel button.

### 3.1.1 Colour check of a large file with parse errors

The colours of each input check all its cuts off the UI thread (`DESIGN.md` §F4). In a file whose grammar gives a parse error in each chunk, this costs 2 or 3 chunk parses for each chunk. On the `rs lookalike` measure inputs, each input costs 2.4 s to 3.6 s of CPU at 100k lines, and 27 s to 42 s at 1M lines (release build). The lookalike search stops its part of the check after 1 MiB of unproven text and lands after 2.1 s at 1M lines. The colours continue to the end. Things to examine:

- Stop the colours at the same cut. Past it, they take the cuts as they are, as the editors do before their check lands. A string or comment longer than four chunks then shows plain colours past the stop.
- Check the cuts past the stop only near the viewport, as the result editor checks windows of its text (`EditorCheck`).

### 3.1.2 Recompute landing in the diff window at 1M lines

`TRIAD_MEASURE=diff-recompute` gives 9.1 ms on the UI thread for each recompute that lands at 1M lines, and 1.2 ms at 100k (`DESIGN.md` §A6.7). At 120 Hz, the frame that holds a landing drops one frame. The run also has a peak RSS of 2840 MB at 1M lines, more than the memory target of the merge window in spec §9. Things to examine:

- Profile the landing. `refresh` rebuilds the intra-line mark decorations of each side and the spacers of all regions. The merge window rebuilds only the bands that changed (§A6.7, incremental refresh).
- Measure the RSS of the diff window without edits, to find if the recomputes or the window itself hold the memory.

Watch these merge window figures at 1M lines (`DESIGN.md` §A6.7). Each passes its target, but has a small margin. A pick has a maximum of 7.1 ms, against an 8.3 ms frame at 120 Hz. Bands, placeholders and status counts scan every region for each command. A keystroke has a maximum of 6.1 ms, against the 8 ms target. A regression in one of them is a measured failure.

### 3.2 Release checks and packaging

Routine release checks are in `release-checklist.md` and `test-repos.md`. They tell which checks to do for a release or for a change that affects them. They are not a separate list of work for 1.0.

ARM64 runs in release CI. ARM64 CI for each push is optional. Spoken screen-reader work stays postponed under part J. MSI, signing and winget are optional distribution work (§3.3).

### 3.3 Postponed work

The items have no sequence. An item moves to §2 when a user need, a bug that a test shows, or a measurement asks for it.

| Work | Trigger or constraint | Where |
|---|---|---|
| File list next to the panes of `diff` on two directories | The decision of the owner, after users have used the window of the diff editor | `PLAN-diff-editor.md` §H10 |
| Restore of choices made after Save in `stage`, `unstage` and `discard` | A reported need. The limit is accepted and documented | spec §7.6. `DESIGN.md` §H9 |
| Lines of a hunk into an existing commit in absorb | jj has no rule for it. Lines into new commits are built (§L6) | `DESIGN.md` §I4 |
| The files beside embedded panes in the evolog and directory windows, as in split and absorb | The embedded diff view must keep the toolbar, the status line and the merge view of a conflict. The directory window must also own the save of an editable side | spec §7.5.4. `DESIGN.md` §I6, §I8 |
| Review conveniences: alignment points, swap sides, reload of merge inputs, stdin and clipboard inputs, fold navigation, and a horizontal scrollbar in the top panes | A workflow or navigation problem that they solve | §G2, §G7, §G12–§G14. `DESIGN.md` §E4.4 |
| Blank-line filter in a merge. Edited moves. Aligned intra-line pairs | Define the semantics of the merge and filter, or supply a bad pair. Output bytes do not change. For indentation changes in a whole file, use `ignore-whitespace = amount` | §G4, §G5. `DESIGN.md` §A4.7 |
| Ruby, PHP, SQL. Razor | A request for the language. Razor must have a grammar for code blocks | `DESIGN.md` §F1, §F9 |
| Refresh the jj annotate benchmark | New annotation figures are necessary. Its 10k-commit fixture takes more than 25 minutes to build. First examine the git export for each fixture commit. The recorded figures are from 2026-10-29. Spec §9 sets no annotation target | `DESIGN.md` §C5.5 |
| More mutation tests or fuzz tests | A change with weak tests or a bug that got through identifies a target. Use the stable toolchain | spec §8. `script/checks` |
| Windows-1252 opt-out. Warnings for letters that look the same. Limits on the targets of OUTPUT symlinks | A reported need and a defined policy | §G17. `DESIGN.md` §A6.8. `merge-session::io` |
| Windows MSI, signing and winget distribution | Requests for an installer. A certificate, and permission to install `cargo-wix` | `DESIGN.md` §E7.2 |
| gpui-kit upgrade, or a new location for the editor patch | A dependency fix that is necessary. A new location and upstream submissions must have the approval of the owner | `gpui-kit-issues.md`. `vendor/gpui-base/PATCHES.md` |
| Use the `WorkspaceOperationRunner` of jj for snapshot, import and export, transaction end and stale recovery | The runner becomes public in `jj-frontend`. Check at each jj upgrade | `jj-upgrade.md` §5. `DESIGN.md` part I |
| `diff --since` with more than one revision on each side, as `jj interdiff` 0.48 takes them | A workflow that compares a rewritten stack | spec §7.5.4. `DESIGN.md` §I6 |
| A diff of two versions with conflicts, one term at a time. The later version opens as a merge, and Show as diff shows `snapshot` markers | A workflow where the marker diff hides which term changed | spec §6.1, §7.5.4. `DESIGN.md` §A7.1 |
| A separate region state for a resolution that a read-only merge takes from a later version. It shows as edited (`E`) | A reader who thinks that the mark shows their own edit | spec §7.5.4. `DESIGN.md` §I6 |
| git resolve-undo records | A gix writer that keeps and writes `REUC` | `gix-issues.md` |

Performance work starts only after a measured failure. Error-type cleanup occurs together with work in the affected path. Neither is a separate task for the whole project.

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

Open: lines of a hunk into an existing commit. jj has no rule for it, and the rebase of the commits above can conflict where absorb's trial merge does not look.

### L7 Split in git

Built: `GitRepository::split` (`vcs-git::split`) divides the files on disk against `HEAD` into commits on `HEAD`, through the command line and the window. `-r` and `--parallel` must have jj. Spec §7.5.6, `DESIGN.md` §I8. Tests in `vcs-git/tests/split.rs`.

### L8 Parity of split and absorb

Built: both windows have Save, which writes and keeps the window, and Undo of the last write that kept the window (split: jj only). Both have the placement button and its footer, rows for the new commits that a Save wrote, and the footer of skipped paths. `absorb --parallel` puts each new commit on the parents of `@`. `absorb -f REV` absorbs from another commit, as split's `-r` splits one. Both skip binary files. Spec §7.5.3, §7.5.6. `DESIGN.md` §I4, §I8. Tests in `vcs-jj/tests/jj/absorb.rs`, `vcs-jj/tests/jj/split.rs`, `merge-app/tests/absorb.rs` and `merge-app/tests/split.rs`.

### L9 One routing tool: the decisions

Split and absorb route the changes of one source to commits. Absorb also routes to existing commits, and starts each hunk in the commit that wrote its lines. Thus split is absorb with no existing commits and with each change in the source at the start. The two become one tool with two presets. This lets a user absorb some changes and split the others into new commits in one window and one operation.

- `split` and `absorb` stay as commands. They are presets of one request:
  - `split`: no existing commits (`--into 'none()'`), each change starts in the source.
  - `absorb`: existing commits from `--into`, each hunk starts in the commit that wrote its lines.
- One listing, with the change model of absorb. A deleted text file gives hunks, so a deletion of lines can go into the commit that wrote them. The path is removed in a tree that takes all its hunks. A deleted empty file and a deleted file that is not text stay whole `deleted` changes. Thus `split --list` numbers the changes of a deleted text file in a different way.
- One write. With no change into an existing commit, the new-commit write of absorb merges two equal trees with the chosen tree, so it cannot conflict, as the chain of §I8 could not.
- The annotation runs only for `absorb`, or when the user asks for it in the window. A split listing reads no annotation, so its cost stays the same.
- In git, the tool has no existing commits. git rewrites no earlier commit (`AGENTS.md`, jj first). `absorb` stays jj-only.
- Lines into an existing commit stay open (§L6).

### L10 One listing

Built: a deleted text file gives hunks in `split`, in jj and in git, as in absorb. A deleted empty file is a whole `deleted` change in both tools. In jj, the two tools share one listing (§L11). Tests in `vcs-jj/tests/jj/split.rs`, `vcs-jj/tests/jj/absorb.rs` and `vcs-git/tests/split.rs`.

### L11 One request in `vcs-jj`

Built: `JjRepository::route` lists and writes for both presets. `split` calls it with `--into none()` and `Start::Source`, so it reads no annotation. A split moves no hunk, so the new-commit write of absorb merges nothing and cannot conflict: one write path serves both (`DESIGN.md` §I4, §I8). The split tests found two defects in that write, now fixed: a path with no file removed a directory there, and the parallel tree of the source had no check of its paths. The errors are one set: `no change N; there are M` and `SOURCE has children; --parallel splits only a commit without children`.

### L12 One command line

Built: `absorb` takes `-r` and `--revision` as second names of `--from`. `absorb -m` with `--to` is the command line that absorbs and splits in one operation. The two lists keep their formats: the `--json` schema of `split` is the same in git, which has no existing commits.

### L13 One window

Built. The split and absorb windows stay two views over the shared `route_host` and `route_view`, one for each preset. They share the files, panes, commit column, keys, Save, Undo and the close question. A merged `route_window` gives no new behaviour, because the hand-over below does the combined job. In jj, an **Absorb** button in the split window makes the absorb window the view of the same window (`absorb_window::take_window`). It lists the source for absorb with the changes and lines sent to new commits as `--to` choices, at the operation of the split listing, and the annotation sends each other hunk to the commit that wrote its lines. When the repository moved, the split view stays with its choices. Else it hands over the listing, the new commits with their descriptions, the placement and its writes, so Undo takes back its last Save. The annotation runs off the UI thread, as each absorb listing does. git has no Absorb button.

### L14 Documents

Built. Spec §7.5.3 opens with a table of the two presets, and §7.5.6 specifies the Absorb button. The section numbers stay, because the code and tests cite them. `DESIGN.md` §I4 and §I8 describe the shared routing and the hand-over. `ARCHITECTURE.md` names `route_host::take_window`. `USER-GUIDE.md` gives `-r` for absorb and Absorb in the split window.
