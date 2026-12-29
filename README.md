<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/triad-logo-dark.svg">
  <img src="images/triad-logo.svg" alt="triad" width="280">
</picture>

# triad-merge

[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon-blue)](https://github.com/lookbusy1344/triad-merge/releases)
[![Linux](https://img.shields.io/badge/Linux-x64%20%7C%20ARM64-blue)](https://github.com/lookbusy1344/triad-merge/releases)
[![Windows](https://img.shields.io/badge/Windows-x64%20%7C%20ARM64-blue)](https://github.com/lookbusy1344/triad-merge/releases)
[![Release](https://img.shields.io/github/v/release/lookbusy1344/triad-merge?include_prereleases)](https://github.com/lookbusy1344/triad-merge/releases)

[![Build & test](https://github.com/lookbusy1344/triad-merge/actions/workflows/triad.yml/badge.svg)](https://github.com/lookbusy1344/triad-merge/actions/workflows/triad.yml)
[![CodeQL](https://github.com/lookbusy1344/triad-merge/actions/workflows/github-code-scanning/codeql/badge.svg)](https://github.com/lookbusy1344/triad-merge/actions/workflows/github-code-scanning/codeql)
[![Cargo audit](https://github.com/lookbusy1344/triad-merge/actions/workflows/audit.yml/badge.svg)](https://github.com/lookbusy1344/triad-merge/actions/workflows/audit.yml)

triad is a fast native merge and diff tool for [Jujutsu](https://www.jj-vcs.dev/latest/) (jj) and git. It is written in 100% safe Rust with GPUI, and runs on macOS, Linux and Windows.

It has special features for jj. Most of them use data that only jj records, so they are not possible in git:

- [**Stack**](#resolve-conflicts-in-mutable-commits-jj-only): resolve conflicts in a stack of commits.
- [**Resolve**](#resolve-a-merge-of-three-or-more-parents-jj-only): resolve a merge of three or more parents.
- [**Split**](#split-into-commits): divide `@` into commits (also in git).
- [**Absorb**](#absorb-jj-only): send each edit to the commit that last changed its lines.
- [**History**](#file-history-from-the-operation-log-jj-only): read the versions of a file from the operation log.
- [**Evolog**](#earlier-versions-of-a-change-jj-only): compare a change with its earlier versions.
- [**Converge**](#converge-a-divergent-change-jj-only): replace the copies of a divergent change with one commit.
- [**Select changes**](#select-changes): keep or drop each file, change or line (also in git).

![The triad merge window: left and right inputs above, the result below, with conflict 2 of 20 selected](images/merge.png)

## Why triad

- **Made for jj.** In a jj repository, triad merges with the rules of jj. It reads and writes conflicts in commits, the operation log and the evolog.
- **Git parity.** In a git repository, triad merges as `git merge-file` does, byte for byte. Each feature that git can support operates in both.
- **Fast.** A merge of 1M lines opens in 1.3 s. VS Code takes 12 s. triad uses less than half of the memory, with syntax highlighting on and smooth scroll (§ Performance).
- **Checked semantics.** Two oracle corpora lock the behaviour of the engine: approximately 1,970 merges from jj-lib and 1,950 triples from `git merge-file`.
- **No jj or git binaries.** triad reads and writes repositories in its own process, through jj-lib and gix.
- **Scriptable.** Each window has a form for scripts and agents: `--list`, `--json` or `--headless`. An agent can also open a window with its proposal, for you to examine (§ Review what an agent proposes). A skill is included to help your agents use it.
- **No unsafe code.** 100% safe Rust.

## Jujutsu features

Features with **(jj only)** in the heading use data that git does not record. The other features also operate in git. The links in each section open §3 of [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md#3-jujutsu-jj), which gives each command.

### Resolve conflicts in mutable commits (jj only)

jj records conflicts in commits, so a rebase never stops. [`triad-merge stack`](docs/USER-GUIDE.md#resolve-conflicts-in-mutable-commits-jj-only) shows the conflicted mutable commits and their conflicted files. Open a file to resolve it in its commit, without `jj edit`. A save rewrites the commit and rebases its descendants. If this changes the conflicts of a descendant, triad asks first. An inherited conflict comes from an ancestor, and the list tells you which commit to resolve first.

<img src="images/stack.png" width="420" alt="The triad stack window: four conflicted commits, each with its conflicted files">

### Resolve a merge of three or more parents (jj only)

jj can merge any number of parents, but `jj resolve` supports conflicts of two sides at most. This limit is in jj: it is the same for each merge tool, and for the merge editor of jj. [`triad-merge resolve`](docs/USER-GUIDE.md#resolve-a-merge-of-three-or-more-parents-jj-only) does not use `jj resolve`. It opens a conflict of any number of sides, with one pane for each side. Pick the sides that you want in sequence, or edit the result.

![A merge of three parents: side 1, side 2 and side 3 next to each other, each with the change ID and description of its parent, over the result. The badge shows conflict 1 of 2 with 3 of 3 sides](images/sides.png)

### Split into commits

[`triad-merge split`](docs/USER-GUIDE.md#split-into-commits) divides the work in `@` into up to nine new commits. The files of `@` and the new commits share a column, and the panes show the current file. Send each hunk or file to a commit with a key, or click its dot to step it to the next commit. Give each commit a description. Colours show the commit of each change. The new commits go in order below `@`, or in parallel on its parents. In jj, **Absorb** keeps the new commits and sends each other hunk to the commit that last changed its lines, in one operation. In git, `split` divides the working tree against `HEAD` into new commits on `HEAD`.

![Split into commits: Absorb in the title bar, a column with four files over @ and three new commits, each with its number on a chip of its colour and its description, and the panes of discounts.py with one line of a rewritten function going to commit 3 on a purple band and its other lines to commit 2 on an orange band](images/split.png)

### Absorb (jj only)

[`triad-merge absorb`](docs/USER-GUIDE.md#absorb-working-copy-edits-into-the-commits-that-wrote-the-lines-jj-only) sends each hunk in `@` to the commit that last changed its lines. The window has the layout of Split into commits, with the commits that exist in place of new ones. Each hunk has a dot in the colour of its target. Send a hunk to a different commit with a key or a click on its dot, or keep it in `@`. A hunk that would conflict in its target stays, and the window gives the reason. A new file or a change of the executable bit goes where you send it: into a new commit, or into a commit after the last one that changes its path. `jj undo` reverts the absorb.

![The absorb window: a column with four files over @, three commits and a new commit with its description, and the panes of discounts.py with a rewritten function going to commit 2 on an orange band](images/absorb.png)

### File history from the operation log (jj only)

jj records a snapshot of the working copy at each jj command. [`triad-merge history PATH`](docs/USER-GUIDE.md#diff-against-an-earlier-state-of-the-working-copy-jj-only) shows each version of a file across these snapshots. Thus code that you wrote over between two commits is still available. Open a version to see what it changed, or compare it with the file and copy back the lost text.

<img src="images/history.png" width="600" alt="The triad history window: seven versions of src/upload.py, newest first, each with its operation, local time, description and a compare icon button">

### Earlier versions of a change (jj only)

[`triad-merge evolog`](docs/USER-GUIDE.md#compare-a-change-with-an-earlier-version-of-itself-jj-only) shows each version of a change from the jj evolog. Select a version to see the files that the change edited since then. triad removes the effect of a rebase, as `jj interdiff` does. `diff --since OLD` does the same on the command line.

<img src="images/evolog.png" width="520" alt="The triad evolog window: nine versions of a change, newest first, the top one marked @; below them the three files the change edited since the selected version">

### Converge a divergent change (jj only)

A change is divergent when two or more visible commits have the same change ID, for example after you edit it on two computers. Two branches that diverge are different: they have separate change ID's. [`triad-merge converge`](docs/USER-GUIDE.md#converge-a-divergent-change-jj-only) replaces the copies of a divergent change with one commit. The window shows the merged commit before it is written. You fix the conflicted files, change the description or a merged file if necessary, then click Done one time.

<img src="images/converge.png" width="520" alt="The triad converge window: two divergent changes; the open one has an outline round its values and its two copies, a red triangle with the number of its conflicts, and a button for each copy at the parents and the description; below them a conflicted file and two merged files">

### Reuse an earlier resolution (jj only)

A change can return to a conflict that it had before. [`resolve PATH --reuse --headless`](docs/USER-GUIDE.md#reuse-an-earlier-resolution-jj-only) then applies the resolution that the evolog kept.

### Select changes

`jj split --tool triad`, `jj squash -i` and the other interactive jj commands open [Select changes](docs/USER-GUIDE.md#select-changes). Keep or drop each file, change or line. `triad-merge stage`, `unstage` and `discard` use the same window for the git index and working tree.

![Select changes under jj split: the changed files in a list, one of them kept in part, with the parent, the change and the selected result beside it](images/edit.png)

## Review what an agent proposes

An agent, such as Claude Code, can propose a split, an absorb, a converge, a conflict resolution or a selection for the git index. triad opens the window with the choices of the agent already made. In a split, an absorb or a converge, it also shows the reason for each choice. You change what you do not want. Only Done or a save in the window writes. For a split, an absorb or a converge, JSON lines then tell the agent what you accepted.

```sh
triad-merge split -m "Validate rows" --to 1=1 --note 1="Only the check" --review --listed-at TOKEN --json
triad-merge resolve PATH --commands FILE --listed-at TOKEN
triad-merge stage PATH --commands FILE --listed-at TOKEN
```

TOKEN comes from the list that the agent read. If the changes or the merge are different from that list, triad opens no window. Split and conflict resolution operate in jj and in git, absorb and converge in jj, and `stage`, `unstage` and `discard` in git.

To use this with Claude Code, copy the directory of the [agent skill](agent-skill/triad-merge/SKILL.md) from a clone of triad:

```sh
mkdir -p ~/.claude/skills/triad-merge && cp agent-skill/triad-merge/*.md ~/.claude/skills/triad-merge/
```

Then ask, for example: "Split my changes into commits, and let me review them first." [The guide](docs/USER-GUIDE.md#use-triad-with-your-agent) has examples of a split, an absorb and a conflict that you can run.

## Merge and diff

triad also has the usual functions of a merge and diff tool, in jj, git and for plain files. [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md#2-the-windows) §2 shows each window.

- [**3-way merge**](docs/USER-GUIDE.md#the-merge-window) with an editable result, picks in order, one undo history for picks and edits, and optional refinements: `zdiff3`-style trim, word-level merge, syntax boundaries and suggested resolutions.
- [**Moved and duplicated blocks**](docs/USER-GUIDE.md#moved-and-duplicated-blocks) show at both ends. A block that both sides add at different locations merges without a conflict.
- [**File and directory diff**](docs/USER-GUIDE.md#the-diff-window) with two editable panes. The directory list pairs renames and copies as jj does.
- **Resolve from the repository** with `jj resolve`, `git mergetool` or `triad-merge resolve`.
- [**Line origins**](docs/USER-GUIDE.md#line-origins): the commit, author and jj change of each line.
- **Editor**: syntax highlighting for 20 languages, search and replace, soft wrap, scroll sync and recovery journals.
- [**Text**](docs/USER-GUIDE.md#text-encodings): UTF-8, UTF-16 and Windows-1252, saved back byte for byte. Invisible and bidirectional characters show as badges, so a Trojan Source trick shows in its true order. Characters that look like ASCII, such as the Cyrillic `а` in `is_аdmin`, get a frame.
- **14 UI languages**, which follow the system or `ui-language` in the config file.

## Performance

These values are for a release build on a Mac M4 Pro, with a 120 Hz display and plain text. [Spec](docs/SPEC.md) §9 gives the targets. `script/measure-app` and the benchmarks measure against them.

| Operation | 100k lines | Target | 1M lines | Target |
|---|--:|--:|--:|--:|
| Load and merge | 50–58 ms | 100 ms | 534–550 ms | 1 s |
| Command to first frame | 184–275 ms | 300 ms | 730–878 ms | 1.5 s |
| Scroll, frame interval p95 | 8.3 ms | one refresh | 8.4 ms | one refresh |
| Pick a side, max | 0.8 ms | 16 ms | 4.0 ms | 16 ms |
| Keystroke, max | 0.8 ms | 8 ms | 4.2 ms | 8 ms |
| Peak resident memory | 213 MB | 300 MB | 945 MB | 2 GB |

An idle window draws nothing.

### Against VS Code

These values are for the same merges in the merge editor of VS Code 1.151, with extensions off, on the same machine. The open time is from the start of the app until the app is idle. The memory value includes all processes of each app.

| | triad | VS Code |
|---|--:|--:|
| Open 100k lines, 261 conflicts | 0.3–0.4 s | 4.4–4.5 s |
| Open 1M lines, 2537 conflicts | 1.3 s | 12.1–12.4 s |
| Memory, 100k lines | 294–298 MB | 1.2 GB |
| Memory, 1M lines | 888–892 MB | 2.4–2.5 GB |

At 1M lines, VS Code stops syntax highlighting. triad keeps it on.

## Install

triad is available as release binaries, and you can build it from source. It is not on crates.io. The `triad-merge` crate on crates.io only reserves the name. Thus `cargo install triad-merge` does not install triad.

### From a release

Download the archive for your platform from [Releases](https://github.com/lookbusy1344/triad-merge/releases).

- **macOS:** `triad.app`, with an ad hoc signature. It is not notarised. Remove the quarantine with `xattr -dr com.apple.quarantine triad.app`. Copy the app to `/Applications`. Then run the `install` and `ln` lines below.
- **Linux:** an AppImage or a `.tar.gz`, for glibc 2.35 or later. Use the `.tar.gz` for a merge tool of jj or git: it starts without a mount. Keep the binary in its folder, and put a symlink to it on `PATH`. Use the AppImage to try triad from one file. On Wayland, the desktop shows the app icon only when the desktop entry is installed. Run these commands in the folder of the `.tar.gz`:

  ```sh
  install -Dm644 triad-merge.desktop ~/.local/share/applications/triad-merge.desktop
  install -Dm644 triad-merge.svg ~/.local/share/icons/hicolor/scalable/apps/triad-merge.svg
  ```

- **Windows:** `triad-merge.exe`, which tools call, and `triad-merge-gui.exe`. The two files have no signature, so SmartScreen gives a warning on the first run.

### From source (macOS)

These items are necessary: an Apple Silicon Mac on macOS 27 or later, the Xcode Command Line Tools and `rustup`. With Xcode 27 or later, the app icon also follows dark mode and icon tint. Run these commands from the repository root:

```sh
script/macos-app                                                   # builds target/release/triad.app
rm -rf /Applications/triad.app
cp -R target/release/triad.app /Applications/
/Applications/triad.app/Contents/MacOS/triad-merge install --jj    # jj resolve, jj diff --tool triad
/Applications/triad.app/Contents/MacOS/triad-merge install --git   # git mergetool, git difftool
ln -sf /Applications/triad.app/Contents/MacOS/triad-merge ~/.local/bin/triad-merge
```

The link puts `triad-merge` on your `PATH`, and follows each new copy of the app. To update, pull, then run the first three commands again. If an old `triad-merge` hides the link, `which -a triad-merge` finds it.

### From source (Windows)

These items are necessary: Windows 11 x64, the Visual Studio Build Tools with the C++ workload, `rustup` and PowerShell 7. Run these commands from the repository root, in PowerShell:

```powershell
script/windows-app.ps1                                # builds target\release\triad-merge.exe and triad-merge-gui.exe
target\release\triad-merge.exe install --jj           # jj resolve, jj diff --tool triad
target\release\triad-merge.exe install --git          # git mergetool, git difftool
```

`script/windows-app.ps1 dist` builds with fat LTO into `target\dist`, as a release does. The two builds put the commit in the About window. In a jj repository, they also put the jj change there.

### Register with jj and git

[`install`](docs/USER-GUIDE.md#1-set-up) registers the binary that it runs from. It writes to the user config of jj or to the global config of git, and does not change other settings. `--config FILE` writes to a different file. `install --jj --diff-editor` also sets triad as the editor that `jj split` and `jj squash -i` open. If you move the binary, run `install` again.

## Use

[`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) gives all commands: jj first, then git, then plain files.

```sh
jj resolve                               # each conflicted file, in turn, with two sides at most
jj diff --tool triad                     # the changed files, in a list
jj split --tool triad                    # choose which changes stay in this commit
git mergetool                            # each conflicted file; git stages a resolved save
git difftool -d                          # the changed files, in a list
triad-merge stage                        # git: choose which changes go into the index
triad-merge resolve                      # each conflicted file, with any number of sides, without the VCS binary
triad-merge diff src/lib.rs              # a file against its parent; edits save to the working copy
triad-merge diff --rev main              # the changed files against main
triad-merge BASE LEFT RIGHT -o OUTPUT    # a merge of three files
triad-merge diff LEFT RIGHT              # two files or two directories
triad-merge                              # the open dialog
```

triad follows the repository. It uses the semantics of jj in a jj repository, and the semantics of git in all other locations. In a jj repository, `git mergetool` exits with code 3. Use `triad-merge resolve` or `jj resolve`.

Exit codes of a merge: 0 all conflicts resolved, 1 conflicts left, 2 cancelled, 3 error. The guide gives the codes of [each command](docs/USER-GUIDE.md#8-exit-codes).

`fixtures/demo` contains merges and directories that you can try by hand ([`fixtures/demo/README.md`](fixtures/demo/README.md)).

## Code size

`crates/` contains approximately 156,000 lines of Rust, without blank lines and comments, as `script/code-size` counts them. Tests are more than half of the lines.

| Part | Lines |
|---|---|
| Product code | 67,000 |
| Tests: `tests/`, `#[cfg(test)]` modules and test-support modules | 86,000 |
| Benchmarks and examples | 3,000 |

The GPUI shell, `merge-app`, has 30,000 lines of product code. `merge-core` has 9,000. The count does not include `vendor/`.

## Documents

| File | Contents |
|---|---|
| [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) | How to use triad, jj then git |
| [`docs/SETTINGS.md`](docs/SETTINGS.md) | Each key of the config file, with an example |
| [`docs/json-schema.md`](docs/json-schema.md) | JSON output and merge commands |
| [`agent-skill/triad-merge/SKILL.md`](agent-skill/triad-merge/SKILL.md) | A skill that tells an agent, such as Claude Code, how to propose changes with triad. The other files of its directory give the steps of each task |
| [`CHANGELOG.md`](CHANGELOG.md) | The changes in each release |
| [`docs/human-testing.md`](docs/human-testing.md) | Tests by hand, step by step: diff, merge and the jj features, with the expected output |
| [`fixtures/demo/README.md`](fixtures/demo/README.md), [`fixtures/conflict-repo/README.md`](fixtures/conflict-repo/README.md) | Inputs to try triad by hand |
| [`docs/SPEC.md`](docs/SPEC.md) | Behaviour |
| [`docs/PLAN.md`](docs/PLAN.md) | Status, next steps and open work |
| [`docs/PLAN-diff-editor.md`](docs/PLAN-diff-editor.md) | The open sections of the diff editor, part H |
| [`docs/DESIGN.md`](docs/DESIGN.md) | Design: reasons, decisions, measurements |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | The crates, their main types, and how a run moves through them |
| [`docs/embedding.md`](docs/embedding.md) | How another GPUI application opens the windows of triad |
| [`docs/STYLE.md`](docs/STYLE.md) | UI style |
| [`docs/dock-icon.md`](docs/dock-icon.md) | The steps to build a macOS Dock icon that follows the window theme |
| [`docs/mark-colours.md`](docs/mark-colours.md) | The colours and geometry of the mark |
| [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md) | How to build and test triad |
| [`AGENTS.md`](AGENTS.md) | Rules for changes and docs, the commit gate and commands |
| [`docs/test-repos.md`](docs/test-repos.md) | Scripts that build test repositories, and what they test |
| [`docs/scroll-debugging.md`](docs/scroll-debugging.md) | Trackpad scroll: failure modes and how to make them occur again |
| [`docs/residue.md`](docs/residue.md) | Files that triad and its scripts do not remove |
| [`docs/gpui-kit-issues.md`](docs/gpui-kit-issues.md), [`docs/gix-issues.md`](docs/gix-issues.md) | Problems in the UI toolkit and gix, and the solutions in triad |
| [`docs/jj-upgrade.md`](docs/jj-upgrade.md) | The steps of a jj upgrade |
| [`docs/gpui-kit-upgrade.md`](docs/gpui-kit-upgrade.md) | The steps of a gpui-kit upgrade |
| [`docs/release.md`](docs/release.md) | The steps of a release |
| [`docs/release-checklist.md`](docs/release-checklist.md) | Checks by hand before a release |

## Licence

MIT.
