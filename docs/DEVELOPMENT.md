# Development

`AGENTS.md` holds the rules for changes, the commit gate and the full command list.

## Build and test

```sh
cargo build --workspace                                                # target/debug/triad-merge
cargo nextest run --workspace --no-run                                 # build the tests
cargo nextest run --workspace -E 'package(merge-core) & test(merge3)'  # filtered; never plain `cargo test`
script/pre-commit                                                      # the gate before each commit; under 35 s warm
script/checks                                                          # everything CI runs, with the full suite
script/macos-app dist                                                  # target/dist/triad.app, fat LTO, as a release builds it
script/windows-app.ps1 dist                                            # target\dist\triad-merge*.exe, the same on Windows, in PowerShell
```

`script/macos-app` compiles the app icon with actool from Xcode 27 or later. This actool gives the icon its dark and tinted appearances. With an earlier actool, the `release` build uses only the light icon and `dist` fails. For this reason, `release.yml` builds on the `xcode-27` image of GitHub.

`script/gen-conflict-repo` and `script/gen-jj-repo SCENARIO` build disposable jj repositories for tests of triad by hand. `script/test-jj-repos` checks triad in each of them (`docs/test-repos.md`). `docs/release.md` gives the steps of a release.

## Windows

The gate scripts run under Git Bash, which Git for Windows installs. They must have these tools on `PATH`:

- `jq` (`winget install jqlang.jq`)
- `cargo-deny` (`cargo install --locked cargo-deny`)
- Python 3

The gate has no time limit on Windows. The quick test profile takes about 100 s on Windows and 9 s on macOS (`DESIGN.md` §A13.5).

NTFS has no executable bit, so a new script in `script/` does not have one. Set it with `jj file chmod x PATH`. On macOS and Linux, `script/check-workspace` fails when a script has a `#!` line and is not executable.

## Gatekeeper on macOS

Gatekeeper scans each new binary when it runs for the first time. This scan can stop the first test run after a rebuild before a test starts, with `syspolicyd` at full CPU. To prevent this, do these steps:

1. Add your terminal and IDE in System Settings → Privacy & Security → Developer Tools.
2. Restart them.

If that pane is not there, `spctl developer-mode enable-terminal` shows it.
