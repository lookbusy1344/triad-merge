# triad — agent notes

triad is a three-way merge and two-way diff tool. The binary is `triad-merge`. `docs/SPEC.md` sets the behaviour. `docs/PLAN.md` holds the status, the next steps and the open work. `docs/DESIGN.md` holds the design of what is built: reasons, decisions and current measurements. Cite both by part and section: `DESIGN.md` §B5.8 is part B, section 5.8. `docs/ARCHITECTURE.md` describes each crate, its main types and how a run moves through them.

When a task finishes, update `PLAN.md` §1–§3 in the same change. §1 states where the project stands, never a log of changes: jj holds the history. When a change alters a design, a decision or a measured figure, update `DESIGN.md` in the same change: replace what it says, never append a dated entry. When a change finds the spec wrong or incomplete, update `docs/SPEC.md` in the same change. When a change adds or alters a command, update `docs/USER-GUIDE.md`, which shows users each command, jj first, in the same change. When a change adds a crate, a module with a role of its own, or moves a job between crates, update `docs/ARCHITECTURE.md` in the same change.

Docs describe the current design in the present tense. No before-and-after stories; a measurement is a present fact.

You have skills for Rust development, GPUI and jj version control. Load the `gpui` skill before writing, styling, reviewing or testing any view, window or key binding in `merge-app`; where it and `docs/STYLE.md` differ, `STYLE.md` wins.

## jj first, git parity

triad is built for jj. git comes second, with parity wherever git has the capability.

- jj leads design, defaults, examples, docs and test fixtures. Design each VCS feature for jj, then give git the same feature, never a lesser one, when git has what it needs.
- jj-native features are encouraged. A feature built on what only jj records ships for jj alone: conflicts stored in commits, change IDs, the evolog, the operation log, rewrites that rebase descendants (spec §1.2 and §7.5, `DESIGN.md` part I). In a git repository its command says it needs jj and exits with 3.
- The `vcs` types follow jj's model: n sides, n − 1 bases, optional labels (spec §1.2). git fills the same types. A jj-native feature lives in `vcs-jj`'s own API, outside the `vcs::Repository` trait.
- Every shared VCS feature passes the conformance suite on jj, internal jj and git repositories. A jj-native feature passes its tests on jj and internal jj repositories.
- The product reaches jj and git only through jj-lib and gix, never their executables.
- **IMPORTANT:** use the library's own abstraction for everything a repository holds. Never read, parse or build paths to files inside `.jj` or `.git` by hand: pointer files, refs, config, the index and objects have rules (encoding, canonical paths, linked work trees, secondary workspaces, locks) that a copy gets wrong.
  - jj: the workspace loader finds the repository, `Store` and `MergedTree` read content, a transaction writes. git: `gix::discover` or `gix::open`, then the `gix::Repository`.
  - Outside `vcs-jj` and `vcs-git`, go through `vcs::Repository`, `merge_session::backend::Backend` or the jj-native API, never jj-lib or gix.
  - Bypass an abstraction only when it cannot do the job, such as a read that must not write. Say why in a comment there, and list it in `docs/ARCHITECTURE.md` §4.4. One that copies jj's behaviour also gets a row in `docs/jj-upgrade.md` §5.
- In a jj repository triad merges with jj's semantics only.
- Text about jj, in windows, messages, help and docs, calls the working-copy commit `@`, with its change ID where a window lists it. "Working copy" means the files on disk, as in jj's own `stale` messages. Text about git, or shared by both, keeps "working copy".

**jj means jj's default layout**, colocated with git, in fixtures, scripts, docs and manual checks. Write "jj repository", never "colocated jj repository". Name the layout only for an internal repository, which keeps its git store inside `.jj` and behaves differently. The default is named in one place:

- Fixtures: `Fixture::new` follows `vcs_jj::testing::DEFAULT_STORE`.
- Scripts and docs: `jj git init` with neither `--colocate` nor `--no-colocate`.
- A test about one layout names it: `Fixture::colocated` or `Fixture::internal`. Create an internal repository only on purpose (`Fixture::internal`, `jj git init --no-colocate`).

## Version control

Before the first VCS command, run `jj --ignore-working-copy root` on its own. The checkout is jj on one machine and plain git on another.

- **IMPORTANT:** if it succeeds, use `jj` for every VCS command, `log`, `show`, `status` and `diff` included. Never run `git` on a jj repo. The session's `gitStatus` snapshot is no reason to use git.
- **IMPORTANT:** never create, move or delete a bookmark or branch without explicit permission, `main` included. `jj commit` leaves bookmarks where they are; leave them there.
- Commits are conventional commits, made through jj. The scope names the part of triad the change touches, never `triad` itself: a crate without its `merge-` prefix (`core`, `view`, `app`, `cli`, `session`, `syntax`, `config`), a VCS backend (`vcs`, `vcs-jj`, `vcs-git`), a window or feature (`stack`, `absorb`, `toolbar`), or an area (`style`, `ci`, `release`). Examples: `feat(core): add text decoding`, `fix(style): …`. Leave the scope out when no one part fits. One task or sub-task per commit.
- No PII in commits, messages or bookmark names: real names, email addresses, usernames, machine paths such as `/Users/<name>/`, hostnames, tokens, credentials. Check the diff before `jj commit`, `jj describe` (finalising) and `git commit`.

## Commit gate

jj has no commit hooks: run the gate by hand before `jj commit`, `jj describe` (finalising) and `jj squash`. In a plain git checkout, install it once as the `pre-commit` hook (`ln -sf ../../script/pre-commit .git/hooks/pre-commit`); `git commit` then runs it, so do not run it by hand first.

```sh
script/pre-commit              # from the repo root
```

**Limits: 35 s on a warm build, 60 s after an edit under `vendor/`.** `DESIGN.md` §A13.5 holds the measured times. A run over its limit is a defect, not a slow run. Stop, report each step's time to the owner, and fix the cause before going on. Never wait it out or raise a limit. Check the object count under `target/debug/build` first: a huge file count there slows every rustc run.

The gate reads the changes in `@` (jj) or against `HEAD` (git). It skips the checks when no build file changed: `.rs`, `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.cargo/config.toml`, toolchain and format config, `script/`, `fixtures/`. Otherwise it runs `script/checks --quick` on the changed paths:

```sh
cargo fmt --all --check
script/check-workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --profile quick -E '<changed crates and their dependents>'
cargo deny check                  # when a manifest, Cargo.lock or deny.toml changed
<vendor/gpui-base unit tests>     # when vendor/gpui-base changed
<script tests>                    # script/test-*, each when the scripts it covers change
```

- Every step passes with zero warnings. On a format failure, run `cargo fmt --all` and rerun.
- A change to `docs/` or to a Markdown file at the root runs no tests. A change to a vendored crate runs the tests of the crates that depend on the crate it reaches the workspace through, and their dependents: `gpui-kit` for `vendor/gpui-base`, `jj-lib` for `vendor/jj-local-util`. Any other path outside `crates/` runs the whole profile.
- The `quick` profile (`.config/nextest.toml`) leaves out the tests that build jj repositories, the scrolling tests and the serial tests that compare against the editor's highlighter; git conformance stays in. A test that builds a jj repository sits in a `jj` module, and the profile names that module. A change to `vcs-jj`, to jj behaviour, to scrolling or to syntax highlighting runs the full suite before commit: `script/checks`.
- Each crate links one integration-test binary, `tests/main.rs` (`autotests = false`); `script/check-workspace` enforces it. A new test file is a module there.
- On Windows the gate and `script/pre-push` run under Git Bash, with `jq`, `cargo-deny` and Python 3 on `PATH`. The limits above do not apply there; nextest's per-test cap still names a hung test (`DESIGN.md` §A13.5).

## Running tests

- Run tests with `cargo nextest run`, never `cargo test`. The exception is doctests, which nextest cannot run: `cargo test --doc --workspace`. `script/checks` and CI run them.
- Build and test separately: `cargo nextest run --workspace --no-run`, then targeted tests while iterating: `cargo nextest run --workspace -E 'package(<crate>) & test(<filter>)'`. A filtered run takes seconds once built. nextest stops a test after 30 s.
- Never `-p` for a local dev build, run or test run; the Linux container keeps its own target directory. It resolves a narrower feature set than the workspace, rebuilds the tree-sitter grammars, and the next gate rebuilds them again, past 30 s.
- On macOS, a first run after a relink that stalls before any test starts is Gatekeeper scanning the new binaries. `docs/DEVELOPMENT.md` § Gatekeeper on macOS gives the fix.
- Unit tests sit next to the code in `#[cfg(test)]` modules; integration tests in each crate's `tests/`.
- Tests pass on Windows too. A path a test treats as absolute is absolute there: `/home/u` is not, `C:\home\u` is. Canonicalise with `dunce::canonicalize`, as the product does; `std::fs::canonicalize` gives `\\?\` paths on Windows. Build an expected path from `join` per component; its display must match the product's. Quote and escape a path written into a git config file. A child process that must not find the real home gets `USERPROFILE` and `APPDATA` beside `HOME`.

## Push

Push only on explicit request. Before `jj git push` or moving a shared bookmark, run `script/pre-push`. It does nothing when there is no unpushed revision. In Claude Code the hook below runs it on the push: never run it by hand first.

- Default: formats `**/*.rs` outside `vendor/` in the tip (head of the non-empty mutable revisions; a merge counts as non-empty) with `jj fix`, then runs `script/checks` on it with the full suite.
- `--full`: formats every mutable revision in `::@` and checks each in its own checkout through `jj run`.
- Plain git: checks `HEAD` (`--full`: each commit in `@{upstream}..HEAD`), without formatting. Install once: `ln -sf ../../script/pre-push .git/hooks/pre-push`.

`script/agent-pre-push-hook`, a `PreToolUse` hook in `.claude/settings.json`, runs the tip check once before a command that pushes (`jj git push`, `jj pmain`, `git push`) and blocks the push on failure. When git's `pre-push` hook is `script/pre-push`, it leaves `git push` to git. It checks the tip of `@`, not the pushed bookmark: push only the bookmark on `@-`, with an empty `@` above it.

## Rules

- **No unsafe code.** The workspace sets `unsafe_code = "forbid"`, which `#[allow]` cannot override. FFI or a platform call goes through a third-party crate with a safe API (spec §2.3).
- **Stable toolchain only.** `rust-toolchain.toml` names the stable channel. No nightly toolchains, tools or features.
- **No tool installs without permission.** Ask before `cargo install`, `rustup toolchain install`, `rustup target add`, `brew install` or any other system or toolchain change.
- **No reports to other projects.** No issues, pull requests, comments or posts upstream. Record dependency problems in `docs/gpui-kit-issues.md` or a similar file under `docs/`.
- **Workspace lints in every crate.** Each `Cargo.toml` sets `[lints] workspace = true`; `script/check-workspace` enforces it.
- **Clippy pedantic, zero warnings.** A lint is turned off for the workspace only in the root `Cargo.toml`, with a comment giving the reason. A local `#[expect(clippy::…)]` carries `reason = "…"`; prefer `expect` to `allow`.
- **Tests first.** Write the tests, watch them fail, implement, then break the code to confirm the tests catch it.
  - Assert what a caller observes: output bytes, errors, state after a command. Never internal fields, call order or the layout of a private type.
  - A test of internal policy, such as the order chunks parse in, asserts the invariant a user sees: every requested chunk lands, and the chunk on screen lands first. Never the full sequence.
  - Expected values come from the spec, a hand calculation or the oracle corpora, never from the code's output.
  - Assert exact values and specific errors.
  - Cover boundaries, invalid input, error paths and state after a failure.
  - A bug fix starts with a test that reproduces it.
  - Mock only external boundaries. No sleeps, no unseeded randomness.
  - Every test guards behaviour someone relies on: the product's, or that of the scripts that gate commits and pushes. No tests of test helpers or fixtures, of documentation, or of code too simple to break, such as a getter, a constructor or a derive.
  - Never delete a test or weaken an assertion to get a run passing. One exception: a refactor may delete or rewrite a test that pins internal structure, when tests at a stabler surface still cover the behaviour. The commit message names each deleted test and the tests that cover its behaviour.
- **Typed errors.** A function that can fail returns `Result<T, E>`.
  - Each crate defines its error enums with `thiserror`. Use `anyhow` only where a dependency returns `anyhow::Error`, such as GPUI's `open_window`, and wrap it in a typed variant there.
  - Propagate with `?`. Add context with `map_err` or a `#[source]` field, and keep the cause.
  - Product code never calls `unwrap`, and calls `expect`, `panic!` or `unreachable!` only for an invariant the code guarantees. Clippy warns on all four (`unwrap_used`, `expect_used`, `panic`, `unreachable`). Each `expect` carries a local `#[expect(clippy::expect_used, reason = "invariant: …")]` saying why the invariant holds, and its message says what the invariant is. First try to restructure so the invariant needs no check: a slice pattern, `cast_signed`, `strict_add_signed`, a narrower type.
  - Tests, test-support modules (`testing.rs`), benchmarks and examples may unwrap, expect and panic. `clippy.toml` exempts `#[test]` functions and `#[cfg(test)]` modules. Other test support exempts itself with one `#![expect(…)]` at its root. Clippy has no test exemption for `unreachable`: tests use `panic!`.
  - Never drop an error silently. Handle it, return it, or log it with `tracing` and say why going on is safe.
  - `Option` for a value that may be absent, never an error or a sentinel.
- **Named constants.** No magic numbers.
- **UI style.** Style a view right when it is first built; a later restyle costs more than reading first. The `gpui` skill holds the general rules; `docs/STYLE.md` holds triad's figures and wins where they differ. Zed, the reference, is checked out at `~/Documents/dev/other/zed`.
  - Before writing a view, read `docs/STYLE.md`, then the Zed view its § Working from Zed names for that kind of view.
  - Build from the shared parts: `tool_window` and `pick_list` for a window that lists things, `menu_button` for a menu, `toolbar` for the toolbar. Make a new shared part when a second view needs the same thing, never a copy.
  - Test the layout against STYLE.md's figures (`tool_window::assert_frame` in `crates/merge-app/tests/common/mod.rs`), then run the app and look at it before calling the view done.
- **Borrow before you copy.** triad holds whole files, often several copies of a large one.
  - Parameters take `&str`, `&[T]` and `&Path`. Take ownership only to store or consume the value.
  - Return borrows, slices or iterators when the data outlives the call; an owned value only when the function builds it.
  - Never `.clone()`, `.to_owned()`, `.to_string()` or `.collect()` to quiet the borrow checker. Restructure. A clone of a large value carries a comment giving the reason.
  - Address text by range into one buffer, never a `Vec<String>` of lines. Share whole texts with `Arc<str>` or a rope.
  - Keep iterators lazy. Use `Cow` for values usually borrowed and sometimes changed (`diff::line_key`).
  - Move values not used again; `std::mem::take` or `std::mem::replace` out of a `&mut`.
  - `with_capacity` when the length is known. Small `Copy` types go by value.
- **Licences.** Dependencies pass `cargo deny check`.
- **Publish age.** `.cargo/config.toml` sets `registry.global-min-publish-age = "3 days"`: `cargo update`, `cargo add` and `cargo generate-lockfile` take only versions published at least three days ago. Cargo.lock keeps what it already holds.
- **Security audits.** Run `cargo audit` once per working session and after any dependency change. Fix or report every vulnerability. Before adding or bumping a dependency, also check Dependabot (`gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open`): RustSec, which `cargo audit` and `cargo deny` read, lags GitHub advisories. Known, no action: unmaintained-crate warnings deep in the GPUI tree, the `heapless` 0.8 unsoundness advisories RUSTSEC-2026-0574 to -0582 (through `faster-hex` under gix, which uses only `heapless::Vec` and `String`; the advisories name other types), and `block 0.1.6`'s future-incompatibility notice (GPUI's macOS backend, through `cocoa` and `metal`) until a `gpui-kit` release drops it.

## Commands

| Task | Command |
|---|---|
| Format | `cargo fmt --all` |
| Try a merge by hand | `cargo build --workspace`, then the inputs in `fixtures/demo/README.md` |
| Disposable jj repositories, and the check of triad's jj commands in them; needs the pinned `jj` on `PATH` | `script/gen-conflict-repo`, `script/gen-jj-repo SCENARIO`, `script/test-jj-repos` (`docs/test-repos.md`) |
| Upgrade jj: pins, oracles, the jj behaviour triad copies, docs and checks | `docs/jj-upgrade.md`: `script/upgrade-jj X.Y.Z`, then `script/jj-compare OLD X.Y.Z` |
| Compare the jj-lib and gpui-kit pins with crates.io; reports only. Release step 2 stops on a lagging pin until the owner answers yes or no | `script/check-pins` |
| Upgrade gpui-kit: pin, vendored gpui-base, tree-sitter pins, docs and checks | `docs/gpui-kit-upgrade.md`: `script/upgrade-gpui-kit X.Y.Z` |
| Benchmarks against spec §9 | `cargo bench -p merge-core --bench merge`, `cargo bench -p merge-syntax --bench boundaries`, `cargo bench -p merge-cli --bench memory`, then `script/check-bench` |
| Lines of Rust, product code and tests apart, for README § Code size | `script/code-size` |
| Costs spec §9 sets no target for: `resolve`'s repository steps on 10k and 100k files (`DESIGN.md` §D5.5), `annotate` against history length (§C5.5) | `cargo bench -p merge-cli --bench resolve`, `--bench annotate` |
| Measure the running app against spec §9 (`DESIGN.md` §A6.7) | `script/measure-app` (`docs/release-checklist.md`) |
| Compare open time and memory with VS Code's merge editor, for README § Performance (`DESIGN.md` §A6.7) | `script/compare-vscode [runs]` |
| Tests of the gate and push scripts: `pre-commit` hands `checks` the right paths and test filter, Windows paths included; `pre-push` removes its clone on every exit; the agent hook runs once per push; `build-id`, `windows-app.ps1` and `pre-push` name the right tip, merges included; `vendor-crate --write-patch` replaces `triad.patch` whole or leaves it. `script/checks` runs each when its scripts change | `script/test-pre-commit`, `script/test-pre-push`, `script/test-agent-pre-push-hook`, `script/test-tip`, `script/test-vendor-crate` |
| Linux test machine in OrbStack (`DESIGN.md` §E7.1) | `script/linux/run image` once and after each new stable Rust; then `script/linux/run cargo build -p triad-merge`, `script/linux/run cargo nextest run --workspace --profile linux-emulated`, `script/linux/run script/linux/smoke wayland` or `x11` |
| Linux CI locally (needs OrbStack running) | `act workflow_dispatch -W .github/workflows/<triad\|bench\|audit>.yml [-j <job>] -P ubuntu-latest=catthehacker/ubuntu:act-latest --container-architecture linux/arm64`; `triad.yml` runs only its Linux matrix entry under act. act runs as root, so the tests of unreadable or unwritable paths fail there; GitHub's runners do not run as root |
| Windows release build with the About window's build line, in PowerShell | `script/windows-app.ps1 [release\|dist]` |
| Linux packages into `target/linux/dist` | `script/notices target/linux/THIRD-PARTY-NOTICES.txt` (needs cargo-about), then `script/linux/run script/package x86_64-unknown-linux-gnu`; for ARM64, `TRIAD_LINUX_ARCH=aarch64 script/linux/run image` once, then `TRIAD_LINUX_ARCH=aarch64 script/linux/run script/package aarch64-unknown-linux-gnu` |
| Release, only on the owner's request | `docs/release.md`. The tag must match the workspace version |

## Layout

| Path | Contents |
|---|---|
| `crates/merge-content` | `ByteLimit`, the most bytes triad reads from one file, pipe or blob (`max-file-size-mib`), its `LimitError` and the bounded readers, shared by the session, config and VCS backends. |
| `crates/merge-core` | Engine: text, diff, alignment, resolution, edits, undo, output. `testing` feature: seeded fixture generator. |
| `crates/merge-syntax` | Languages, tree-sitter grammars, highlight spans, syntax-aware merge boundaries. No UI. |
| `crates/merge-view` | View model. No GPUI. |
| `crates/merge-config` | The config file's format, settings, key bindings and the names of their values. No repository. |
| `crates/merge-session` | The layer under both front ends: the merge session, semantics, repository discovery, conflict loading, line origins, file reads and writes, the recovery journal, exit codes. |
| `crates/merge-cli` | CLI library: arguments, headless modes, `inspect`, `install`. No GUI. |
| `crates/merge-app` | GPUI shell. |
| `crates/triad-merge` | Binaries `triad-merge` and `triad-merge-gui`. |
| `crates/vcs`, `vcs-jj`, `vcs-git` | Repository trait and its jj-lib and gix backends. |
| `fixtures/core` | Hand-written triples with expected outputs, named for the case they cover. |
| `fixtures/syntax` | One sample file per highlighted language, for the highlighting tests. |
| `fixtures/oracle` | Generated oracles: jj-lib merges (`script/gen-jj-oracle`), `git merge-file` triples (`script/gen-oracle`) and their `git diff --no-index` hunks (`script/gen-patch-oracle`), and jj-cli results for revset aliases, absorb, `resolve -r`, renames and interdiff (`script/gen-jj-cli-oracle`). `docs/jj-upgrade.md` §4 lists the jj files. |
| `fixtures/conflict-repo` | Sources of a disposable jj repository with two conflicted Rust files, for `script/gen-conflict-repo`. |
| `fixtures/demo` | Inputs to try by hand: a 980-line Rust merge with 20 conflicts, one of unusual characters, one of moved and duplicated blocks, two directories for the directory diff, and a small Python project as a stack for `absorb` (`fixtures/demo/README.md`). |
| `images` | Mark, logo and app icon as SVG, PNG, ICNS, ICO and an Icon Composer file (`triad.icon`, the macOS icon in light and dark), from `script/gen-images.swift`. Screenshots for the README and the user guide: PNGs of 64 colours (`pngquant`), metadata stripped, with a thin outline in place of the window's shadow, which costs more bytes than the window. |
| `packaging/linux` | Desktop entry of the Linux packages. |
| `docs` | The documents README § Documents lists. |
| `vendor/gpui-base` | `gpui-base` 0.13.0 with triad's editor patch, through `[patch.crates-io]`. Outside the workspace: no workspace lints, `cargo fmt` or `jj fix`. See its `PATCHES.md`. |
| `vendor/jj-local-util` | `jj-local-util` 0.48.0 with a test-only `skip-sync` feature, which leaves out jj's flush to disk, through `[patch.crates-io]`. Outside the workspace, as `vendor/gpui-base`. Each jj upgrade replaces it. See its `PATCHES.md`. |
