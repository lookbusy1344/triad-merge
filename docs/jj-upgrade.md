# Upgrading jj

The steps to take triad to a new jj release. triad links jj-lib and jj-core, pinned exactly, and copies parts of jj-cli's behaviour. A new release can change both. In a jj repository triad merges with jj's semantics only (spec §1.2), so triad follows each change in jj's behaviour, and the docs say what changed.

The upgrade is one task in two or more commits. The first holds the version bump, the API fixes, the regenerated oracles and the docs, so the full suite passes on it. Each change of triad's behaviour that the new release calls for goes in a commit of its own after it, with its test.

## Quick path

```sh
script/upgrade-jj X.Y.Z                    # step 2: pins, vendored jj-local-util, Cargo.lock
cargo build --workspace --all-targets      # step 3: fix each break
script/gen-jj-cli-oracle                   # step 4: takes 7 min; run it in the background
script/gen-jj-oracle                       # step 4: 25 s
script/jj-compare OLD X.Y.Z                # step 5: what changed in the jj files triad follows
cargo nextest run --workspace              # step 7
script/test-jj-repos                       # step 8
```

Read step 5 while the jj-cli oracle runs. The upgrade from 0.47.1 to 0.48.0 took these steps, with one behaviour change after the bump.

## 1. Before you start

- **The release must be three days old.** `.cargo/config.toml` sets `registry.global-min-publish-age = "3 days"`, and Cargo refuses a younger version. When the owner waives the wait for this upgrade, prefix the commands that resolve versions with `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE="0 days"`: `script/upgrade-jj` and any `cargo update`. Never use `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow`, which Cargo suggests: it re-resolves unrelated crates to other versions. Builds and tests read `Cargo.lock` and need no override.
- **The gate must pass on the current lockfile.** `script/pre-commit` runs `cargo deny check` when `Cargo.lock` changes, so a yanked crate or a new advisory anywhere in the tree blocks the upgrade commit. Run `cargo deny check advisories` first and settle each failure with the owner.
- **The pinned jj CLI.** `script/gen-jj-cli-oracle` needs the jj binary of the same release on `PATH`, and git. `jj --version` shows it. Installing it is a tool install: ask the owner first. jj's GitHub release binaries and `cargo install jj-cli --version X.Y.Z --locked` both give an exact release.
- **Read jj's changelog** for every release between the pinned one and the new one. `script/jj-compare` writes the new release's entries to `target/jj-src/CHANGELOG-vX.Y.Z.md`. Note each entry that touches what triad uses: file merges and `merge.*` settings, conflict markers and their parsing, revsets and the default `revset-aliases`, `absorb`, `resolve`, `interdiff`, merge and diff tools, the config files, their layering and `--when` scopes, snapshots and `snapshot.*`, git `HEAD` and ref import and export, the operation log, divergent changes, colocated git. Step 5 checks each.

## 2. Bump the pins

```sh
script/upgrade-jj X.Y.Z
```

It reads the release's workspace `Cargo.toml` from GitHub and:

- stops when the release's `rust-version` is newer than the toolchain; raising the toolchain needs the owner;
- replaces `vendor/jj-local-util` through `script/vendor-crate jj-local-util`: it fetches the crate, checks its checksum against the crates.io index, applies `vendor/jj-local-util/triad.patch` and sets the version and upstream commit in `PATCHES.md`;
- sets the exact pins in the root `Cargo.toml`: `jj-lib`, `jj-core` and `jj-local-util` to the release, `gix` to the version jj names, so the build holds one gix (`DESIGN.md` §A3);
- runs `cargo update` on the four crates;
- names each crate the build now holds twice. A second copy of a crate whose types cross jj-lib's API breaks the build: move triad's own requirement in the root `Cargo.toml` to jj's. jj 0.48 moved to jiff 1, whose `ZonedDateTime` jj-lib's revset context takes.

When the patch no longer applies, `script/vendor-crate jj-local-util` keeps the vendored copy as it was and merges triad's changes into the release three ways, against the release `PATCHES.md` names, with `git merge-file`, which reads three files and no repository. It prints its work directory, the release as published and the merged copy, and each file with conflict markers. Resolve each conflict in the merged copy, then run the two commands it prints: `--write-patch` writes `triad.patch` from the two trees, or leaves it as it was when they do not differ or cannot be read, and a second run vendors the release with it. jj 0.48 rewrote `persist_temp_file`, and one of the four hunks needed this. Then run `script/upgrade-jj` again. It vendors before it moves the pins, so a failed download or patch leaves `Cargo.toml` as it was. When an earlier run stopped after moving the pins, it warns that it cannot read the current build and lists every crate held twice in place of the new ones. Then run `cargo deny check` and `cargo audit`, and check Dependabot (`gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open`), as for any dependency change.

## 3. Build and fix the API

```sh
cargo build --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

jj-lib's API changes with most releases. Fix each break in the crate that calls jj-lib: `vcs-jj`, and `merge-core` for jj-core. The new release's source is in `~/.cargo/registry/src/*/jj-*-X.Y.Z` after the update, and jj-cli's use of an API in `target/jj-src/vX.Y.Z/cli` after `script/jj-compare`. Keep `unsafe_code` forbidden and add no `#[allow]` to get past a break.

The kinds of break 0.48 brought, and their fixes:

| Break | Fix |
|---|---|
| A method became `async`, such as `MutableRepo::rewrite_commit` | `.block_on()` where the future is made, as triad calls jj-lib's other async APIs |
| A type moved module or crate, such as `WorkingCopyFreshness` to `jj_lib::workspace` | `rg 'pub (enum\|struct\|fn) NAME' ~/.cargo/registry/src/*/jj-*-X.Y.Z` |
| A method was renamed, such as `to_file_merge` to `to_file_id_merge` | Read the new doc comment: a rename often carries a change of meaning, here that terms which cancel out are ignored |
| A struct gained a field, such as `ConfigResolutionContext::commit_backend_name` | Find the changelog entry behind it. A new field is usually a new feature (`--when.commit-backends`): copy how jj-cli fills it, with a test of the feature |

## 4. Regenerate the oracles

Both generators write under `fixtures/oracle/`. A changed corpus is a change in jj's behaviour. Read the diff, find the changelog entry or commit behind it, and make triad follow it.

| Corpus | Command | Needs | Caught when stale |
|---|---|---|---|
| `jj-corpus.jsonl`: jj-core's file merges under each `same_change` × `hunk_level` (`DESIGN.md` §B5.2) | `script/gen-jj-oracle`, 25 s | nothing | Yes. Its first line names the jj-core release; `merge-core`'s `jj_oracle` tests compare it with `Cargo.lock`. |
| `jj-cli-aliases.json`, `jj-cli-absorb.json`, `jj-cli-resolve.json`, `jj-cli-renames.json`, `jj-cli-interdiff.json`: jj's default revset aliases, `jj absorb`, `jj resolve -r`, the renames and copies `jj diff` names, and `jj interdiff --git` (`DESIGN.md` §I5) | `script/gen-jj-cli-oracle`, 7 min on the macOS reference machine | the release's `jj` and git on `PATH` | Yes. `vcs-jj`'s `oracle` and `interdiff_oracle` tests and `merge-session`'s `rename_oracle` test compare each file's version with `Cargo.lock`. |

Each file's first line changes with the version. Beyond that, a change only in the change and commit IDs inside conflict labels follows a change in how jj writes commits; the tests rebuild the same history through jj-lib and compare. Then run the oracle tests:

```sh
cargo nextest run --workspace --no-run
cargo nextest run --workspace -E '(package(merge-core) & test(jj_oracle)) | (package(vcs-jj) & test(/^(oracle|interdiff_oracle)::/)) | (package(merge-session) & test(rename_oracle))'
```

A failure in the aliases test means jj's default `revset-aliases` changed: copy jj's set into `vcs_jj::native::DEFAULT_ALIASES`. A failure in the absorb, resolve or interdiff tests means triad departs from jj: fix triad, never the corpus. The departures triad keeps on purpose are listed in `DESIGN.md` §I5 and applied by the tests.

## 5. Check the jj behaviour triad copies

No oracle covers these. `script/jj-compare OLD NEW` fetches jj's source at both tags into `target/jj-src/` and prints, for each file below, the number of changed lines, `same`, `new` or `gone`. Read each changed file against triad's copy and change triad where jj changed: `diff -u target/jj-src/vOLD/FILE target/jj-src/vNEW/FILE`.

Audit the jj-cli defaults triad relies on as part of this check: config layers, snapshot options, revset aliases, immutability and git import/export settings. Add a regression test for each changed default that affects triad's behaviour. The version-pinned oracles cover the defaults listed in `DESIGN.md` §I5.

| triad | jj | What to compare |
|---|---|---|
| `vcs-jj/src/config.rs` | `cli/src/config.rs`, `cli/src/config/*.toml` | Config layers and their order, the user and system paths, `JJ_CONFIG`, the `JJ_*` overrides, `--when` scopes and the context they match, the snapshot defaults. The path of git's `info/exclude`, which jj 0.48 takes from a linked work tree's own git directory. |
| `vcs-jj/src/config.rs` (`secure_paths`, `read_id`) | `config/src/secure_config.rs` | The config ID's length and file names, the `repos` and `workspaces` directories, the legacy paths. A source comment plans for 0.49 to warn about a legacy config file and no longer migrate it. Once `SecureConfig` can find a file without writing, use it and delete the copy. |
| `vcs-jj/src/lib.rs` (`read_blob`) | `git-backend/src/git_backend.rs` (`read_file`) | Whether jj still holds the whole blob before it returns a reader. Once it gives an object's size or a bounded read, use `Store::read_file` for git stores too. Keep the test that the header's size refuses a file before it is read. |
| `Cargo.toml` comments on `etcetera` and `whoami` | `cli/src/config.rs`, `cli/Cargo.toml` | The crates jj-cli uses to find the home and config directories, and the host and user names. |
| `vcs-jj/src/testing.rs` (`ToolOutcome`), `merge-session/src/semantics.rs`, `merge-session/src/origin.rs` | `cli/src/merge_tools/external.rs` | How `jj resolve` reads a merge tool's exit code and output, `$name` interpolation, the diff tool's temporary directory layout. |
| `merge-session/src/edit_tree.rs` (`JJ_PANE_NOTES`, `JJ_RIGHT_NOTE`, `JJ_OUTPUT_NOTE`, `JJ_TWO_PANE_NOTES`, `holds_note`, `Tree::instructions`) | `cli/src/merge_tools/diff_working_copies.rs` and the instructions in `cli/src/commands/absorb.rs`, `commit.rs`, `diffedit.rs`, `restore.rs`, `split.rs` and `squash.rs` | With separate RIGHT and OUTPUT trees, each note starts with its pane's introduction. With a shared tree the note starts with the command's introduction. jj leaves an added file of the same name alone. |
| `vcs-jj/src/tool_config.rs`, `merge-cli`'s `install` | `cli/src/config/merge_tools.toml`, jj's config docs | The `merge-tools.*` keys and their values. |
| `vcs-jj/src/lib.rs` (`snapshot`, `import_git_head`, `import_export_git_refs`, the git lock) | `cli/src/cli_util.rs` (`WorkspaceOperationRunner`: `snapshot_working_copy`, `import_git_head`, `import_export_git_refs`), `frontend/src/workspace_env.rs` (`lock_git_import_export`) | The snapshot, the import of git's `HEAD` and refs, the export of `HEAD` and refs, the rebase of descendants, the import and export lock. |
| `vcs-jj/src/native.rs` (`JjRepository::rewrite`) | `cli/src/cli_util.rs` (`WorkspaceOperationRunner::finish_transaction_locked`) | Snapshot, rebase of descendants, git `HEAD` and ref export, working-copy checkout, abandon of an emptied working copy. The resolve and absorb oracles cover the result. Read it anyway for steps they do not reach. |
| `vcs-jj/src/native.rs` (`JjRepository::update_stale_working_copy`) | `cli/src/cli_util.rs` (`recover_stale_working_copy_impl`), `lib/src/workspace.rs` (`WorkingCopyFreshness`) | The stale check, the check that the stale commit is the recorded tree, the reset of git's `HEAD`, the checkout and the operation the working copy finishes at. |
| `vcs-jj/src/prefix.rs`, `native.rs` (`SCOPE_SETTINGS`, `DEFAULT_SCOPE`) | `frontend/src/workspace_env.rs` (`new_id_prefix_context`, `load_short_prefixes_expression`), `cli/src/config/revsets.toml` (`log`) | The settings that name the commits an ID prefix is looked up among first, their order and default, and that `immutable_heads()` ignores them. `script/test-jj-repos prefixes` covers the default. |
| `vcs-jj/src/absorb.rs` | `lib/src/absorb.rs`, `lib/src/annotate.rs`, `cli/src/commands/absorb.rs` | The hunk split and the annotation rule (`DESIGN.md` §I4). |
| `vcs-jj/src/undo.rs` | `cli/src/commands/undo.rs`, `cli/src/commands/operation/mod.rs` (`view_with_desired_portions_restored`) | The operation's name, which parts of the view an undo restores, and the operation restored when the parent is itself an undo. |
| `vcs-jj/src/interdiff.rs` | `cli/src/commands/interdiff.rs` | The rebase of the old version onto the new parents and the labels of the conflict it leaves. |
| `merge-view/src/local_time.rs` | `cli/src/config/templates.toml` (`format_timestamp`), `cli/src/template_builder.rs` (`local`) | The format, and that `local()` gives every time the offset of now, not of the time itself. |
| `merge-core` (`jj` mode, `DESIGN.md` §B2–§B5) | jj-core's `merge.rs`, `files.rs`, `diff.rs` and `conflicts.rs` | Conflict marker styles and lengths, the parse of markers back into a conflict, `merge.same-change`, `merge.hunk-level`. |

Each upgrade, check whether `WorkspaceOperationRunner` has become public in `frontend/src/runner.rs` (`jj-frontend`); In jj 0.48 it is private to jj-cli (`cli/src/cli_util.rs`); `jj-frontend` holds only its events, errors, options and `WorkspaceEnvironment`, too little to replace triad's copies. Once it is public, `PLAN.md` §3.3 adopts it: an adapter from its async `RunnerEventHandler` to `tracing`, then API fixes with each upgrade. Most churn is refactoring: functions moved between crates, made `async`, or reporting through an event handler. Compare a large diff function by function, and look for a changed condition or a new call. To find the commit behind a change and its reason:

```sh
gh api "repos/jj-vcs/jj/commits?path=FILE&sha=vNEW&since=OLD-RELEASE-DATE" --jq '.[] | "\(.sha[0:10]) \(.commit.message | split("\n")[0])"'
```

Before writing the test for a behaviour change, run the new jj in a scratch repository with `JJ_CONFIG=/dev/null` and record what it does; the test's expected values come from that run. jj 0.48's change was in `import_export_git_refs`: when importing git's refs changes nothing, jj moves git's `HEAD` to `@-` before it exports the refs, since an operation run with `--ignore-working-copy` no longer exports either.

The comments that copy jj name the release and crate they follow (`jj-cli 0.48`, `jj-frontend 0.48`). After checking one, set it to the new release. Leave a comment whose behaviour changed at the old release until the commit that follows the change: a name older than the pinned release marks a place not yet checked. To list the places:

```sh
rg -n 'jj-(cli|frontend) [0-9]+\.[0-9]+' --glob '!target' --glob '!vendor/**' .
```

## 6. Update the docs

Set each mention of the old version to the new one, and update the text where step 4 or 5 found a change. Search for the old version itself, across the whole tree, since prose names it in many forms (`` `jj absorb` 0.47.1 ``, `jj-local-util 0.47.1`, `jj-cli 0.47`):

```sh
rg -n '\bOLD_MAJOR\.OLD_MINOR\b' --glob '!target' --glob '!Cargo.lock' --glob '!fixtures/oracle/**' --glob '!vendor/**' .
```

With `OLD` 0.47.1 the pattern is `'\b0\.47\b'`. Each hit is a pin, a statement about jj's current behaviour, or a record of past work. Set a pin to the new release. Before moving a statement about behaviour, check it against the new jj in a scratch repository (step 5); a statement no longer true is a change to follow. Leave a record of past work as it is (see the last bullet). The search must cover `AGENTS.md` and every README, not only `docs/`.

- `docs/PLAN.md` §1: the date and the dependencies line. §2 or §3: each behaviour change still to follow, and each new jj feature triad could take up.
- `docs/DESIGN.md`: §A3 (the gix pin), §A7.1 (`vcs-jj`), §B2 (the heading), §I4 (`jj absorb`'s behaviour), and every section whose design changed.
- `docs/SPEC.md` when jj's behaviour, and so triad's, changed.
- `docs/USER-GUIDE.md` when a command's output or behaviour changed.
- `docs/ARCHITECTURE.md` (`config`), `docs/human-testing.md` (the jj version), `crates/vcs-jj/README.md` and `crates/vcs-git/README.md`.
- `AGENTS.md` (§ Layout, `vendor/jj-local-util`).
- The agent's jj skill, which lives outside the repository: each command or flag the release changed that the skill describes. Check each change in a scratch repository with the new jj before writing it.
- Plans and records of past work, such as `PLAN-diff-editor.md`, keep the version they were written against. So do usage examples in `script/` that name a past pair of releases, and the example build string in `script/test-jj-repos`.

## 7. Test

The quick profile leaves out the tests that build jj repositories, so run the full suite and the doctests:

```sh
cargo nextest run --workspace
cargo test --doc --workspace
```

`script/checks` runs both with the other checks. `DESIGN.md` §A13.5 holds the full suite's time.

- Linux: `act workflow_dispatch -W .github/workflows/triad.yml …` (`AGENTS.md` § Commands), or CI.
- Windows: CI. Compare the run time with the recorded timings in `DESIGN.md` §A13.5 and the last green run.

## 8. Check by hand with the real jj

The tests reach jj through jj-lib only. These steps run the new jj binary against triad:

- `script/test-jj-repos`, with the new jj on `PATH`: triad's `stack`, `resolve -r`, `history`, `absorb` and `edit` under `jj split`, each in its scenario, and jj's CLI reading back each write (`docs/test-repos.md`). Takes 7 s.
- `docs/release-checklist.md` § Merge and diff tool integration, the jj rows: `jj resolve` and `jj diff --tool` with triad, in a scratch repository and config.
- `script/gen-jj-repo` for each scenario, then its windows by hand as `docs/test-repos.md` lists them, and `jj log`, `jj op log` and `jj st` after each write: jj reads what triad wrote without complaint.

## 9. Commit

- Run `script/pre-commit`, then commit: `build(vcs-jj): upgrade jj-lib and jj-core to X.Y.Z`. The body names the gix version, any shared crate moved to jj's version, and each API change that altered behaviour.
- Each behaviour change follows in a commit of its own, `fix(vcs-jj): …` or `feat(…): …`, with its test and docs, each passing the full suite.
