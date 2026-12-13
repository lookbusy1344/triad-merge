# Release procedure

These are the steps to make a release vX.Y.Z. Make a release only when the owner asks for it.

The gates do the checks. The commit gate (`script/pre-commit`) runs before each commit. The push hook runs `script/pre-push`, the full suite, on the push. Do not also run them by hand. [release-checklist.md](release-checklist.md) holds the checks to do by hand on the machine. Do the parts that the changes of the release touch.

## Version numbers

The version is in one location: `[workspace.package]` of the root `Cargo.toml`. All crates take it from there. Before 1.0, a release with new features increases the minor version (0.1.0 → 0.2.0). A release with only fixes increases the patch version (0.1.0 → 0.1.1). `release.yml` fails when the tag is not the same as the version.

## 1. Start from main

```sh
jj git fetch
jj new main
gh run list --workflow triad.yml --branch main --limit 1    # the last CI run on main passed
```

CI covers Linux, macOS and Windows. A local gate covers only the platform that it runs on.

## 2. Update dependencies

```sh
cargo update
```

`.cargo/config.toml` accepts only versions that are at least three days old. Exact pins do not change:

- jj-lib, jj-core and gix change only through [jj-upgrade.md](jj-upgrade.md).
- gpui-kit changes only through [gpui-kit-upgrade.md](gpui-kit-upgrade.md).

Each of them brings a vendored crate with the triad patch. `cargo update --verbose` lists each tree-sitter pin that is older than a new release. If the requirement of gpui-component lets you change a pin (`gpui-kit-upgrade.md` §2), do these steps:

1. Set its version in `Cargo.toml`.
2. Run `cargo update -p` on it.
3. Run the syntax tests.

Then compare those pins with crates.io:

```sh
script/check-pins
```

It names each pin that is older than a new stable release, and the document that changes the pin. It changes nothing. Each pin brings a vendored crate with the triad patch. jj-lib brings `vendor/jj-local-util`, and gpui-kit brings `vendor/gpui-base`.

If a pin is old, the release stops here. For each old pin, ask the owner if you must upgrade it before the release. Give this data:

- the crate
- the pinned version and the newest version
- the vendored crate that it brings
- if it was also old at the last release (`PLAN.md` §2)

Continue only after a clear yes or no. Do not accept a different answer, or no answer, as yes or no.

- Yes: upgrade through the document that `check-pins` names, in a separate commit. Then start this step again.
- No: record the pin in `PLAN.md` §2 and continue the release.

Then check for advisories:

```sh
cargo audit
gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open
```

Fix or record each one. AGENTS.md § Rules lists the warnings that you can ignore. `cargo deny check` runs in the commit gate when `Cargo.lock` changes.

Commit, with the gate first:

```sh
script/pre-commit
jj commit -m "build: update dependencies"
```

If `cargo update` changed nothing, do not make the commit.

## 3. Increase the version

1. Set `version` in `[workspace.package]` of the root `Cargo.toml`.
2. Run `cargo update --workspace`. It writes the new version into `Cargo.lock` and changes nothing else. The gate reads the lock file with `--locked`, so do this step before the gate runs.
3. Update `docs/PLAN.md` §1, which names the latest release.
4. Run `script/code-size`. Update README § Code size from its output: the total, the three parts, and the product code of `merge-app` and `merge-core`. Round each value to the nearest thousand.
5. Add a section at the top of `CHANGELOG.md`, with the heading `## X.Y.Z — YYYY-MM-DD`. Write a short list of the changes for users since the last tag: new features first, then fixes. Do not include refactors, tests, CI and docs. `jj log -r 'tags()..main'` lists the commits. Start with the `feat` and `fix` commits. The release notes use this section (§6).
6. Commit:

```sh
script/pre-commit
jj commit -m "chore(release): vX.Y.Z"
```

## 4. Push main

```sh
jj bookmark set main -r @-
jj git push --bookmark main
```

The push hook runs the full suite on the tip. If the suite fails, the hook stops the push. Keep `@` empty above the release commit, because the hook checks the tip of `@`. Push in a separate command, after the commit. The hook runs before the command, so it cannot check a commit that the same command makes.

Wait for CI on the pushed commit:

```sh
gh run watch "$(gh run list --workflow triad.yml --branch main --limit 1 --json databaseId -q '.[0].databaseId')"
```

## 5. Tag and push the tag

```sh
jj tag set vX.Y.Z -r main
jj git push --tag vX.Y.Z
```

The push hook runs `script/pre-push` again. main is now immutable, so its stack is empty and the hook checks nothing.

## 6. Watch the release build

The tag starts `.github/workflows/release.yml`. The workflow does these steps:

1. It runs the checks and tests of `triad.yml` on macOS ARM64, and on Linux and Windows for x64 and ARM64. If a platform fails, the workflow builds and publishes nothing.
2. It builds `triad.app` for macOS ARM64, and the Windows zips and Linux packages for x64 and ARM64.
3. It publishes them with notes that GitHub writes from the commits.

```sh
gh run watch "$(gh run list --workflow release.yml --limit 1 --json databaseId -q '.[0].databaseId')"
```

Then replace the generated notes with the section of the release in `CHANGELOG.md`. Add the link to the commits since the last release, vW.W.W:

```sh
awk '/^## /{p = ($2 == "X.Y.Z"); next} p' CHANGELOG.md > "${TMPDIR:-/tmp}/notes.md"
printf '\n**Full Changelog**: https://github.com/lookbusy1344/triad-merge/compare/vW.W.W...vX.Y.Z\n' >> "${TMPDIR:-/tmp}/notes.md"
gh release edit vX.Y.Z --notes-file "${TMPDIR:-/tmp}/notes.md"
```

## 7. Check the published release

1. Download the macOS zip and compare its SHA-256 (`shasum -a 256`) with the digest on the release page.
2. Remove the quarantine and install the app as README § Install tells.
3. Run `triad-merge --version`. It must name X.Y.Z.
4. Open a merge from `fixtures/demo` and save it.

## If a release fails

After a release is published, never move or use its tag again. Fix the fault on main and release the next patch version.

If the build of a tag failed before `gh release create`, nothing is published. Delete the tag, fix main, and make the tag again. These commands delete the tag:

```sh
jj tag delete vX.Y.Z
jj git push --deleted --dry-run    # pushes every deleted bookmark and tag: check it names only vX.Y.Z
jj git push --deleted
```
