# Vendored jj-local-util

This directory holds `jj-local-util` 0.48.0 from crates.io, licensed under Apache-2.0 (`LICENSE`). Upstream: <https://github.com/jj-vcs/jj>, path `local-util`, commit `7c41378fabc3603d72c4b77fc3ab77cc0aab1412`. Triad's root `Cargo.toml` points at it with `[patch.crates-io]` and excludes it from the workspace, so it keeps its own lints and formatting.

## Changes

- The `skip-sync` feature leaves out the flush to disk in `persist_temp_file` and `persist_content_addressed_temp_file`, through the new `sync_content`. jj-lib persists every object, operation, view and index file through them. On macOS each flush is an `F_FULLFSYNC`, which serialises on the disk: with it, the tests that build jj repositories take 116 s; without it, the whole suite takes 17 s (DESIGN.md §A13.5). Off by default, the crate behaves as upstream. Files: `Cargo.toml`, `src/file_util.rs`, which carries the modification notice Apache-2.0 §4(b) requires.

Only `vcs-jj`'s `testing` feature turns `skip-sync` on, and only dev-dependencies turn `testing` on. `script/check-workspace` fails when a non-dev dependency turns `skip-sync` on, and when the build does not use this copy.

## Upgrading jj

`triad.patch` holds the change above as a unified diff against the release. `script/vendor-crate jj-local-util X.Y.Z`, which `script/upgrade-jj` runs (`docs/jj-upgrade.md` §2), replaces `src/`, `Cargo.toml`, `Cargo.toml.orig`, `LICENSE` and `README.md` with the release's from crates.io, applies the patch, and sets the version and upstream commit above. When the patch no longer applies, it leaves this copy as it is, merges the changes into the release three ways, and prints the commands that write the patch again once the conflicts are resolved. Until this copy matches the pin in the root `Cargo.toml`, the build fails: `vcs-jj` asks for a `skip-sync` feature the registry crate lacks.
