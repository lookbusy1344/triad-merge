# Upgrading gpui-kit

The steps to take triad to a new gpui-kit release. triad pins `gpui-kit` exactly and vendors `gpui-base`, its editor crate, with triad's patch (`vendor/gpui-base/PATCHES.md`, `DESIGN.md` §A6.1). gpui-kit, gpui-component and gpui-base share one version number. Upstream releases about once a week; `script/check-pins` names a lagging pin at each release, and the release stops until the owner decides whether to upgrade (`release.md` §2).

The upgrade is one task in one or more commits. The first holds the version bump, the rebased patch, the API fixes and the docs, so the full suite passes on it. A patch hunk that upstream makes redundant leaves in that commit; a change in triad's behaviour that the release calls for goes in a commit of its own after it, with its test.

## Quick path

```sh
script/upgrade-gpui-kit X.Y.Z              # step 2: pin, vendored gpui-base, Cargo.lock
cargo build --workspace --all-targets      # step 3: fix each break
script/checks                              # step 5: full suite and gpui-base's unit tests
script/measure-app                         # step 6
```

## 1. Before you start

- **The release must be three days old.** `.cargo/config.toml` sets `registry.global-min-publish-age = "3 days"`. When the owner waives the wait, prefix `script/upgrade-gpui-kit` and any `cargo update` with `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE="0 days"`, as `jj-upgrade.md` §1 describes.
- **The gate must pass on the current lockfile.** Run `cargo deny check advisories` first and settle each failure with the owner.
- **Read the changes** for every release between the pinned one and the new one: the GitHub releases of `longbridge/gpui-kit`, and `git log` over `crates/base` between the two commits that `.cargo_vcs_info.json` in each published crate names. Note each change to a file `PATCHES.md` names, and each entry in `gpui-kit-issues.md` the release may settle.

## 2. Bump the pin

```sh
script/upgrade-gpui-kit X.Y.Z
```

It:

- reads gpui-component's tree-sitter requirements in the release from the crates.io index;
- replaces `vendor/gpui-base` through `script/vendor-crate gpui-base`: it fetches the crate, checks its checksum against the index, applies `vendor/gpui-base/triad.patch` and sets the version and upstream commit in `PATCHES.md`;
- sets the exact `gpui-kit` pin and the versions the comments in the root `Cargo.toml` name;
- runs `cargo update` on gpui-kit, gpui-component and gpui-base;
- prints each tree-sitter pin beside gpui-component's requirement, and names each crate the build now holds twice.

Each tree-sitter pin must meet gpui-component's requirement, so the build holds one `tree-sitter` and builds each grammar once (`DESIGN.md` §F6.3). Move a pin that falls short to the version `Cargo.lock` holds for gpui-component, then run `cargo update -p` on it.

When the patch no longer applies, `script/vendor-crate` keeps the vendored copy as it was and merges triad's changes into the release three ways, against the release `PATCHES.md` names, with `git merge-file`, which reads three files and no repository. It prints its work directory, the release as published and the merged copy, and each file with conflict markers. Resolve each conflict in the merged copy, then run the two commands it prints: `--write-patch` writes `triad.patch` from the two trees, or leaves it as it was when they do not differ or cannot be read, and a second run vendors the release with it. Then run `script/upgrade-gpui-kit` again. It vendors before it moves the pin, so a failed download or patch leaves `Cargo.toml` as it was.

For each hunk, first check whether upstream now does the same. A hunk upstream makes redundant leaves the patch, and its entry leaves `PATCHES.md` and `gpui-kit-issues.md`; keep its tests where triad relies on the behaviour. A file the patch adds, such as `spacer_map.rs`, enters the patch whole: compare it with the upstream code it builds on.

Then run `cargo deny check` and `cargo audit`, and check Dependabot (`gh api -X GET repos/{owner}/{repo}/dependabot/alerts -f state=open`), as for any dependency change.

## 3. Build and fix the API

```sh
cargo build --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

Fix each break in `merge-app`, which alone calls GPUI. The new release's source is in `~/.cargo/registry/src/*/gpui-*-X.Y.Z` after the update. Keep `unsafe_code` forbidden and add no `#[allow]` to get past a break. gpui-component's private `_rust_i18n_extend` hook carries triad's catalogues (`gpui-kit-issues.md`); a release that renames it breaks the build.

## 4. Check the issues file

Go through `gpui-kit-issues.md` entry by entry against the release. Remove an entry the release settles, with triad's workaround and the tests that guard only the workaround. Rewrite an entry whose facts changed. Set each version the file names to the new release.

## 5. Run the tests

```sh
script/checks
```

It runs the full suite and gpui-base's unit tests. The scrolling tests and the tests that compare against the editor's highlighter run only in the full suite; both depend on gpui-component.

## 6. Measure and look

- `script/measure-app` against spec §9. Compare with `DESIGN.md` §A6.7 and update the figures there. Several patch hunks exist for start-up time and memory at 1M lines; a regression there points at a hunk that no longer works.
- Run the app and work through the parts of `release-checklist.md` that GPUI draws: the merge and diff windows, the tool windows, menus, tooltips, the search panel, scrolling, and the spacer, hidden-line and gutter features `PATCHES.md` lists.
- On Linux, `script/linux/run script/linux/smoke wayland` and `x11` (`DESIGN.md` §E7.1).

## 7. Update the docs

Search for the old version across the tree, outside `vendor/` and `Cargo.lock`:

```sh
rg -n '\bOLD_MAJOR\.OLD_MINOR\b' --glob '!target' --glob '!Cargo.lock' --glob '!vendor/**' .
```

Set each mention to the new version: `PLAN.md` §1, `DESIGN.md` §A6.1, `gpui-kit-issues.md`, `AGENTS.md` § Layout, and the comments in the root `Cargo.toml` the script did not reach.
