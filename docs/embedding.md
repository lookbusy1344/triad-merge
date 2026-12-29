# Open triad windows in another GPUI application

The crate `triad-embed` opens the windows of triad in the process of another application, the host. Each window is a window of its own. The crate gives no view to put into a window of the host.

The API can change in each release before 1.0.

## Prepare the build

1. Use `gpui-kit` at the version that the `Cargo.toml` of triad pins. Two versions in one process do not share windows.
2. Add `triad-embed` as a path or git dependency. The crate is not on crates.io.
3. Repeat the patch of `gpui-base` in the `Cargo.toml` of the workspace of the host. Cargo reads patches only there. Without the patch, triad does not compile.

```toml
[dependencies]
gpui-kit = "=1.1.0"
triad-embed = { path = "../triad-merge/crates/triad-embed" }

[patch.crates-io]
gpui-base = { path = "../triad-merge/vendor/gpui-base" }
```

If the host uses `jj-lib` or `gix`, use the versions that triad pins. If not, the build holds two copies.

## Prepare the application

1. Give the icons to GPUI. A host without assets uses `with_assets(triad_embed::Assets)`. A host with its own asset source asks `triad_embed::Assets` for each path that it does not know.
2. Call `gpui_kit::init`.
3. Call `triad_embed::init` one time.

`init` changes these things for the full process:

- The language and the time offset of the windows. They stay fixed until the process ends. The text of the `gpui-component` controls takes the language too.
- The highlight queries of the languages that triad knows. All editors of `gpui-component` share them.

The menus, the theme, the keys and the prompts of the host stay. The windows of triad have a toolbar and their keys, and no menu bar. They use the theme of the host, and the `theme` setting of triad has no effect.

The windows read the config file of the user. `Options::settings_file` names a different file, or none.

## Open a window

```rust
let split = Request::split(repository, Some(change_id));
let opening = triad_embed::open(split, |end, cx| reload_graph(end, cx), cx);
```

| Request | Window |
|---|---|
| `Request::merge` | The merge of three files |
| `Request::diff` | Two files or two directories |
| `Request::changes` | The files of the working copy that differ from a revision |
| `Request::diff_file` | One file of the working copy against a revision |
| `Request::resolve`, `Request::resolve_file` | The conflicts of the working copy, or one conflict in a jj commit |
| `Request::stack` | The conflicted jj commits |
| `Request::split` | The split of a commit |
| `Request::absorb` | The move of changes into the ancestors of a jj commit |

- `open` gives a task. Keep the task or detach it. If the host drops the task, the open stops.
- The task gives an `OpenError` if no window opens. The callback then does not run.
- The callback runs one time, after the last window of the request closes. `End` holds the outcome, the reports and the problems.
- Files and repositories load off the UI thread.

### Show a diff that changes no file

`Request::diff`, `Request::changes` and `Request::diff_file` open the files on disk for the user to edit. Call `read_only()` on the request to stop this:

```rust
let diff = Request::diff_file(repository, "src/main.rs", None).read_only();
```

No pane then takes an edit. A conflict in the working copy shows its markers, and the window does not offer to resolve it. For the other requests, `open` gives `OpenError::NotReadOnly`, because their windows write.

## Read the repository again

triad opens the repository itself, and writes jj operations as a jj command does. The host does not see these writes in a repository that it loaded before.

Load the repository at its head operation again after each `End`, for all outcomes. A window can write before the user closes it. A split window can write some commits and stay open. To show these commits immediately, watch the operation log.

## Example

`crates/triad-embed/examples/host.rs` is a host with two buttons:

```
cargo run -p triad-embed --example host -- REPOSITORY
```
