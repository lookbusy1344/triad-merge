# triad — agent notes

triad is a three-way merge and two-way diff tool. The binary is `triad-merge`.

| Document | Holds | Update in the same change when |
|---|---|---|
| `docs/SPEC.md` | Behaviour | A change finds it wrong or incomplete |
| `docs/PLAN.md` | Status (§1), next steps (§2), open work (§3) | A task finishes. §1 gives the current state of the project, never a change log |
| `docs/DESIGN.md` | Design of what is built: reasons, decisions, measurements | A design, decision or measured figure changes. Replace the text. Never add a dated entry |
| `docs/ARCHITECTURE.md` | Crates, main types, how a run moves through them | A crate or a module with its own role is added, or a job moves between crates |
| `docs/USER-GUIDE.md` | Each command, jj first | A command is added or changed |
| `docs/embedding.md` | The steps for an application that opens the windows of triad | The API of `triad-embed`, or what a host must do, changes |

Cite by part and section: `DESIGN.md` §B5.8 is part B, section 5.8.

Load the `gpui` skill before you write, style, review or test a view, window or key binding in `merge-app`. Where it and `docs/STYLE.md` are different, `STYLE.md` has priority.

## Writing style

Write all docs, `AGENTS.md` included, commit messages (subject and body) and doc comments (`///`, `//!`) in ASD-STE100 Simplified Technical English. This rule is mandatory. Write for a reader who has not seen the code. Other code comments follow only the content rules. Rewrite non-compliant text that a change touches. Rewrite an old comment only when a change touches it.

- Sentences: at most 20 words in a procedure, 25 in a description. One instruction for each sentence. Active voice.
- No semicolons, no phrasal verbs, no `-ing` verb forms. Technical names such as `binding` are correct.
- Use STE dictionary words. Choose a word by its STE status, not its origin: `operate`, `continue` and `remove` are approved. You can use the technical names and verbs of the domain.
- Keep code, commands and UI text as the product prints them.
- Substitutions: `allow`, `permit` → `let`. `need`, `require` → `must`. `ensure` → `make sure`. `via` → `through`. `in order to` → `to`. `prior to` → `before`. `perform`, `carry out` → `do`. `look at` → `examine`. `set up` → `install`, `prepare`. `find out` → `find`. `turn on`, `turn off` → `start`, `stop`. `however` → `but`. For other words, use the simplest common word with one meaning.

Content rules, for all comments too:

- Describe the current design in the present tense. Do not tell the history of a change ("used to do X, now does Y").
- Say what a thing is, not what it is not. Keep a negation only when it carries meaning, such as a half-open `[start, end)` range.
- Give a measurement as a present fact ("costs 9.7 ms").
- Remove filler (`deliberately`, `intentionally`, `genuinely`, `precisely`, `simply`, `actually`, `carefully`, `entirely`). Remove each adjective or adverb that does not change the meaning.
- Use the real terms of the domain. Remove buzzwords and unexplained shorthand.
- Do not use the names of the code as words of the text. `land`, `cut` and `relay` are names in the code, and a reader does not know them. Say what occurs in plain words, then give the code name in backticks if it helps.
- A commit subject tells what the change does for the user or the developer. Bad: `land the editor's check of the cuts after edits`. Good: `keep the syntax check of the result editor when the user types`.
- Write plain, literal headings. No introductions, no "worth noting", no text about the document itself.

## jj first, git parity

- jj leads the design, defaults, examples, docs and fixtures. git gets the same feature wherever git has the data for it, never a lesser feature.
- Some features use data that only jj records: conflicts in commits, change IDs, the evolog, the operation log, and rewrites that rebase descendants (spec §1.2, §7.5, `DESIGN.md` part I). These features ship for jj only. In a git repository, their command tells that it must have jj, and exits 3. They are in the own API of `vcs-jj`, outside `vcs::Repository`.
- `vcs` types follow the model of jj: n sides, n − 1 bases, optional labels.
- Shared VCS features pass the conformance suite on jj, internal jj and git repositories. jj-native features pass on jj and internal jj.
- In a jj repository, triad merges only with the semantics of jj.
- The product gets to jj and git only through jj-lib and gix, never through their executables.
- **IMPORTANT:** never read, parse or build paths to files in `.jj` or `.git` by hand.
  - jj: use the workspace loader, `Store` and `MergedTree` to read, and a transaction to write.
  - git: use `gix::discover` or `gix::open`, then `gix::Repository`.
  - Outside `vcs-jj` and `vcs-git`, use `vcs::Repository`, `merge_session::backend::Backend` or the jj-native API.
  - A bypass is permitted only where the abstraction cannot do the job. Write a comment that gives the reason. List the bypass in `docs/ARCHITECTURE.md` §4.4. If it copies the behaviour of jj, add a row to `docs/jj-upgrade.md` §5.
- Text about jj calls the working-copy commit `@`, with its change ID where a window lists it. "Working copy" means the files on disk. Text about git, or about both, keeps "working copy".
- "jj repository" means the default layout of jj, colocated with git. Never write "colocated jj repository". Name a layout only for an internal repository.
  - Fixtures: `Fixture::new` follows `vcs_jj::testing::DEFAULT_STORE`. A test about one layout uses `Fixture::colocated` or `Fixture::internal`.
  - Scripts and docs: `jj git init` without `--colocate` and without `--no-colocate`.

## Version control

Run `jj --ignore-working-copy root` on its own before the first VCS command. The checkout is jj on one machine and plain git on another.

- **IMPORTANT:** if it succeeds, use `jj` for all VCS commands, `log`, `show`, `status` and `diff` included. Never run `git` on a jj repo, whatever the `gitStatus` of the session tells.
- **IMPORTANT:** never create, move or delete a bookmark or branch without explicit permission, `main` included. `jj commit` does not change bookmarks.
- Use conventional commits through jj, one task or sub-task for each commit. The scope names the part that the commit touches, never `triad`:
  - a crate without `merge-` (`core`, `view`, `app`, `cli`, `session`, `syntax`, `config`, `embed`)
  - a backend (`vcs`, `vcs-jj`, `vcs-git`)
  - a window or feature (`stack`, `absorb`, `toolbar`)
  - an area (`style`, `ci`, `release`)

  If no scope is correct, omit the scope.
- No PII in commits, messages or bookmark names: names, email addresses, usernames, machine paths such as `/Users/<name>/`, hostnames, tokens, credentials. Check the diff before `jj commit`, a final `jj describe`, or `git commit`.

## Commit gate

Run `script/pre-commit` from the repo root before `jj commit`, a final `jj describe` and `jj squash`. jj has no hooks. In a plain git checkout, install it one time (`ln -sf ../../script/pre-commit .git/hooks/pre-commit`) and do not run it by hand.

**Limits: 35 s warm, 60 s after an edit in `vendor/`** (`DESIGN.md` §A13.5). A run over its limit is a defect. Stop, report the time of each step to the owner, and fix the cause. Never wait for the run to finish, and never increase a limit. First check the file count in `target/debug/build`.

The gate reads the changes in `@` (jj) or against `HEAD` (git). It does nothing when no build file changed (`.rs`, `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.cargo/config.toml`, toolchain and format config, `script/`, `fixtures/`). Otherwise `script/checks --quick` runs:

- `cargo fmt --all --check` and `script/check-workspace`
- clippy with `-D warnings`
- the `quick` nextest profile on the changed crates and their dependents
- when their inputs changed: `cargo deny check`, the `vendor/gpui-base` unit tests and the `script/test-*` script tests

Rules for the gate:

- Zero warnings. If the format check fails, run `cargo fmt --all` and run the gate again.
- If only `docs/` or root Markdown changed, no tests run. A vendored crate runs the tests of the crates that use it (`gpui-kit` for `vendor/gpui-base`, `jj-lib` for `vendor/jj-local-util`) and their dependents. All other paths outside `crates/` run the whole profile.
- The `quick` profile (`.config/nextest.toml`) does not include the tests that build jj repositories (put each in a `jj_repo` module, which the filter drops by name), the scroll tests and the serial highlighter comparisons. After a change to `vcs-jj`, jj behaviour, scroll or syntax highlights, run the full suite before the commit: `script/checks`.
- Each crate with integration tests links one binary, `tests/main.rs` (`autotests = false`). A new test file is a module of it.
- Windows: the gate and `script/pre-push` run under Git Bash with `jq`, `cargo-deny` and Python 3 on `PATH`. The time limits do not apply.

## Test runs

- Use `cargo nextest run`, never `cargo test`. The exception is doctests: `cargo test --doc --workspace`.
- Build, then filter: `cargo nextest run --workspace --no-run`, then `cargo nextest run --workspace -E 'package(<crate>) & test(<filter>)'`. A filtered run takes seconds. nextest stops a test after 30 s.
- Never keep a `TempDir` in a `static`. Rust does not drop a `static`, so each test process leaves its directory on the disk. Use a local variable, or a directory in `CARGO_TARGET_TMPDIR` for files that all tests share.
- Remove test residue regularly, at least before each release and after a session with many test runs. Look in the temporary directory (`getconf DARWIN_USER_TEMP_DIR` on macOS, `/tmp` on Linux) and in `/private/tmp`:
  - `.tmp??????` directories with a test repository or only `triad.<date>.log` files. A test that nextest stops leaves its directory.
  - Demo repositories, copies of the app, logs and measurements that you made by hand. Remove these at the end of the task.
  - The scratch directories of old agent sessions, such as `/private/tmp/claude-<uid>/s/<session>/scratchpad`. Keep the directory of each session that runs.
  - Before you delete, make sure that no test runs, that the directory is more than one hour old, and that its content is from these projects. Other programs use the same names. Ask the owner about all other content.
- Never use `-p` for a local build, run or test. It resolves different features and builds the grammars again. The Linux container keeps its own target directory.
- macOS: if a first run stops before a test starts, the cause is Gatekeeper. See `docs/DEVELOPMENT.md` § Gatekeeper on macOS.
- Put unit tests in `#[cfg(test)]` modules next to the code. Put integration tests in the `tests/` directory of each crate.
- Tests pass on Windows:
  - Absolute paths in tests are absolute on Windows (`C:\home\u`, not `/home/u`).
  - Canonicalise with `dunce::canonicalize`.
  - Build expected paths with `join` for each component.
  - Quote and escape paths written into git config.
  - A child process that must not find the real home gets `USERPROFILE` and `APPDATA` in addition to `HOME`.

## Push

Push only on explicit request. To push `main`, run `jj bookmark set main -r @-`, then `jj git push --bookmark main`. `script/agent-pre-push-hook` is a `PreToolUse` hook in `.claude/settings.json`. It runs `script/pre-push` one time before `jj git push` or `git push`. If the script fails, the hook stops the push. Never run the script by hand first. It checks the tip of `@`, so push only the bookmark on `@-`, with an empty `@` above it.

`script/pre-push` formats `**/*.rs` outside `vendor/` in the tip with `jj fix`. Then it runs `script/checks` with the full suite. As the hook of a push that only deletes bookmarks or tags, it does nothing. `--full` formats and checks each mutable revision in `::@`, each through `jj run`. In plain git, it checks `HEAD` without a format step (`--full`: each commit in `@{upstream}..HEAD`). Install it with `ln -sf ../../script/pre-push .git/hooks/pre-push`.

## Rules

- **No unsafe code.** `unsafe_code = "forbid"`. FFI and platform calls go through a crate with a safe API.
- **Stable toolchain only.** No nightly toolchains, tools or features.
- **No installs without permission:** `cargo install`, `rustup toolchain install`, `rustup target add`, `brew install`, any system or toolchain change.
- **No reports to other projects:** no upstream issues, PRs, comments or posts. Record dependency problems in `docs/gpui-kit-issues.md`, `docs/gix-issues.md` or a similar file.
- **Workspace lints in each crate** (`[lints] workspace = true`). Clippy pedantic, zero warnings. To stop a lint for the workspace, do it only in the root `Cargo.toml`, with a reason comment. Locally, use `#[expect(clippy::…, reason = "…")]`, not `allow`.
- **Tests first.** Write the test and see it fail. Write the code. Then break the code to make sure that the test finds the break.
  - Assert what a caller sees: output bytes, errors, state after a command. Never assert private fields, call sequence or private layout. For an internal policy, assert the invariant that a user sees.
  - Take expected values from the spec, a hand calculation or the oracle corpora, never from the output of the code. Assert exact values and specific errors.
  - Cover boundaries, invalid input, error paths and state after a failure. A bug fix starts with a test that makes the bug occur.
  - Mock only external boundaries. No sleeps, no unseeded randomness.
  - No tests of test helpers, fixtures, documentation, or code that is too simple to break.
  - Never delete a test or weaken an assertion to make a test pass. A refactor can delete or rewrite a test that pins internal structure, if tests at a more stable surface cover the behaviour. The commit message names each deleted test and the tests that cover it.
- **Typed errors.** Fallible functions return `Result`. Each crate defines its errors with `thiserror`. Use `anyhow` only where a dependency returns it, and wrap it in a typed variant immediately. Propagate with `?`. Add context with `map_err` or a `#[source]` field, and keep the cause.
  - Product code never calls `unwrap`. Use `expect`, `panic!` and `unreachable!` only for an invariant that the code guarantees. Put each `expect` under `#[expect(clippy::expect_used, reason = "invariant: …")]`, with a message that names the invariant. First try to restructure the code so that no check is necessary.
  - Tests, `testing.rs` modules, benchmarks and examples can unwrap and panic. `clippy.toml` exempts `#[test]` and `#[cfg(test)]`. Other test support uses one `#![expect(…)]` at its root. Tests use `panic!`, not `unreachable!`.
  - Never drop an error silently. Handle it, return it, or log it with `tracing` and tell why it is safe to continue.
  - Use `Option` for absence, never an error or a sentinel.
- **Errors that the user sees.** `docs/STYLE.md` § Errors gives the place and the look of each message. quickjj has the same rules. For each action that can fail:
  - Show the failure in a window that the user can see. A log alone is not sufficient for work that the user started.
  - Give the full reason, and let the user copy it. Never cut the text of an error without a way to read all of it.
  - Show nothing when the user cancels. A file dialog that fails is a failure, not a cancel.
  - Never lose a failure when a window closes. If a write fails while a close waits, keep the window open and show the error. If the window is gone, give the error to its opener through `Finish`.
  - Never report success for a write that failed.
  - Let the user get to each message and its buttons with the keyboard. Enter on a button with the focus presses that button, never the default action. If a view binds Enter, exclude the key context of its buttons (`button::CONTEXT`).
  - Test the failure, the close during the failure, and Enter on Cancel.
- **Named constants.** No magic numbers.
- **UI style.** Give a view the correct style when you first build it. Read `docs/STYLE.md`, then the Zed view that its § Working from Zed names (Zed is at `~/Documents/dev/other/zed`). Build from `tool_window`, `pick_list`, `menu_button` and `toolbar`. If a second view must have a part, make the part shared, never copied. Test the layout against STYLE.md (`tool_window::assert_frame` in `crates/merge-app/tests/common/mod.rs`). Then run the app and look at the view before you call it done.
- **Borrow before you copy.** Files are large, and triad holds them in many copies.
  - Take `&str`, `&[T]`, `&Path`. Take ownership only to store or consume. Return borrows, slices or iterators where the data lives longer than the call.
  - Never use `.clone()`, `.to_owned()`, `.to_string()` or `.collect()` to stop an error of the borrow checker. Restructure. A clone of a large value has a reason comment.
  - Address text by range into one buffer, never as a `Vec<String>` of lines. Share whole texts with `Arc<str>` or a rope. Keep iterators lazy. Use `Cow` for values that are usually borrowed (`diff::line_key`).
  - Move values that are not used again. Use `std::mem::take` or `replace` to move out of a `&mut`. Use `with_capacity` when the length is known. Pass small `Copy` types by value.
- **Dependencies.** They must pass `cargo deny check`. `.cargo/config.toml` sets `registry.global-min-publish-age = "3 days"`.
- **Security audits.** Run `cargo audit` one time in each session and after each dependency change. Fix or report each vulnerability. Before you add or upgrade a dependency, also check Dependabot: `gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open`. These warnings are known, and you can ignore them:
  - unmaintained crates deep in the GPUI tree
  - `heapless` 0.8 RUSTSEC-2026-0574 to -0582, through `faster-hex` under gix, which uses only `heapless::Vec` and `String`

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
| Check each window at base sizes from 6 to 24 points, before a release and after a change to a size | `script/test-scales` (`docs/STYLE.md` § Scale) |
| Measure the running app against spec §9 | `script/measure-app` (`DESIGN.md` §A6.7) |
| Compare with VS Code's merge editor, for README § Performance | `script/compare-vscode [runs]` |
| Lines of Rust, for README § Code size | `script/code-size` |
| Tests of the gate and push scripts (`script/checks` runs each when its scripts change) | `script/test-pre-commit`, `script/test-pre-push`, `script/test-agent-pre-push-hook`, `script/test-tip`, `script/test-vendor-crate` |
| Linux test machine in OrbStack (`DESIGN.md` §E7.1) | `script/linux/run image` one time, and after each new stable Rust. Then `script/linux/run cargo build -p triad-merge`, `script/linux/run cargo nextest run --workspace --profile linux-emulated`, `script/linux/run script/linux/smoke wayland` or `x11` |
| Linux CI on the local machine (OrbStack must run) | `act workflow_dispatch -W .github/workflows/<triad\|bench\|audit>.yml [-j <job>] -P ubuntu-latest=catthehacker/ubuntu:act-latest --container-architecture linux/arm64`. Under act, `triad.yml` runs only its Linux entry. act runs as root, so tests of paths that cannot be read or written fail there |
| Windows release build, in PowerShell | `script/windows-app.ps1 [release\|dist]` |
| Linux packages into `target/linux/dist` | `script/notices target/linux/THIRD-PARTY-NOTICES.txt`, then `script/linux/run script/package x86_64-unknown-linux-gnu`. ARM64: `TRIAD_LINUX_ARCH=aarch64 script/linux/run image` one time, then `TRIAD_LINUX_ARCH=aarch64 script/linux/run script/package aarch64-unknown-linux-gnu` |
| Release, only when the owner asks | `docs/release.md`. The tag must be the same as the workspace version |

## Layout

| Path | Contents |
|---|---|
| `crates/merge-content` | `ByteLimit` (`max-file-size-mib`), `LimitError`, bounded readers and the digest of a listing token, shared by session, config and backends |
| `crates/merge-core` | Engine: text, diff, alignment, resolution, edits, undo, output. `testing` feature: seeded fixture generator |
| `crates/merge-syntax` | Languages, tree-sitter grammars, highlight spans, syntax-aware merge boundaries. No UI |
| `crates/merge-view` | View model. No GPUI |
| `crates/merge-config` | Config file format, settings, key bindings. No repository |
| `crates/merge-language` | Language of the process, format of Fluent messages, checks of catalogues. No GPUI |
| `crates/merge-session` | Layer under both front ends: session, semantics, repository discovery, conflict loader, line origins, file I/O, recovery journal, exit codes |
| `crates/merge-cli` | CLI library: arguments, headless modes, `inspect`, `install`. No GUI |
| `crates/merge-app` | GPUI shell |
| `crates/triad-merge` | Binaries `triad-merge` and `triad-merge-gui` |
| `crates/triad-embed` | Library that opens the windows in another GPUI application (`docs/embedding.md`) |
| `crates/vcs`, `vcs-jj`, `vcs-git` | Repository trait and its jj-lib and gix backends |
| `fixtures/core` | Hand-written triples with expected outputs, named for their case |
| `fixtures/syntax` | One sample file for each highlighted language |
| `fixtures/oracle` | Generated oracles: jj-lib merges, `git merge-file` triples and their `git diff --no-index` hunks, jj-cli results (`docs/jj-upgrade.md` §4 lists the generators) |
| `fixtures/conflict-repo` | Sources for `script/gen-conflict-repo` |
| `fixtures/demo` | Inputs to try by hand (`fixtures/demo/README.md`) |
| `images` | Mark, logo, app icon, from `script/gen-images.swift`. README and guide screenshots: 64-colour PNGs (`pngquant`; `blame.png`, `split.png` and `absorb.png` have 96, to keep the lime of `@` and the colours of the commits), metadata stripped, a thin outline in place of the window shadow |
| `agent-skill/triad-merge` | The agent skill for jj and git tasks with triad: `SKILL.md` has the rules and the table of commands, and the other files have the steps of each task. Keep it in step with `USER-GUIDE.md` §3, §4 and §6, and with the options and JSON of the commands |
| `packaging/linux` | Desktop entry of the Linux packages |
| `docs` | The documents README § Documents lists |
| `vendor/gpui-base` | `gpui-base` 1.1.0 with the triad editor patch (`[patch.crates-io]`). Outside the workspace: no workspace lints, `cargo fmt` or `jj fix`. See its `PATCHES.md` |
| `vendor/jj-local-util` | `jj-local-util` 0.48.0 with a test-only `skip-sync` feature (`[patch.crates-io]`). Outside the workspace. Replaced at each jj upgrade. See its `PATCHES.md` |
