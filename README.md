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

triad is a **fast** native 3-way merge and 2-way diff tool, written in Rust and GPUI, built for [Jujutsu](https://www.jj-vcs.dev/latest/) with full Git support. It runs on macOS, Linux and Windows. It opens a million-line merge x10 faster than VS Code, merges as your VCS does, and resolves conflicts in the repository. The binary is `triad-merge`.

![The triad merge window: left and right inputs above, the result below, with conflict 2 of 20 selected](images/merge.png)

## Why triad

- **Jujutsu first.** In a Jujutsu (jj) repository triad merges with jj's rules. It also resolves conflicts in any commit, walks a file through the operation log, compares a change with its earlier versions, reuses earlier resolutions and absorbs edits into the commits that wrote the lines (§ Jujutsu-enabled features).
- **Fast.** A 1M-line merge opens in 1.3 s, against 13–17 s in VS Code, in under half the memory, with highlighting on and smooth scrolling (§ Performance).
- **Git parity.** In a git repository triad merges as `git merge-file` does, byte for byte. Every feature git can support works in both.
- **Checked semantics.** Two oracle corpora pin the engine: about 1,970 merges from jj-lib and 1,950 triples from `git merge-file`.
- **No jj or git binaries.** triad reads and writes repositories in-process through jj-lib and gix.
- **Scriptable.** A headless mode and `--json` output expose the merge model to scripts, tests and agents.
- **No unsafe code.** The workspace forbids it.

## Features

**3-way merge.** Left and right sit side by side, each showing its changes from base; the editable result sits below. Changes on one side, or the same change on both, apply on their own. Resolve each conflict by picking sources in order (left, base, right, or several), by clicking a block's `!` in the result's gutter to keep that block's side alone, by typing in the result, or by taking one side for every conflict left. One undo history covers picks and edits.

**Moved and duplicated code.** A block a side moved shows teal at both ends, with a pill that jumps to the other end. When both sides add the same block in different places, the merge holds it twice without a conflict; triad counts and outlines both copies and offers to drop one.

**File diff.** Two editable, aligned panes with copy to the other side. Moved blocks show at both ends. `triad-merge diff PATH` compares a working-copy file with its parent revision and saves edits to the working copy. A conflicted file opens in the merge window instead.

![The triad diff window: two Python files side by side, with moved code in teal and a pill naming the line of its other end](images/diff.png)

**Directory diff.** Two directories, a revision against the working copy, `jj diff --tool` or `git difftool -d` open a list of the files that differ, with renames and copies paired as jj pairs them. Each opens in the diff window.

**Resolve from the repository.** `triad-merge resolve` opens each conflicted file in turn, from jj's working-copy commit or git's index. git stages a resolved save; jj records each save as its own operation, which `jj undo` reverts.

**Choose changes.** `jj split --tool triad` and jj's other interactive commands open every changed file in one window, where each change, line or file is kept or dropped. `triad-merge stage`, `unstage` and `discard` do the same for git's index and working tree.

![The triad window under jj split: the changed files in a list, one of them kept in part, with the parent, the change and the selected result beside it](images/edit.png)

**Line origins.** A blame column shows the commit, author and jj change that wrote each line.

**Merge refinements**, all opt-in except the first:

- Conflict refinement trims lines both sides share off the ends of a conflict, as git's `zdiff3` does.
- Word-level merging retries each conflict word by word, as jj's `merge.hunk-level = "word"` does.
- Deep refinement splits shared blocks out of the middle of a conflict.
- Syntax boundaries keep refinements from cutting inside a syntax node.
- Suggestions offer, never apply, resolutions for common shapes: both sides inserting, sorted lists, a block moved on one side and edited on the other, a duplicated block.

**Editor.** Syntax highlighting for Rust, Go, C, C++, C#, Python, Swift, Java, Kotlin, HTML, JavaScript, TypeScript, TSX, JSON, YAML, TOML, CSS, Markdown, Bash and Zig, by file extension or a script's `#!` line. Overview ruler, search and replace, soft wrap, scroll sync, collapsed unchanged regions, visible whitespace in every pane, comparison that ignores whitespace or case, ignore patterns, line-ending control, recovery journals and a plain-text config file.

**14 languages.** English, Spanish, simplified Chinese, traditional Chinese, Japanese, Korean, German, French, Brazilian Portuguese, Ukrainian, Polish, Dutch, Swedish and Russian. The windows follow the system's language, or `ui-language` in the config file. The command line stays in English.

**Text.** UTF-8 and UTF-16, each with or without a BOM; any other text reads as Windows-1252 and saves back byte for byte. Invisible and bidirectional characters show as code-point badges, so a Trojan Source trick reads in its true order.

## Jujutsu-enabled features

These rely on jj features missing from git; in a git repository each exits 3. [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) §3 shows each command.

- **Conflicts in any commit.** `triad-merge stack` lists the conflicted mutable commits in a window; open any conflicted path from there. `resolve PATH -r REV` resolves in that commit without `jj edit`. A save rewrites the commit and rebases its descendants, and triad asks first when that changes a descendant's conflicts.
- **File history from the operation log.** `triad-merge history PATH` lists each version of a file across jj's snapshots. Open one to see what it changed, or compare it with the working copy and copy back what you overwrote.
- **Earlier versions of a change.** `triad-merge evolog` lists each version of a change from jj's evolog. Select one to list the files the change edited since, with any rebase taken out, as `jj interdiff` does; `diff --since OLD` does the same from the command line.
- **Reuse an earlier resolution.** When a change returns to a conflict it held before, `resolve PATH --reuse --headless` takes the resolution the evolog kept.
- **Absorb.** `triad-merge absorb` sends each working-copy hunk to the commit that last changed its lines. A window shows where each hunk goes and lets you send it elsewhere or keep it. A hunk that would conflict in its target stays, with the reason.

Each has a form for scripts: `--list`, `--json` or `--headless`.

The stack window lists each conflicted commit and its conflicted files; an inherited conflict comes from an ancestor.

<img src="images/stack.png" width="421" alt="The triad stack window: four conflicted commits, each with its conflicted files">

## Performance

Release build on a Mac M4 Pro, 120 Hz display, plain text. [Spec](docs/SPEC.md) §9 holds the targets; `script/measure-app` and the benchmarks check them.

| Operation | 100k lines | Target | 1M lines | Target |
|---|--:|--:|--:|--:|
| Load and merge | 50–53 ms | 100 ms | 525–544 ms | 1 s |
| Command to first frame | 169–212 ms | 300 ms | 706–854 ms | 1.5 s |
| Scrolling, frame interval p95 | 8.3 ms | one refresh | 8.4 ms | one refresh |
| Pick a side, max | 0.7 ms | 16 ms | 7.4 ms | 16 ms |
| Keystroke, max | 0.7 ms | 8 ms | 4.7 ms | 8 ms |
| Peak resident memory | 216 MB | 300 MB | 955 MB | 2 GB |

An idle window draws nothing.

### Against VS Code

The same merges in VS Code 1.150's merge editor, with extensions off, on the same machine. Open time runs from launch until the app goes idle. Memory covers all of each app's processes.

| | triad | VS Code |
|---|--:|--:|
| Open 100k lines, 261 conflicts | 0.3–0.4 s | 4.1–7.5 s |
| Open 1M lines, 2537 conflicts | 1.3 s | 13–14 s |
| Memory, 100k lines | 294–299 MB | 1.2 GB |
| Memory, 1M lines | 889 MB | 2.3 GB |

At 1M lines VS Code turns off syntax highlighting to cope; triad keeps it on.

## Install

triad ships as release binaries and builds from source; it is not distributed through crates.io. The `triad-merge` crate there only holds the name, so `cargo install triad-merge` does not install triad.

### From a release

Download the archive for your platform from [Releases](https://github.com/lookbusy1344/triad-merge/releases).

- **macOS:** `triad.app`, signed ad hoc and not notarised. Clear the quarantine with `xattr -dr com.apple.quarantine triad.app`, copy it to `/Applications`, then run the `install` and `ln` lines below.
- **Linux:** an AppImage or a `.tar.gz`, for glibc 2.35 or later.
- **Windows:** `triad-merge.exe`, which tools call, and `triad-merge-gui.exe`. Both are unsigned, so SmartScreen warns on the first run.

### From source (macOS)

You need an Apple Silicon Mac on macOS 27 or later, the Xcode Command Line Tools and `rustup`. With Xcode 27 or later the app icon also follows dark mode and icon tinting. From the repository root:

```sh
script/macos-app                                                   # builds target/release/triad.app
rm -rf /Applications/triad.app
cp -R target/release/triad.app /Applications/
/Applications/triad.app/Contents/MacOS/triad-merge install --jj    # jj resolve, jj diff --tool triad
/Applications/triad.app/Contents/MacOS/triad-merge install --git   # git mergetool, git difftool
ln -sf /Applications/triad.app/Contents/MacOS/triad-merge ~/.local/bin/triad-merge
```

The link puts `triad-merge` on your `PATH` and follows each new copy of the app. To update, pull and repeat the first three commands. If an old `triad-merge` shadows the link, `which -a triad-merge` finds it.

### From source (Windows)

You need Windows 11 x64, the Visual Studio Build Tools with the C++ workload, `rustup` and PowerShell 7. From the repository root, in PowerShell:

```powershell
script/windows-app.ps1                                # builds target\release\triad-merge.exe and triad-merge-gui.exe
target\release\triad-merge.exe install --jj           # jj resolve, jj diff --tool triad
target\release\triad-merge.exe install --git          # git mergetool, git difftool
```

`script/windows-app.ps1 dist` builds with fat LTO into `target\dist`, as a release does. Both put the commit, and the jj change in a jj repository, in the About window.

### Register with jj and git

`install` registers the binary it runs from in jj's user config or git's global config, and leaves other settings alone; `--config FILE` writes elsewhere. `install --jj --diff-editor` also makes triad the editor `jj split` and `jj squash -i` open. Rerun it after moving the binary.

## Use

[`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) covers every command, jj first, then git, then plain files.

```sh
jj resolve                               # each conflicted file, in turn
jj diff --tool triad                     # the changed files, in a list
jj split --tool triad                    # choose which changes stay in this commit
git mergetool                            # each conflicted file; a resolved save is staged
git difftool -d                          # the changed files, in a list
triad-merge stage                        # git: choose which changes go into the index
triad-merge resolve                      # the same as jj resolve or git mergetool, without the VCS binary
triad-merge diff src/lib.rs              # a file against its parent; edits save to the working copy
triad-merge diff --rev main              # the changed files against main
triad-merge BASE LEFT RIGHT -o OUTPUT    # a merge of three files
triad-merge diff LEFT RIGHT              # two files or two directories
triad-merge                              # the open dialog
```

triad follows the repository: jj's semantics in a jj repository, git's elsewhere. In a jj repository `git mergetool` exits 3; use `jj resolve`.

Exit codes: 0 all conflicts resolved, 1 conflicts left, 2 cancelled, 3 error.

`fixtures/demo` holds merges and directories to try by hand ([`fixtures/demo/README.md`](fixtures/demo/README.md)).

## Code size

About 119,000 lines of Rust in `crates/`, blank lines and comments excluded, as `script/code-size` counts them. Tests make up more than half.

| Part | Lines |
|---|---|
| Product code | 48,000 |
| Tests: `tests/`, `#[cfg(test)]` modules and test-support modules | 68,000 |
| Benchmarks and examples | 2,000 |

The GPUI shell, `merge-app`, holds 21,000 lines of product code; `merge-core` holds 6,500. `vendor/` is left out.

## Documents

| File | Contents |
|---|---|
| [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) | How to use triad, jj then git |
| [`docs/json-schema.md`](docs/json-schema.md) | JSON output and merge commands |
| [`CHANGELOG.md`](CHANGELOG.md) | What changed in each release |
| [`docs/human-testing.md`](docs/human-testing.md) | Testing by hand, step by step: diff, merge and the jj features, with the output to expect |
| [`fixtures/demo/README.md`](fixtures/demo/README.md), [`fixtures/conflict-repo/README.md`](fixtures/conflict-repo/README.md) | Inputs for trying triad by hand |
| [`docs/SPEC.md`](docs/SPEC.md) | Behaviour |
| [`docs/PLAN.md`](docs/PLAN.md) | Status, next steps and open work |
| [`docs/PLAN-diff-editor.md`](docs/PLAN-diff-editor.md) | The open sections of the diff editor, part H |
| [`docs/DESIGN.md`](docs/DESIGN.md) | Design: reasons, decisions, measurements |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | The crates, their main types, and how a run moves through them |
| [`docs/STYLE.md`](docs/STYLE.md) | UI style |
| [`docs/mark-colours.md`](docs/mark-colours.md) | The mark's colours and geometry |
| [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md) | How to build and test triad |
| [`AGENTS.md`](AGENTS.md) | Rules for changes, the commit gate and commands |
| [`docs/test-repos.md`](docs/test-repos.md) | Scripts that build test repositories, and what they check |
| [`docs/scroll-debugging.md`](docs/scroll-debugging.md) | Trackpad scrolling: failure modes and how to reproduce them |
| [`docs/residue.md`](docs/residue.md) | Files triad and its scripts leave behind |
| [`docs/gpui-kit-issues.md`](docs/gpui-kit-issues.md), [`docs/gix-issues.md`](docs/gix-issues.md) | UI toolkit and gix problems, and triad's answers |
| [`docs/jj-upgrade.md`](docs/jj-upgrade.md) | The steps of a jj upgrade |
| [`docs/gpui-kit-upgrade.md`](docs/gpui-kit-upgrade.md) | The steps of a gpui-kit upgrade |
| [`docs/release.md`](docs/release.md) | The steps of a release |
| [`docs/release-checklist.md`](docs/release-checklist.md) | Manual checks before a release |

## Licence

MIT.
