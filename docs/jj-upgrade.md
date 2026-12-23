# How to upgrade jj

These are the steps to move triad to a new jj release. triad links jj-lib and jj-core with exact pins. It also copies parts of the behaviour of jj-cli. A new release can change both. In a jj repository, triad merges only with the semantics of jj (spec §1.2). Thus triad follows each change in the behaviour of jj, and the docs tell what changed.

The upgrade is one task in two or more commits. The first commit holds the version change, the API fixes, the generated oracles and the docs, so that the full suite passes on it. If the new release makes a change to the behaviour of triad necessary, put that change in a separate commit after it, with its test.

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

Read step 5 while the jj-cli oracle runs. The upgrade from 0.47.1 to 0.48.0 used these steps, with one behaviour change after the version change.

## 1. Before you start

- **The release must be three days old.** `.cargo/config.toml` sets `registry.global-min-publish-age = "3 days"`, and Cargo refuses a newer version. If the owner cancels the wait for this upgrade, put `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE="0 days"` before the commands that resolve versions: `script/upgrade-jj` and each `cargo update`. Never use `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow`, which Cargo suggests. It resolves unrelated crates again, to different versions. Builds and tests read `Cargo.lock` and do not need an override.
- **The gate must pass on the current lockfile.** `script/pre-commit` runs `cargo deny check` when `Cargo.lock` changes. Thus a yanked crate or a new advisory in the tree stops the upgrade commit. Run `cargo deny check advisories` first. Decide each failure with the owner.
- **The pinned jj CLI.** `script/gen-jj-cli-oracle` must have the jj binary of the same release on `PATH`, and git. `jj --version` shows the release. To install jj is a tool install, so ask the owner first. The GitHub release binaries of jj and `cargo install jj-cli --version X.Y.Z --locked` both give an exact release.
- **Read the changelog of jj** for each release between the pinned release and the new release. `script/jj-compare` writes the entries of the new release to `target/jj-src/CHANGELOG-vX.Y.Z.md`. Record each entry that touches a part that triad uses. Step 5 checks each one. These are the parts:
  - file merges and `merge.*` settings
  - conflict markers and how jj parses them
  - revsets and the default `revset-aliases`
  - `absorb`, `resolve` and `interdiff`
  - merge and diff tools
  - the config files, their layers and `--when` scopes
  - snapshots and `snapshot.*`
  - git `HEAD`, and the import and export of refs
  - the operation log
  - divergent changes
  - colocated git

## 2. Change the pins

```sh
script/upgrade-jj X.Y.Z
```

The script reads the workspace `Cargo.toml` of the release from GitHub. Then it does these steps:

1. It stops if the `rust-version` of the release is newer than the toolchain. A newer toolchain must have the approval of the owner.
2. It replaces `vendor/jj-local-util` through `script/vendor-crate jj-local-util`. This script downloads the crate and compares its checksum with the crates.io index. It applies `vendor/jj-local-util/triad.patch` and sets the version and the upstream commit in `PATCHES.md`.
3. It sets the exact pins in the root `Cargo.toml`. `jj-lib`, `jj-core` and `jj-local-util` get the release. `gix` gets the version that jj names, so that the build holds one gix (`DESIGN.md` §A3).
4. It runs `cargo update` on the four crates.
5. It names each crate that the build now holds two times. If the types of a crate cross the API of jj-lib, a second copy of that crate breaks the build. Then change the triad requirement in the root `Cargo.toml` to the requirement of jj. For example, jj 0.48 moved to jiff 1, and the revset context of jj-lib takes its `ZonedDateTime`.

If the patch does not apply, `script/vendor-crate jj-local-util` keeps the vendored copy as it was. It does a three-way merge of the triad changes into the release, against the release that `PATCHES.md` names. It uses `git merge-file`, which reads three files and no repository. It prints its work directory, the release as published, the merged copy, and each file with conflict markers. Then do these steps:

1. Resolve each conflict in the merged copy.
2. Run the two commands that the script prints. `--write-patch` writes `triad.patch` from the two trees. If the trees are the same, or if it cannot read them, it does not change the patch. The second command vendors the release with the patch. jj 0.48 rewrote `persist_temp_file`, and one of the four hunks went through this procedure.
3. Run `script/upgrade-jj` again. It vendors before it changes the pins. Thus a failed download or patch does not change `Cargo.toml`. If an earlier run stopped after it changed the pins, the script warns that it cannot read the current build. It then lists all crates that the build holds two times, in place of only the new ones.
4. Run `cargo deny check` and `cargo audit`. Check Dependabot (`gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open`), as for all dependency changes.

## 3. Build and fix the API

```sh
cargo build --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

The API of jj-lib changes with most releases. Fix each break in the crate that calls jj-lib: `vcs-jj`, and `merge-core` for jj-core. After the update, the source of the new release is in `~/.cargo/registry/src/*/jj-*-X.Y.Z`. After `script/jj-compare`, the source of jj-cli is in `target/jj-src/vX.Y.Z/cli`. Use it to see how jj-cli uses an API. Keep `unsafe_code` forbidden. Do not add `#[allow]` to hide a break.

These are the kinds of break that 0.48 caused, and their fixes:

| Break | Fix |
|---|---|
| A method became `async`, such as `MutableRepo::rewrite_commit` | Add `.block_on()` where the future is made, as triad does for the other async APIs of jj-lib |
| A type moved to a different module or crate, such as `WorkingCopyFreshness` to `jj_lib::workspace` | `rg 'pub (enum\|struct\|fn) NAME' ~/.cargo/registry/src/*/jj-*-X.Y.Z` |
| A method has a new name, such as `to_file_id_merge` in place of `to_file_merge` | Read the new doc comment. A new name frequently has a new meaning. Here, the method ignores terms that cancel |
| A struct has a new field, such as `ConfigResolutionContext::commit_backend_name` | Find the changelog entry for it. A new field is usually a new feature (`--when.commit-backends`). Copy how jj-cli fills it, with a test of the feature |

## 4. Generate the oracles again

Both generators write in `fixtures/oracle/`. A changed corpus is a change in the behaviour of jj. Read the diff, and find the changelog entry or commit that caused it. Then make triad follow it.

| Corpus | Command | Needs | Found when old |
|---|---|---|---|
| `jj-corpus.jsonl`: the file merges of jj-core under each `same_change` × `hunk_level` (`DESIGN.md` §B5.2) | `script/gen-jj-oracle`, 25 s | nothing | Yes. Its first line names the jj-core release. The `jj_oracle` tests of `merge-core` compare it with `Cargo.lock`. |
| `jj-cli-aliases.json`, `jj-cli-absorb.json`, `jj-cli-resolve.json`, `jj-cli-renames.json`, `jj-cli-interdiff.json`, `jj-cli-converge.json`: the default revset aliases of jj, `jj absorb`, `jj resolve -r`, the renames and copies that `jj diff` names, `jj interdiff --git`, and `jj converge` (`DESIGN.md` §I5) | `script/gen-jj-cli-oracle`, 7 min on the macOS reference machine. `script/gen-jj-cli-oracle converge` writes only the last one | the `jj` of the release and git on `PATH` | Yes. The `oracle` and `interdiff_oracle` tests of `vcs-jj` and the `rename_oracle` test of `merge-session` compare the version of each file with `Cargo.lock`. |

The first line of each file changes with the version. Sometimes the only other change is in the change and commit IDs in conflict labels. This follows a change in how jj writes commits. The tests build the same history again through jj-lib and compare. Then run the oracle tests:

```sh
cargo nextest run --workspace --no-run
cargo nextest run --workspace -E '(package(merge-core) & test(jj_oracle)) | (package(vcs-jj) & test(/^(oracle|interdiff_oracle)::/)) | (package(merge-session) & test(rename_oracle))'
```

If the aliases test fails, the default `revset-aliases` of jj changed. Copy the set of jj into `vcs_jj::native::DEFAULT_ALIASES`. If the absorb, resolve or interdiff tests fail, triad is different from jj. Fix triad, never the corpus. `DESIGN.md` §I5 lists the differences that triad keeps on purpose, and the tests apply them.

## 5. Check the jj behaviour that triad copies

No oracle covers these files. `script/jj-compare OLD NEW` downloads the source of jj at both tags into `target/jj-src/`. For each file below, it prints the number of changed lines, `same`, `new` or `gone`. Compare each changed file with the triad copy. Change triad where jj changed: `diff -u target/jj-src/vOLD/FILE target/jj-src/vNEW/FILE`.

In this check, also audit the jj-cli defaults that triad uses: config layers, snapshot options, revset aliases, immutability, and the settings for git import and export. Add a regression test for each changed default that affects the behaviour of triad. The version-pinned oracles cover the defaults that `DESIGN.md` §I5 lists.

| triad | jj | What to compare |
|---|---|---|
| `vcs-jj/src/config.rs` | `cli/src/config.rs`, `cli/src/config/*.toml` | Config layers and their sequence, the user and system paths, `JJ_CONFIG`, the `JJ_*` overrides, `--when` scopes and the context that they match, the snapshot defaults. The path of the git `info/exclude`. jj 0.48 takes it from the git directory of a linked work tree. |
| `vcs-jj/src/config.rs` (`secure_paths`, `read_id`) | `config/src/secure_config.rs` | The length of the config ID, the file names, the `repos` and `workspaces` directories, the legacy paths. A source comment tells that 0.49 will warn about a legacy config file and stop its migration. When `SecureConfig` can find a file without a write, use it and delete the copy. |
| `vcs-jj/src/lib.rs` (`read_blob`) | `git-backend/src/git_backend.rs` (`read_file`) | If jj still holds the whole blob before it returns a reader. When it gives the size of an object or a bounded read, use `Store::read_file` for git stores too. Keep the test that refuses a file by the size in the header, before the read. |
| `Cargo.toml` comments on `etcetera` and `whoami` | `cli/src/config.rs`, `cli/Cargo.toml` | The crates that jj-cli uses to find the home and config directories, and the host and user names. |
| `vcs-jj/src/testing.rs` (`ToolOutcome`), `merge-session/src/semantics.rs`, `merge-session/src/origin.rs` | `cli/src/merge_tools/external.rs` | How `jj resolve` reads the exit code and output of a merge tool, `$name` interpolation, the layout of the temporary directory of the diff tool. |
| `merge-session/src/edit_tree.rs` (`JJ_PANE_NOTES`, `JJ_RIGHT_NOTE`, `JJ_OUTPUT_NOTE`, `JJ_TWO_PANE_NOTES`, `holds_note`, `Tree::instructions`) | `cli/src/merge_tools/diff_working_copies.rs`, and the instructions in `cli/src/commands/absorb.rs`, `commit.rs`, `diffedit.rs`, `restore.rs`, `split.rs` and `squash.rs` | With separate RIGHT and OUTPUT trees, each note starts with the introduction of its pane. With a shared tree, the note starts with the introduction of the command. jj does not change an added file with the same name. |
| `vcs-jj/src/tool_config.rs`, `install` in `merge-cli` | `cli/src/config/merge_tools.toml`, the config docs of jj | The `merge-tools.*` keys and their values. |
| `vcs-jj/src/lib.rs` (`snapshot`, `import_git_head`, `import_export_git_refs`, the git lock) | `cli/src/cli_util.rs` (`WorkspaceOperationRunner`: `snapshot_working_copy`, `import_git_head`, `import_export_git_refs`), `frontend/src/workspace_env.rs` (`lock_git_import_export`) | The snapshot, the import of the git `HEAD` and refs, the export of `HEAD` and refs, the rebase of descendants, the import and export lock. |
| `vcs-jj/src/native.rs` (`JjRepository::rewrite`) | `cli/src/cli_util.rs` (`WorkspaceOperationRunner::finish_transaction_locked`) | Snapshot, rebase of descendants, export of the git `HEAD` and refs, working-copy checkout, abandon of an empty working copy. The resolve and absorb oracles cover the result. Also read it for the steps that they do not cover. |
| `vcs-jj/src/native.rs` (`JjRepository::update_stale_working_copy`) | `cli/src/cli_util.rs` (`recover_stale_working_copy_impl`), `lib/src/workspace.rs` (`WorkingCopyFreshness`) | The stale check, the check that the stale commit is the recorded tree, the reset of the git `HEAD`, the checkout, and the operation where the working copy stops. |
| `vcs-jj/src/prefix.rs`, `native.rs` (`SCOPE_SETTINGS`, `DEFAULT_SCOPE`) | `frontend/src/workspace_env.rs` (`new_id_prefix_context`, `load_short_prefixes_expression`), `cli/src/config/revsets.toml` (`log`) | The settings that name the commits where jj looks for an ID prefix first, their sequence and default, and that `immutable_heads()` ignores them. `script/test-jj-repos prefixes` covers the default. |
| `vcs-jj/src/converge.rs` (`Planned::apply`) | `lib/src/converge.rs` (`apply_solution`) | The change ID, the predecessors and the rewrites that jj records for a solution, and the options of the rebase. |
| `vcs-jj/src/absorb.rs` | `lib/src/absorb.rs`, `lib/src/annotate.rs`, `cli/src/commands/absorb.rs` | The hunk split and the annotation rule (`DESIGN.md` §I4). |
| `vcs-jj/src/undo.rs` | `cli/src/commands/undo.rs`, `cli/src/commands/operation/mod.rs` (`view_with_desired_portions_restored`) | The name of the operation, which parts of the view an undo restores, and the operation that it restores when the parent is also an undo. |
| `vcs-jj/src/interdiff.rs` | `cli/src/commands/interdiff.rs` | The rebase of the old version onto the new parents, and the labels of the conflict that it makes. |
| `merge-view/src/local_time.rs` | `cli/src/config/templates.toml` (`format_timestamp`), `cli/src/template_builder.rs` (`local`) | The format, and that `local()` gives each time the offset of now, not the offset of the time itself. |
| `merge-core` (`jj` mode, `DESIGN.md` §B2–§B5) | `merge.rs`, `files.rs`, `diff.rs` and `conflicts.rs` of jj-core | Conflict marker styles and lengths, how jj parses markers back into a conflict, `merge.same-change`, `merge.hunk-level`. |

At each upgrade, examine if `WorkspaceOperationRunner` is now public in `frontend/src/runner.rs` (`jj-frontend`). In jj 0.48, it is private to jj-cli (`cli/src/cli_util.rs`). `jj-frontend` holds only its events, errors, options and `WorkspaceEnvironment`. That is not sufficient to replace the triad copies. When it becomes public, `PLAN.md` §3.3 adopts it. The work is an adapter from its async `RunnerEventHandler` to `tracing`, then API fixes at each upgrade.

Most changes are refactors: functions that moved between crates, became `async`, or report through an event handler. Compare a large diff one function at a time. Look for a changed condition or a new call. To find the commit for a change and its reason:

```sh
gh api "repos/jj-vcs/jj/commits?path=FILE&sha=vNEW&since=OLD-RELEASE-DATE" --jq '.[] | "\(.sha[0:10]) \(.commit.message | split("\n")[0])"'
```

Before you write the test for a behaviour change, run the new jj in a scratch repository with `JJ_CONFIG=/dev/null`. Record what it does. The expected values of the test come from that run. The change in jj 0.48 was in `import_export_git_refs`. When the import of the git refs changes nothing, jj moves the git `HEAD` to `@-` before it exports the refs. The reason is that an operation with `--ignore-working-copy` now exports neither of them.

The comments that copy jj name the release and crate that they follow (`jj-cli 0.48`, `jj-frontend 0.48`). After you check one, set it to the new release. If the behaviour of a comment changed in the release, keep the old release in it until the commit that follows the change. A name older than the pinned release marks a location that is not checked yet. To list the locations:

```sh
rg -n 'jj-(cli|frontend) [0-9]+\.[0-9]+' --glob '!target' --glob '!vendor/**' .
```

## 6. Update the docs

Set each mention of the old version to the new version. Update the text where step 4 or 5 found a change. Search for the old version itself in the whole tree, because the text names it in many forms (`` `jj absorb` 0.47.1 ``, `jj-local-util 0.47.1`, `jj-cli 0.47`):

```sh
rg -n '\bOLD_MAJOR\.OLD_MINOR\b' --glob '!target' --glob '!Cargo.lock' --glob '!fixtures/oracle/**' --glob '!vendor/**' .
```

With `OLD` 0.47.1, the pattern is `'\b0\.47\b'`. Each result is a pin, a statement about the current behaviour of jj, or a record of past work:

- Set a pin to the new release.
- Before you change a statement about behaviour, check it against the new jj in a scratch repository (step 5). If the statement is not true now, it is a change to follow.
- Do not change a record of past work (see the last item below).

The search must cover `AGENTS.md` and all READMEs, not only `docs/`.

- `docs/PLAN.md` §1: the date and the dependencies line. §2 or §3: each behaviour change that triad must still follow, and each new jj feature that triad can use.
- `docs/DESIGN.md`: §A3 (the gix pin), §A7.1 (`vcs-jj`), §B2 (the heading), §I4 (the behaviour of `jj absorb`), and each section with a changed design.
- `docs/SPEC.md`, if the behaviour of jj changed, and thus the behaviour of triad.
- `docs/USER-GUIDE.md`, if the output or behaviour of a command changed.
- `docs/ARCHITECTURE.md` (`config`), `docs/human-testing.md` (the jj version), `crates/vcs-jj/README.md` and `crates/vcs-git/README.md`.
- `AGENTS.md` (§ Layout, `vendor/jj-local-util`).
- The jj skill of the agent, which is outside the repository: each command or flag that the release changed and that the skill describes. Check each change in a scratch repository with the new jj before you write it.
- Plans and records of past work, such as `PLAN-diff-editor.md`, keep the version that they were written against. The usage examples in `script/` that name a past pair of releases also keep it. So does the example build string in `script/test-jj-repos`.

## 7. Test

The quick profile does not include the tests that build jj repositories. Thus run the full suite and the doctests:

```sh
cargo nextest run --workspace
cargo test --doc --workspace
```

`script/checks` runs both with the other checks. `DESIGN.md` §A13.5 gives the time of the full suite.

- Linux: `act workflow_dispatch -W .github/workflows/triad.yml …` (`AGENTS.md` § Commands), or CI.
- Windows: CI. Compare the run time with the recorded times in `DESIGN.md` §A13.5 and with the last green run.

## 8. Check by hand with the real jj

The tests get to jj only through jj-lib. These steps run the new jj binary against triad:

- `script/test-jj-repos`, with the new jj on `PATH`. It runs `stack`, `resolve -r`, `history`, `absorb`, and `edit` under `jj split`, each in its scenario. The jj CLI reads each write (`docs/test-repos.md`). It takes 7 s.
- The jj rows of `docs/release-checklist.md` § Merge and diff tool integration: `jj resolve` and `jj diff --tool` with triad, in a scratch repository and config.
- `script/gen-jj-repo` for each scenario. Then use its windows by hand, as `docs/test-repos.md` lists them. After each write, run `jj log`, `jj op log` and `jj st`. jj must read what triad wrote without an error.

## 9. Commit

- Run `script/pre-commit`, then commit: `build(vcs-jj): upgrade jj-lib and jj-core to X.Y.Z`. The body names the gix version, each shared crate that moved to the version of jj, and each API change that changed behaviour.
- Put each behaviour change in a separate commit after it, `fix(vcs-jj): …` or `feat(…): …`, with its test and docs. Each commit must pass the full suite.
