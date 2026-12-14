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

triad is a **fast** native 3-way merge and 2-way diff tool. It is written in Rust and GPUI. It is made for [Jujutsu](https://www.jj-vcs.dev/latest/) and has full Git support. It runs on macOS, Linux and Windows. It opens a merge of one million lines x10 faster than VS Code. It merges as your VCS does, and it resolves conflicts in the repository. The binary is `triad-merge`.

![The triad merge window: left and right inputs above, the result below, with conflict 2 of 20 selected](images/merge.png)

## Why triad

- **Jujutsu first.** In a Jujutsu (jj) repository, triad merges with the rules of jj. It resolves conflicts in mutable commits. It shows the versions of a file from the operation log. It compares a change with its earlier versions and can reuse earlier resolutions. It absorbs edits into the commits that wrote the lines (§ Jujutsu-enabled features).
- **Fast.** A merge of 1M lines opens in 1.3 s. VS Code takes 13–17 s. triad uses less than half of the memory, with syntax highlighting on and smooth scroll (§ Performance).
- **Git parity.** In a git repository, triad merges as `git merge-file` does, byte for byte. Each feature that git can support operates in both.
- **Checked semantics.** Two oracle corpora lock the behaviour of the engine: approximately 1,970 merges from jj-lib and 1,950 triples from `git merge-file`.
- **No jj or git binaries.** triad reads and writes repositories in its own process, through jj-lib and gix.
- **Scriptable.** A headless mode and `--json` output give the merge model to scripts, tests and agents.
- **No unsafe code.** The workspace forbids it.

## Features

**3-way merge.** The left and right panes are side by side. Each pane shows the changes of its side from the base. The result pane is below them, and you can edit it. triad applies a change on one side automatically. It also applies a change that is the same on both sides. You can resolve each conflict in these ways:

- Pick sources in order: left, base, right, or more than one.
- Click the `!` of a block in the gutter of the result. triad keeps only the side of that block.
- Type in the result.
- Take one side for all the conflicts that are left.

One undo history contains the picks and the edits.

**Moved and duplicated code.** If a side moved a block, the block shows in teal at both ends. A pill at each end goes to the other end. If both sides add the same block at different locations, the merge contains it two times without a conflict. triad counts the two copies, shows an outline around them, and offers to delete one.

**File diff.** The diff window has two editable, aligned panes. Each pane can copy text to the other side. Moved blocks show at both ends. `triad-merge diff PATH` compares a working-copy file with its parent revision, and saves edits to the working copy. A conflicted file opens in the merge window.

![The triad diff window: two Python files side by side, with moved code in teal and a pill naming the line of its other end](images/diff.png)

**Directory diff.** These inputs open a list of the files that are different: two directories, a revision against the working copy, `jj diff --tool` or `git difftool -d`. The list pairs renames and copies as jj pairs them. Each file opens in the diff window.

**Resolve from the repository.** `triad-merge resolve` opens the conflicted files one after the other. In jj, the files come from the working-copy commit. In git, they come from the index. git stages a resolved save. jj records each save as a separate operation, which `jj undo` reverts.

**Select changes.** `jj split --tool triad` and other interactive jj commands open Select changes. Keep or drop each change, line or file. For `jj split`, jj makes two commits from your choice. To make more than two commits in one window, each with its description, use `triad-merge split` (§ Jujutsu-enabled features). `triad-merge stage`, `unstage` and `discard` use the same controls for the git index and working tree.

![Select changes under jj split: the changed files in a list, one of them kept in part, with the parent, the change and the selected result beside it](images/edit.png)

**Line origins.** A blame column shows the commit, the author and the jj change that wrote each line.

**Merge refinements.** All refinements are optional, except the first:

- Conflict refinement removes the lines that both sides share from the ends of a conflict, as `zdiff3` in git does.
- Word-level merge tries each conflict again word by word, as `merge.hunk-level = "word"` in jj does.
- Deep refinement removes shared blocks from the middle of a conflict.
- Syntax boundaries prevent a refinement cut inside a syntax node.
- Suggestions give resolutions for common shapes, but do not apply them. The shapes are inserts on both sides, sorted lists, a duplicated block, and a block that one side moved and the other side edited.

**Editor.** triad has syntax highlighting for Rust, Go, C, C++, C#, Python, Swift, Java, Kotlin, HTML, JavaScript, TypeScript, TSX, JSON, YAML, TOML, CSS, Markdown, Bash and Zig. It selects the language from the file extension or from the `#!` line of a script. The editor also has these functions:

- An overview ruler, search and replace, soft wrap and scroll sync.
- Collapsed unchanged regions, and visible whitespace in all panes.
- A comparison that ignores whitespace or case, ignore patterns and line-ending control.
- Recovery journals and a plain-text config file.

**14 languages.** The windows are available in English, Spanish, simplified Chinese, traditional Chinese, Japanese, Korean, German, French, Brazilian Portuguese, Ukrainian, Polish, Dutch, Swedish and Russian. They use the language of the system, or `ui-language` in the config file. The command line always uses English.

**Text.** triad reads UTF-8 and UTF-16, each with or without a BOM. It reads all other text as Windows-1252, and saves it back byte for byte. Invisible and bidirectional characters show as badges with their code points. Thus a Trojan Source trick shows in its true order.

## Jujutsu-enabled features

These features use jj functions that git does not have. In a git repository, each command exits with code 3. §3 of [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) shows each command.

- **Conflicts in mutable commits.** `triad-merge stack` shows the conflicted mutable commits in a window. You can open each conflicted path from there. `resolve PATH -r REV` resolves in that commit without `jj edit`. A save rewrites the commit and rebases its descendants. If this changes the conflicts of a descendant, triad asks first.
- **File history from the operation log.** `triad-merge history PATH` shows each version of a file across the jj snapshots. Open a version to see what it changed. Alternatively, compare it with the working copy, and copy back the text that you wrote over.
- **Earlier versions of a change.** `triad-merge evolog` shows each version of a change from the jj evolog. Select a version to see the files that the change edited since then. triad removes the effect of a rebase, as `jj interdiff` does. `diff --since OLD` does the same on the command line.
- **Reuse an earlier resolution.** A change can return to a conflict that it had before. Then `resolve PATH --reuse --headless` uses the resolution that the evolog kept.
- **Absorb.** `triad-merge absorb` sends each working-copy hunk to the commit that last changed its lines. A window shows the target of each hunk. You can send a hunk to a different commit, or keep it. A hunk that would conflict in its target stays, and the window gives the reason.
- **Split into commits.** `triad-merge split` opens Split into commits. Send each hunk or file from `@` to one of up to nine new commits and give each commit a description. The window shows the commit of each change by colour. Save writes the commits and keeps the window open. Done writes the commits and closes the window.

Each feature has a form for scripts: `--list`, `--json` or `--headless`.

By default, the stack window shows mutable commits with conflicts and their conflicted files. An inherited conflict comes from an ancestor.

<img src="images/stack.png" width="421" alt="The triad stack window: four conflicted commits, each with its conflicted files">

## Performance

These values are for a release build on a Mac M4 Pro, with a 120 Hz display and plain text. [Spec](docs/SPEC.md) §9 gives the targets. `script/measure-app` and the benchmarks measure against them.

| Operation | 100k lines | Target | 1M lines | Target |
|---|--:|--:|--:|--:|
| Load and merge | 50–53 ms | 100 ms | 525–544 ms | 1 s |
| Command to first frame | 169–212 ms | 300 ms | 706–854 ms | 1.5 s |
| Scroll, frame interval p95 | 8.3 ms | one refresh | 8.4 ms | one refresh |
| Pick a side, max | 0.7 ms | 16 ms | 7.4 ms | 16 ms |
| Keystroke, max | 0.7 ms | 8 ms | 4.7 ms | 8 ms |
| Peak resident memory | 216 MB | 300 MB | 955 MB | 2 GB |

An idle window draws nothing.

### Against VS Code

These values are for the same merges in the merge editor of VS Code 1.150, with extensions off, on the same machine. The open time is from the start of the app until the app is idle. The memory value includes all processes of each app.

| | triad | VS Code |
|---|--:|--:|
| Open 100k lines, 261 conflicts | 0.3–0.4 s | 4.1–7.5 s |
| Open 1M lines, 2537 conflicts | 1.3 s | 13–14 s |
| Memory, 100k lines | 294–299 MB | 1.2 GB |
| Memory, 1M lines | 889 MB | 2.3 GB |

At 1M lines, VS Code stops syntax highlighting. triad keeps it on.

## Install

triad is available as release binaries, and you can build it from source. It is not on crates.io. The `triad-merge` crate on crates.io only reserves the name. Thus `cargo install triad-merge` does not install triad.

### From a release

Download the archive for your platform from [Releases](https://github.com/lookbusy1344/triad-merge/releases).

- **macOS:** `triad.app`, with an ad hoc signature. It is not notarised. Remove the quarantine with `xattr -dr com.apple.quarantine triad.app`. Copy the app to `/Applications`. Then run the `install` and `ln` lines below.
- **Linux:** an AppImage or a `.tar.gz`, for glibc 2.35 or later.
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

`install` registers the binary that it runs from. It writes to the user config of jj or to the global config of git, and does not change other settings. `--config FILE` writes to a different file. `install --jj --diff-editor` also sets triad as the editor that `jj split` and `jj squash -i` open. If you move the binary, run `install` again.

## Use

[`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) gives all commands: jj first, then git, then plain files.

```sh
jj resolve                               # each conflicted file, in turn
jj diff --tool triad                     # the changed files, in a list
jj split --tool triad                    # choose which changes stay in this commit
git mergetool                            # each conflicted file; git stages a resolved save
git difftool -d                          # the changed files, in a list
triad-merge stage                        # git: choose which changes go into the index
triad-merge resolve                      # the same as jj resolve or git mergetool, without the VCS binary
triad-merge diff src/lib.rs              # a file against its parent; edits save to the working copy
triad-merge diff --rev main              # the changed files against main
triad-merge BASE LEFT RIGHT -o OUTPUT    # a merge of three files
triad-merge diff LEFT RIGHT              # two files or two directories
triad-merge                              # the open dialog
```

triad follows the repository. It uses the semantics of jj in a jj repository, and the semantics of git in all other locations. In a jj repository, `git mergetool` exits with code 3. Use `jj resolve`.

Exit codes: 0 all conflicts resolved, 1 conflicts left, 2 cancelled, 3 error.

`fixtures/demo` contains merges and directories that you can try by hand ([`fixtures/demo/README.md`](fixtures/demo/README.md)).

## Code size

`crates/` contains approximately 119,000 lines of Rust, without blank lines and comments, as `script/code-size` counts them. Tests are more than half of the lines.

| Part | Lines |
|---|---|
| Product code | 48,000 |
| Tests: `tests/`, `#[cfg(test)]` modules and test-support modules | 68,000 |
| Benchmarks and examples | 2,000 |

The GPUI shell, `merge-app`, has 21,000 lines of product code. `merge-core` has 6,500. The count does not include `vendor/`.

## Documents

| File | Contents |
|---|---|
| [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) | How to use triad, jj then git |
| [`docs/json-schema.md`](docs/json-schema.md) | JSON output and merge commands |
| [`CHANGELOG.md`](CHANGELOG.md) | The changes in each release |
| [`docs/human-testing.md`](docs/human-testing.md) | Tests by hand, step by step: diff, merge and the jj features, with the expected output |
| [`fixtures/demo/README.md`](fixtures/demo/README.md), [`fixtures/conflict-repo/README.md`](fixtures/conflict-repo/README.md) | Inputs to try triad by hand |
| [`docs/SPEC.md`](docs/SPEC.md) | Behaviour |
| [`docs/PLAN.md`](docs/PLAN.md) | Status, next steps and open work |
| [`docs/PLAN-diff-editor.md`](docs/PLAN-diff-editor.md) | The open sections of the diff editor, part H |
| [`docs/DESIGN.md`](docs/DESIGN.md) | Design: reasons, decisions, measurements |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | The crates, their main types, and how a run moves through them |
| [`docs/STYLE.md`](docs/STYLE.md) | UI style |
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
