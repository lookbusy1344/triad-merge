# Open triad windows in another GPUI application

The crate `triad-embed` opens the windows of triad in the process of another application, the host. Each window is a window of its own. The crate also gives the panes of a diff as a view, which a host puts into a window of its own.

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
- The text sizes and the corners in the theme of `gpui-component`, in the two modes. They follow the `font-size` setting, or its default without a settings file (§ Follow the base size).

The menus, the keys, the prompts and the colours of the theme of the host stay. The windows of triad have a toolbar and their keys, and no menu bar. They use the theme of the host, and the `theme` setting of triad has no effect.

On Linux, the fallback prompt of GPUI ignores the theme and the keyboard. Call `triad_embed::install_prompts` to use the prompts of triad there. It has no effect on other systems. Headless tests answer the prompts of the test platform, so do not call it in a test.

The windows read the config file of the user. `Options::settings_file` names a different file, or none.

The windows keep their recovery journals in the directory that the `triad-merge` command uses. `Options::journal_dir` names a different directory. With none, the windows keep no journal, and a crash loses the unsaved work. In its tests, a host must name a temporary directory or none. The journals of the tests then stay out of the directory of the user.

A Linux desktop groups the windows of an application by its ID, and shows its icon. `Options::identity` gives the ID of the desktop entry of the host, and the icon. With none, the desktop shows the windows as triad.

A host can keep its own settings in the same file. `Options::host_keys` names their keys, and the windows then do not report them as unknown. The host reads the file with `merge_config::config::parse`. `settings::number_in` and `settings::themed_colour_in` read a number and a colour as triad does. `triad_embed::open_in_editor` opens the file in the default text editor.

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
| `Request::converge` | The divergent jj changes, each with the one commit that replaces its copies |
| `Request::move_changes` | The changes of a jj commit. The user selects those that go to another commit |
| `Request::restore_changes` | The changes of a jj commit. The user drops those that leave the commit |

- `open` gives a task. Keep the task or detach it. If the host drops the task before it is done, the open stops, a window that is open already closes, and the callback does not run.
- The task gives an `OpenError` if no window opens. The callback then does not run.
- The callback runs one time, after the last window of the request closes and the last write is done. `End` holds the outcome, the reports and the problems.
- Files and repositories load off the UI thread.

### Change immutable commits

The windows refuse to change an immutable jj commit. Call `ignore_immutable()` on a split, an absorb or a selection of changes to let the window change it, as `jj --ignore-immutable` does:

```rust
let into = format!("ancestors({commit}, 100)");
let absorb = Request::absorb(repository, Some(commit), Some(into)).ignore_immutable();
```

- The root commit never changes.
- An absorb goes into the commits of `mutable()` by default, also with this option. Give it a revset that has the immutable commits. The window lists each commit of the revset, so give a revset with a limit.
- The window does not tell that a commit is immutable. The host asks the user before it opens the window.
- The option has no effect on the other requests.

### Show a diff that changes no file

`Request::diff`, `Request::changes` and `Request::diff_file` open the files on disk for the user to edit. Call `read_only()` on the request to stop this:

```rust
let diff = Request::diff_file(repository, "src/main.rs", None).read_only();
```

No pane then takes an edit. A conflict in the working copy shows its markers, and the window does not offer to resolve it. For the other requests, `open` gives `OpenError::NotReadOnly`, because their windows write.

`read_only()` applies to the files. In a jj repository, `Request::changes` records the working copy in `@` before it lists the files, as each jj command does. This can write an operation to the repository, also with `read_only()`. `Request::diff` and `Request::diff_file` do not record the working copy when they open.

### Show two versions of a file

`open_diff` opens the diff window on two versions that are not on disk, such as those of two commits:

```rust
let diff = FileDiff { titles: [path.clone(), path.clone()], path, bytes: [before, after] };
let revisions = Revisions { root, commits: [Some(parent_id), Some(commit_id)] };
let opening = triad_embed::open_diff(diff, revisions, |end, cx| show_problems(end, cx), cx);
```

- The host reads the bytes. `None` is a side where the revision does not have the file.
- The path is the title of the window, and names the language of the syntax colours. It is from the root of the repository.
- The heading of a side has its title, then the change ID or the commit ID on a chip. A side without a commit has only its title.
- `Request::diff_file(…).headings(…)` gives the same headings to the window on a file on disk.
- A patch that the user copies names the file, not the headings. For a side without the file, it has `/dev/null`.
- triad finds the differences off the UI thread before the window opens.
- To show the line origins, triad reads the repository. If this read merges concurrent operations, it takes a turn in `Options::write_queue`. The `End` comes after that merge.
- No side takes an edit.
- If each version that exists is an image, the image window opens.
- The task and the callback operate as those of `open`. A binary file or a damaged encoding gives an `OpenError`.

## Put a diff into a panel

`diff_view` gives the panes of one file at two revisions, side by side and read-only. They have no toolbar and no status bar.

```rust
let diff = FileDiff { path, titles: [parent, commit], bytes: [before, after] };
let panes = triad_embed::diff_view(diff, window, cx).await?;
let view = panes.view();
```

- The host reads the bytes. `None` is a side where the revision does not have the file.
- The path names the language of the syntax colours.
- triad finds the differences off the UI thread, so a large file does not stop the window of the host.
- The task gives a `DiffPanes` for this window. Its `view` goes into the panel. Build a new one for each file, and drop the old one.
- `go` goes to the first, previous, next or last difference. It gives false if there is none, so a host can then open its next file. The panes open at their first difference.
- In the panes, the keys of triad for the next and the previous difference run `NextDifference` and `PreviousDifference`. The panes do nothing with them, so the host handles them and calls `go`. The host binds its own keys for the panes in `DIFF_PANE_CONTEXT`.
- `wraps` tells if the panes wrap long lines, and `set_wrap` starts or stops the wrap. The `soft-wrap` setting gives the state at the start. A file of more than 10,000 lines never wraps, and `wraps` then gives `None`.
- The task gives `DiffError::Decode` for a binary file.
- The focus stays in the host. The panes take it when the user clicks in them, and `go` leaves it where it is.
- The panes use the settings of triad for the font, the colours and the unchanged regions. `Options::diff_font_size` gives them a text size of their own.

## Use the buttons of triad

`triad_embed::button` makes the text button of the triad windows, and `triad_embed::default_button` the one that finishes or writes. A window has at most one default button.

## Show an ID as in triad

`triad_embed::id_chip(id, unique, IdKind::Change, cx)` shows a change ID on its chip, and `IdKind::Commit` a commit ID. The host gives the text, which has 8 characters in the windows of triad. It also gives the number of characters that name the commit alone, which stand out, or `None`. The `color-change-id` and `color-commit-id` settings give the colours from `init`.

## Show a path as in triad

`triad_embed::shown_path(path)` gives the path of a file in a repository with the separator of the platform: `\` on Windows, `/` on macOS and Linux. Use it only for text that a window shows. The requests and the errors of triad have `/` in their paths.

## Use the toolbar of triad

A window of the host can have the title bar and the toolbar of the merge window:

- `ToolButton` is a button with an icon, an optional label, and the action that it runs. `is_on` makes it a toggle that shows its state. `render` gives the button with its tooltip, which shows the keys of the action.
- `mark_button` makes the mark of the host a button.
- `toolbar` puts the mark and the groups of buttons on one line.
- `window_top` puts the toolbar into the title bar. If the host gives a menu bar, as on Linux and Windows, the title bar holds the mark and the menus, and the toolbar is below it.

Open the window with `TitleBar::window_options()` of `gpui-component`, and with `triad_embed::titlebar_options(cx)` as its title bar, which puts the traffic lights of macOS in the middle of a larger bar. The `toolbar-font-size` setting gives the text size of the labels.

## Follow the base size

The `font-size` setting is the base of each size in the windows of triad (`STYLE.md` § Scale). `init` puts it into the theme of `gpui-component` as the rem, in the two modes, so the windows of the host get it too. Call `init` after the host sets its theme, because a new theme config brings its own size.

To make the windows of the host follow it, give each length as a `Rems`:

- `at_base(24.)` is a length that is 24 px at the default base size.
- `pixels(length, cx)` is that length in pixels, for a size that GPUI takes only in pixels.
- `factor(cx)` tells how many times larger the windows are than at the default.

## Show the text of the host in the same languages

The crate `merge-language` lets a host use the languages of triad with its own Project Fluent catalogues.

1. Put a `Catalogues` in a `static`. Its function gives the text of the catalogue for each `Locale`.
2. Call `triad_embed::init`, which fixes the language from the `ui-language` setting.
3. Call `format_in` with `merge_language::current()`, the ID of the message and its arguments.

A message that a catalogue does not have shows in English. To fix the language before `init`, call `merge_language::fix`. The windows of triad then use that language too.

In the tests of the host, the `testing` feature checks that the catalogues have the same messages and that each message formats.

## Close a window

`triad_embed::close(window, cx)` does what the close button of the window does. A window with unsaved work asks the user first, and can stay open. A window whose write fails also stays open, with the reason. The callback of the request gives the end. The function gives false for a window that is not from triad, so a host can call it for each window in `cx.windows()`. Do this for `Request::resolve`, which gives no window, because it opens one for each file.

A host can also remove a window with `Window::remove_window`. This asks nothing. The unsaved work of a merge stays only in the recovery journal (`Options::journal_dir`), which holds the changes up to the last pause of the user. A diff has no recovery journal, so its unsaved edits are lost. To keep them, use `triad_embed::close`. A save that the user asked for continues, and the callback waits for it. If it fails, `End::problems` holds the reason. A save into a jj commit can need an answer from the user first, because it changes the conflicts of its descendants. If the window goes before the answer, the save writes nothing, and `End::problems` holds the reason. The windows that opened from the removed window close too. If it is the window that the task gives, the callback then runs with `Outcome::Cancelled`. If an alert or a card with an error was open, `End::problems` holds the reason. This is also so for a window that the user closes. If it is a window that opened from another one, the other window stays open and the request continues. A list reads its files again after the save of the removed window.

A request owns these windows:

- the window that the task gives
- the windows that open from it, such as the diff of a file in a list
- for `Request::resolve`, the window of each file

The About window belongs to no request. All the windows of triad share one, and it can stay open after the callback.

On Linux and Windows, GPUI quits the application when its last window closes. A host that continues without a window sets `QuitMode::Explicit`. A resolve run keeps a window open between two files, so it does not cause this quit.

## Order the writes

A host that writes to the same repository can order its writes and those of triad. `Options::write_queue` takes a `WriteQueue` of the host. Each write of a triad window to a repository then calls `WriteQueue::wait` with the root of the working copy. The write starts when the call returns, and its turn ends when the returned value drops. A turn can be the guard of a lock.

After the wait, triad reads the repository again and checks its targets. If the host changed them, the write stops and the window tells why. No turn is active while a window asks the user a question.

- These take a turn: each operation of jj, the record of the files on disk included, and each write to the index or to `HEAD` of git. A discard holds its turn while it writes the files. An open or a refresh of a jj repository takes a turn only when it merges concurrent operations.
- These take no turn: a save of a file on disk, before triad records it in the repository, and a read.

`wait` blocks a background thread of GPUI, never the UI thread. The end of the turn before it must not depend on that thread, on the end of a request, or on an answer in a triad window. A write takes one turn, and never a second one inside it.

With no queue, the writes start immediately. The locks of jj and git still protect the repository, as between two commands.

## Read the repository again

triad opens the repository itself, and writes jj operations as a jj command does. The host does not see these writes in a repository that it loaded before.

Load the repository at its head operation again after each `End`, for all outcomes. A window can write before the user closes it. A split window can write some commits and stay open. To show these commits immediately, watch the operation log.

## Example

`crates/triad-embed/examples/host.rs` is a host with two buttons:

```
cargo run --example host -- REPOSITORY
```
