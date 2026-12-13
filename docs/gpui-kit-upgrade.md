# How to upgrade gpui-kit

These are the steps to move triad to a new gpui-kit release. triad pins an exact `gpui-kit` version. It vendors `gpui-base`, the editor crate of gpui-kit, with the triad patch (`vendor/gpui-base/PATCHES.md`, `DESIGN.md` §A6.1). gpui-kit, gpui-component and gpui-base have one shared version number.

Upstream makes a release about once a week. At each triad release, `script/check-pins` names a pin that is older than crates.io. The release stops until the owner decides about the upgrade (`release.md` §2).

The upgrade is one task in one or more commits. The first commit holds the version change, the rebased patch, the API fixes and the docs, so that the full suite passes on it. If upstream makes a patch hunk unnecessary, remove the hunk in that commit. If the release makes a change to the behaviour of triad necessary, put that change in a separate commit after it, with its test.

## Quick path

```sh
script/upgrade-gpui-kit X.Y.Z              # step 2: pin, vendored gpui-base, Cargo.lock
cargo build --workspace --all-targets      # step 3: fix each break
script/checks                              # step 5: full suite and gpui-base's unit tests
script/measure-app                         # step 6
```

## 1. Before you start

- **The release must be three days old.** `.cargo/config.toml` sets `registry.global-min-publish-age = "3 days"`. If the owner cancels the wait, put `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE="0 days"` before `script/upgrade-gpui-kit` and each `cargo update`, as `jj-upgrade.md` §1 describes.
- **The gate must pass on the current lockfile.** Run `cargo deny check advisories` first. Decide each failure with the owner.
- **Read the changes** of each release between the pinned release and the new release. Read the GitHub releases of `longbridge/gpui-kit`. Read the `git log` of `crates/base` between the two commits that `.cargo_vcs_info.json` names in each published crate. Record each change to a file that `PATCHES.md` names. Record each entry in `gpui-kit-issues.md` that the release can close.

## 2. Change the pin

```sh
script/upgrade-gpui-kit X.Y.Z
```

The script does these steps:

1. It reads the tree-sitter requirements of gpui-component in the release from the crates.io index.
2. It replaces `vendor/gpui-base` through `script/vendor-crate gpui-base`. This script downloads the crate and compares its checksum with the index. It applies `vendor/gpui-base/triad.patch` and sets the version and the upstream commit in `PATCHES.md`.
3. It sets the exact `gpui-kit` pin and the versions that the comments in the root `Cargo.toml` name.
4. It runs `cargo update` on gpui-kit, gpui-component and gpui-base.
5. It prints each tree-sitter pin next to the requirement of gpui-component. It names each crate that the build now holds two times.

Each tree-sitter pin must agree with the requirement of gpui-component. Then the build holds one `tree-sitter` and builds each grammar one time (`DESIGN.md` §F6.3). If a pin is too old, set it to the version that `Cargo.lock` holds for gpui-component. Then run `cargo update -p` on it.

If the patch does not apply, `script/vendor-crate` keeps the vendored copy as it was. It does a three-way merge of the triad changes into the release, against the release that `PATCHES.md` names. It uses `git merge-file`, which reads three files and no repository. It prints its work directory, the release as published, the merged copy, and each file with conflict markers. Then do these steps:

1. Resolve each conflict in the merged copy.
2. Run the two commands that the script prints. `--write-patch` writes `triad.patch` from the two trees. If the trees are the same, or if it cannot read them, it does not change the patch. The second command vendors the release with the patch.
3. Run `script/upgrade-gpui-kit` again. It vendors before it changes the pin. Thus a failed download or patch does not change `Cargo.toml`.

For each hunk, first examine if upstream now does the same thing. If it does, remove the hunk from the patch. Also remove its entries from `PATCHES.md` and `gpui-kit-issues.md`. Keep its tests if triad uses the behaviour. A file that the patch adds, such as `spacer_map.rs`, goes into the patch whole. Compare it with the upstream code that it uses.

Then run `cargo deny check` and `cargo audit`. Check Dependabot (`gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open`), as for all dependency changes.

## 3. Build and fix the API

```sh
cargo build --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

Fix each break in `merge-app`. Only this crate calls GPUI. After the update, the source of the new release is in `~/.cargo/registry/src/*/gpui-*-X.Y.Z`. Keep `unsafe_code` forbidden. Do not add `#[allow]` to hide a break. The private `_rust_i18n_extend` hook of gpui-component carries the triad catalogues (`gpui-kit-issues.md`). A release that renames it breaks the build.

## 4. Check the issues file

Compare each entry of `gpui-kit-issues.md` with the release. If the release closes an entry, remove the entry. Also remove the triad workaround and the tests that guard only the workaround. If the facts of an entry changed, write it again. Set each version that the file names to the new release.

## 5. Run the tests

```sh
script/checks
```

This runs the full suite and the unit tests of gpui-base. The scroll tests, and the tests that compare with the highlighter of the editor, run only in the full suite. Both use gpui-component.

## 6. Measure and look

- Run `script/measure-app` against spec §9. Compare the result with `DESIGN.md` §A6.7 and update the figures there. Some patch hunks are for start-up time and memory at 1M lines. If one of these figures is worse, a hunk possibly does not operate.
- Run the app. Do the parts of `release-checklist.md` that GPUI draws:
  - the merge and diff windows, and the tool windows
  - menus, tooltips and the search panel
  - scroll
  - the spacer, hidden-line and gutter features that `PATCHES.md` lists
- On Linux, run `script/linux/run script/linux/smoke wayland` and `x11` (`DESIGN.md` §E7.1).

## 7. Update the docs

Search for the old version in the tree, outside `vendor/` and `Cargo.lock`:

```sh
rg -n '\bOLD_MAJOR\.OLD_MINOR\b' --glob '!target' --glob '!Cargo.lock' --glob '!vendor/**' .
```

Set each mention to the new version. The mentions are in `PLAN.md` §1, `DESIGN.md` §A6.1, `gpui-kit-issues.md`, `AGENTS.md` § Layout, and the comments in the root `Cargo.toml` that the script did not change.
