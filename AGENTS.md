# triad — agent notes

triad is a three-way merge and two-way diff tool; the binary is `triad-merge`.

| Document | Holds | Update in the same change when |
|---|---|---|
| `docs/SPEC.md` | Behaviour | A change finds it wrong or incomplete |
| `docs/PLAN.md` | Status (§1), next steps (§2), open work (§3) | A task finishes. §1 states where the project stands, never a change log |
| `docs/DESIGN.md` | Design of what is built: reasons, decisions, measurements | A design, decision or measured figure changes. Replace the text; never append a dated entry |
| `docs/ARCHITECTURE.md` | Crates, main types, how a run moves through them | A crate or a module with its own role is added, or a job moves between crates |
| `docs/USER-GUIDE.md` | Each command, jj first | A command is added or changed |

Cite by part and section: `DESIGN.md` §B5.8 is part B, section 5.8. Docs describe the current design in the present tense: no before-and-after stories; a measurement is a present fact.

Load the `gpui` skill before writing, styling, reviewing or testing any view, window or key binding in `merge-app`. Where it and `docs/STYLE.md` differ, `STYLE.md` wins.

## jj first, git parity

- jj leads design, defaults, examples, docs and fixtures. git gets the same feature wherever git has what it needs, never a lesser one.
- A feature built on what only jj records (conflicts in commits, change IDs, the evolog, the operation log, rewrites that rebase descendants; spec §1.2, §7.5, `DESIGN.md` part I) ships for jj alone. In a git repository its command says it needs jj and exits 3. It lives in `vcs-jj`'s own API, outside `vcs::Repository`.
- `vcs` types follow jj's model: n sides, n − 1 bases, optional labels.
- Shared VCS features pass the conformance suite on jj, internal jj and git repositories; jj-native features pass on jj and internal jj.
- In a jj repository triad merges with jj's semantics only.
- The product reaches jj and git only through jj-lib and gix, never their executables.
- **IMPORTANT:** never read, parse or build paths to files inside `.jj` or `.git` by hand. jj: the workspace loader, `Store` and `MergedTree` to read, a transaction to write. git: `gix::discover` or `gix::open`, then `gix::Repository`. Outside `vcs-jj` and `vcs-git`, go through `vcs::Repository`, `merge_session::backend::Backend` or the jj-native API. A bypass is allowed only where the abstraction cannot do the job; comment why, list it in `docs/ARCHITECTURE.md` §4.4, and when it copies jj's behaviour add a row to `docs/jj-upgrade.md` §5.
- Text about jj calls the working-copy commit `@`, with its change ID where a window lists it. "Working copy" means the files on disk. Text about git, or shared, keeps "working copy".
- "jj repository" means jj's default layout, colocated with git; never write "colocated jj repository". Name a layout only for an internal repository. Fixtures: `Fixture::new` follows `vcs_jj::testing::DEFAULT_STORE`; a test about one layout uses `Fixture::colocated` or `Fixture::internal`. Scripts and docs: `jj git init` with neither `--colocate` nor `--no-colocate`.

## Version control

Run `jj --ignore-working-copy root` on its own before the first VCS command. The checkout is jj on one machine and plain git on another.

- **IMPORTANT:** if it succeeds, use `jj` for every VCS command, `log`, `show`, `status` and `diff` included. Never run `git` on a jj repo, whatever the session's `gitStatus` says.
- **IMPORTANT:** never create, move or delete a bookmark or branch without explicit permission, `main` included. `jj commit` leaves bookmarks alone.
- Conventional commits through jj, one task or sub-task per commit. The scope names the part touched, never `triad`: a crate without `merge-` (`core`, `view`, `app`, `cli`, `session`, `syntax`, `config`), a backend (`vcs`, `vcs-jj`, `vcs-git`), a window or feature (`stack`, `absorb`, `toolbar`), or an area (`style`, `ci`, `release`). Omit the scope when none fits.
- No PII in commits, messages or bookmark names: names, email addresses, usernames, machine paths such as `/Users/<name>/`, hostnames, tokens, credentials. Check the diff before `jj commit`, a finalising `jj describe`, or `git commit`.

## Commit gate

Run `script/pre-commit` from the repo root before `jj commit`, a finalising `jj describe` and `jj squash`; jj has no hooks. In a plain git checkout install it once (`ln -sf ../../script/pre-commit .git/hooks/pre-commit`) and do not run it by hand.

**Limits: 35 s warm, 60 s after an edit under `vendor/`** (`DESIGN.md` §A13.5). A run over its limit is a defect: stop, report each step's time to the owner, fix the cause. Never wait it out or raise a limit. Check the file count under `target/debug/build` first.

The gate reads the changes in `@` (jj) or against `HEAD` (git) and skips when no build file changed (`.rs`, `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.cargo/config.toml`, toolchain and format config, `script/`, `fixtures/`). Otherwise `script/checks --quick` runs `cargo fmt --all --check`, `script/check-workspace`, clippy with `-D warnings`, the `quick` nextest profile on the changed crates and their dependents, and, when their inputs changed, `cargo deny check`, the `vendor/gpui-base` unit tests and the `script/test-*` script tests.

- Zero warnings. On a format failure run `cargo fmt --all` and rerun.
- Only `docs/` or root Markdown changed: no tests. A vendored crate runs the tests of the crates that reach it (`gpui-kit` for `vendor/gpui-base`, `jj-lib` for `vendor/jj-local-util`) and their dependents. Any other path outside `crates/` runs the whole profile.
- The `quick` profile (`.config/nextest.toml`) leaves out tests that build jj repositories (they sit in `jj` modules), scrolling tests and the serial highlighter comparisons. After a change to `vcs-jj`, jj behaviour, scrolling or syntax highlighting, run the full suite before commit: `script/checks`.
- Each crate with integration tests links one binary, `tests/main.rs` (`autotests = false`); a new test file is a module there.
- Windows: the gate and `script/pre-push` run under Git Bash with `jq`, `cargo-deny` and Python 3 on `PATH`. The time limits do not apply.

## Running tests

- `cargo nextest run`, never `cargo test`, except doctests: `cargo test --doc --workspace`.
- Build, then filter: `cargo nextest run --workspace --no-run`, then `cargo nextest run --workspace -E 'package(<crate>) & test(<filter>)'`. A filtered run takes seconds; nextest stops a test after 30 s.
- Never `-p` for a local build, run or test: it resolves other features and rebuilds the grammars. The Linux container keeps its own target directory.
- macOS: a first run that stalls before any test starts is Gatekeeper; see `docs/DEVELOPMENT.md` § Gatekeeper on macOS.
- Unit tests in `#[cfg(test)]` modules beside the code; integration tests in each crate's `tests/`.
- Tests pass on Windows. Absolute paths in tests are absolute there (`C:\home\u`, not `/home/u`). Canonicalise with `dunce::canonicalize`. Build expected paths with `join` per component. Quote and escape paths written into git config. A child process that must not find the real home gets `USERPROFILE` and `APPDATA` beside `HOME`.

## Push

Push only on explicit request. `script/agent-pre-push-hook`, a `PreToolUse` hook in `.claude/settings.json`, runs `script/pre-push` once before `jj git push`, `jj pmain` or `git push` and blocks the push on failure; never run it by hand first. It checks the tip of `@`: push only the bookmark on `@-`, with an empty `@` above it.

`script/pre-push` formats `**/*.rs` outside `vendor/` in the tip with `jj fix`, then runs `script/checks` with the full suite. `--full` formats and checks every mutable revision in `::@`, each through `jj run`. Plain git: checks `HEAD` (`--full`: each commit in `@{upstream}..HEAD`) without formatting; install with `ln -sf ../../script/pre-push .git/hooks/pre-push`.

## Rules

- **No unsafe code.** `unsafe_code = "forbid"`. FFI and platform calls go through a crate with a safe API.
- **Stable toolchain only.** No nightly toolchains, tools or features.
- **No installs without permission:** `cargo install`, `rustup toolchain install`, `rustup target add`, `brew install`, any system or toolchain change.
- **No reports to other projects:** no upstream issues, PRs, comments or posts. Record dependency problems in `docs/gpui-kit-issues.md`, `docs/gix-issues.md` or a similar file.
- **Workspace lints in every crate** (`[lints] workspace = true`). Clippy pedantic, zero warnings. Turn a lint off for the workspace only in the root `Cargo.toml`, with a reason comment. Locally use `#[expect(clippy::…, reason = "…")]`, not `allow`.
- **Tests first.** Write the test, watch it fail, implement, then break the code to confirm the test catches it.
  - Assert what a caller observes: output bytes, errors, state after a command. Never private fields, call order or private layout. For internal policy, assert the invariant a user sees.
  - Expected values from the spec, a hand calculation or the oracle corpora, never from the code's output. Exact values and specific errors.
  - Cover boundaries, invalid input, error paths and state after a failure. A bug fix starts with a test that reproduces it.
  - Mock only external boundaries. No sleeps, no unseeded randomness.
  - No tests of test helpers, fixtures, documentation or code too simple to break.
  - Never delete a test or weaken an assertion to pass. A refactor may delete or rewrite a test that pins internal structure when tests at a stabler surface cover the behaviour; the commit message names each deleted test and its cover.
- **Typed errors.** Fallible functions return `Result`. Each crate defines its errors with `thiserror`; `anyhow` only where a dependency returns it, wrapped in a typed variant at once. Propagate with `?`; add context with `map_err` or a `#[source]` field, keeping the cause.
  - Product code never calls `unwrap`. `expect`, `panic!` and `unreachable!` only for an invariant the code guarantees, each `expect` under `#[expect(clippy::expect_used, reason = "invariant: …")]` with a message naming the invariant. First try to restructure so no check is needed.
  - Tests, `testing.rs` modules, benchmarks and examples may unwrap and panic (`clippy.toml` exempts `#[test]` and `#[cfg(test)]`; other test support uses one `#![expect(…)]` at its root). Tests use `panic!`, not `unreachable!`.
  - Never drop an error silently: handle it, return it, or log it with `tracing` and say why going on is safe.
  - `Option` for absence, never an error or a sentinel.
- **Named constants.** No magic numbers.
- **UI style.** Style a view right when it is first built. Read `docs/STYLE.md`, then the Zed view its § Working from Zed names (Zed is at `~/Documents/dev/other/zed`). Build from `tool_window`, `pick_list`, `menu_button` and `toolbar`; a part a second view needs becomes shared, never copied. Test the layout against STYLE.md (`tool_window::assert_frame` in `crates/merge-app/tests/common/mod.rs`), then run the app and look before calling the view done.
- **Borrow before you copy.** Files are large and held in several copies.
  - Take `&str`, `&[T]`, `&Path`; take ownership only to store or consume. Return borrows, slices or iterators where the data outlives the call.
  - Never `.clone()`, `.to_owned()`, `.to_string()` or `.collect()` to quiet the borrow checker; restructure. A clone of a large value carries a reason comment.
  - Address text by range into one buffer, never `Vec<String>` of lines. Share whole texts with `Arc<str>` or a rope. Keep iterators lazy; `Cow` for usually-borrowed values (`diff::line_key`).
  - Move values not used again; `std::mem::take` or `replace` out of a `&mut`. `with_capacity` when the length is known. Small `Copy` types by value.
- **Dependencies.** Must pass `cargo deny check`. `.cargo/config.toml` sets `registry.global-min-publish-age = "3 days"`.
- **Security audits.** Run `cargo audit` once per session and after any dependency change; fix or report every vulnerability. Before adding or bumping a dependency also check Dependabot: `gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open`. Known, no action: unmaintained crates deep in the GPUI tree; `heapless` 0.8 RUSTSEC-2026-0574 to -0582 (through `faster-hex` under gix, which uses only `heapless::Vec` and `String`); `block 0.1.6`'s future-incompatibility notice (GPUI's macOS backend).

## Commands

| Task | Command |
|---|---|
| Format | `cargo fmt --all` |
| Try a merge by hand | `cargo build --workspace`, then `fixtures/demo/README.md` |
| Disposable jj repositories and their checks (pinned `jj` on `PATH`) | `script/gen-conflict-repo`, `script/gen-jj-repo SCENARIO`, `script/test-jj-repos` (`docs/test-repos.md`) |
| Upgrade jj | `docs/jj-upgrade.md`: `script/upgrade-jj X.Y.Z`, then `script/jj-compare OLD X.Y.Z` |
| Upgrade gpui-kit | `docs/gpui-kit-upgrade.md`: `script/upgrade-gpui-kit X.Y.Z` |
| Compare the jj-lib and gpui-kit pins with crates.io (report only) | `script/check-pins` |
| Benchmarks against spec §9 | `cargo bench -p merge-core --bench merge`, `cargo bench -p merge-syntax --bench boundaries`, `cargo bench -p merge-cli --bench memory`, then `script/check-bench` |
| Costs with no spec target (`DESIGN.md` §D5.5, §C5.5) | `cargo bench -p merge-cli --bench resolve`, `--bench annotate` |
| Measure the running app against spec §9 | `script/measure-app` (`DESIGN.md` §A6.7) |
| Compare with VS Code's merge editor, for README § Performance | `script/compare-vscode [runs]` |
| Lines of Rust, for README § Code size | `script/code-size` |
| Tests of the gate and push scripts (`script/checks` runs each when its scripts change) | `script/test-pre-commit`, `script/test-pre-push`, `script/test-agent-pre-push-hook`, `script/test-tip`, `script/test-vendor-crate` |
| Linux test machine in OrbStack (`DESIGN.md` §E7.1) | `script/linux/run image` once and after each new stable Rust; then `script/linux/run cargo build -p triad-merge`, `script/linux/run cargo nextest run --workspace --profile linux-emulated`, `script/linux/run script/linux/smoke wayland` or `x11` |
| Linux CI locally (OrbStack running) | `act workflow_dispatch -W .github/workflows/<triad\|bench\|audit>.yml [-j <job>] -P ubuntu-latest=catthehacker/ubuntu:act-latest --container-architecture linux/arm64`. `triad.yml` runs only its Linux entry under act. act runs as root, so tests of unreadable or unwritable paths fail there |
| Windows release build, in PowerShell | `script/windows-app.ps1 [release\|dist]` |
| Linux packages into `target/linux/dist` | `script/notices target/linux/THIRD-PARTY-NOTICES.txt`, then `script/linux/run script/package x86_64-unknown-linux-gnu`; ARM64: `TRIAD_LINUX_ARCH=aarch64 script/linux/run image` once, then `TRIAD_LINUX_ARCH=aarch64 script/linux/run script/package aarch64-unknown-linux-gnu` |
| Release, only on the owner's request | `docs/release.md`; the tag must match the workspace version |

## Layout

| Path | Contents |
|---|---|
| `crates/merge-content` | `ByteLimit` (`max-file-size-mib`), `LimitError` and bounded readers, shared by session, config and backends |
| `crates/merge-core` | Engine: text, diff, alignment, resolution, edits, undo, output. `testing` feature: seeded fixture generator |
| `crates/merge-syntax` | Languages, tree-sitter grammars, highlight spans, syntax-aware merge boundaries. No UI |
| `crates/merge-view` | View model. No GPUI |
| `crates/merge-config` | Config file format, settings, key bindings. No repository |
| `crates/merge-session` | Layer under both front ends: session, semantics, repository discovery, conflict loading, line origins, file I/O, recovery journal, exit codes |
| `crates/merge-cli` | CLI library: arguments, headless modes, `inspect`, `install`. No GUI |
| `crates/merge-app` | GPUI shell |
| `crates/triad-merge` | Binaries `triad-merge` and `triad-merge-gui` |
| `crates/vcs`, `vcs-jj`, `vcs-git` | Repository trait and its jj-lib and gix backends |
| `fixtures/core` | Hand-written triples with expected outputs, named for their case |
| `fixtures/syntax` | One sample file per highlighted language |
| `fixtures/oracle` | Generated oracles: jj-lib merges, `git merge-file` triples and their `git diff --no-index` hunks, jj-cli results (`docs/jj-upgrade.md` §4 lists the generators) |
| `fixtures/conflict-repo` | Sources for `script/gen-conflict-repo` |
| `fixtures/demo` | Inputs to try by hand (`fixtures/demo/README.md`) |
| `images` | Mark, logo, app icon, from `script/gen-images.swift`. README and guide screenshots: 64-colour PNGs (`pngquant`), metadata stripped, a thin outline in place of the window shadow |
| `packaging/linux` | Desktop entry of the Linux packages |
| `docs` | The documents README § Documents lists |
| `vendor/gpui-base` | `gpui-base` 0.13.0 with triad's editor patch (`[patch.crates-io]`). Outside the workspace: no workspace lints, `cargo fmt` or `jj fix`. See its `PATCHES.md` |
| `vendor/jj-local-util` | `jj-local-util` 0.48.0 with a test-only `skip-sync` feature (`[patch.crates-io]`). Outside the workspace. Replaced at each jj upgrade. See its `PATCHES.md` |
