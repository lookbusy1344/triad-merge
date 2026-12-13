# Residue

This file lists the files that triad, its tools and its development scripts leave on disk. It tells how to remove them. Paths use `$TMPDIR` for the system temp directory and `~` for the home directory.

## The app

| What | Where | Lifetime |
|---|---|---|
| Recovery journals, one for each merge that is not finished (spec §6.2) | macOS: `~/Library/Caches/triad/journal/`. Linux: `$XDG_CACHE_HOME/triad/journal/` (default `~/.cache/triad/journal/`). Windows: `%LOCALAPPDATA%\triad\cache\journal\` | Save & Exit with all conflicts resolved deletes the journal. Discard also deletes it. A save with conflicts keeps it. When a window opens, it deletes journals older than 30 days. |
| Daily logs, `triad.YYYY-MM-DD.log` | `logs/` next to `journal/`, or `TRIAD_LOG_DIR` | triad keeps the last 7 files. Most are empty, because the default filter is `warn`. |
| Settings file `config.triad` (spec §6.4) | `TRIAD_CONFIG`. If it is not set: `$XDG_CONFIG_HOME/triad/` or `~/.config/triad/` on macOS and Linux, and `%APPDATA%\triad\` on Windows | User state. triad never deletes it. |
| Tool registration from `triad-merge install` | git global config: `merge.tool`, `[mergetool "triad"]`, `diff.tool` and `[difftool "triad"]`. jj user config: `ui.merge-editor` and `[merge-tools.triad]` | Stays until you remove it by hand. |
| The installed app | `/Applications/triad.app` (README § Install) | Stays until you remove it by hand. |

You can delete the journal of a merge that you do not want to continue. When you delete the whole cache directory, you also delete the logs. triad makes the directory again on the next run.

## git and jj

| What | Where | Lifetime |
|---|---|---|
| Resolve directories of jj, `jj-resolve-<random>` | `$TMPDIR` | jj deletes each one after the tool exits. A `jj resolve` that stops before it is complete can leave one, usually empty. |
| `git mergetool` backups, `FILE.orig`, and its copies `FILE_BASE_*`, `FILE_LOCAL_*` and `FILE_REMOTE_*` | Next to the file with the conflict | git deletes the copies after the tool exits. The backups stay when `mergetool.keepBackup` is true, which is the default of git. |

## Development

| What | Where | Lifetime |
|---|---|---|
| Conflict repositories from `script/gen-conflict-repo` | `$TMPDIR/triad-conflicts.<random>/` | Kept for tests by hand. Delete each by its path when you finish. |
| Scenario repositories from `script/gen-jj-repo` | `$TMPDIR/triad-jj-<scenario>.<random>/` | Kept for tests by hand. Delete each by its path when you finish. |
| Repositories, jj config and triad logs from `script/test-jj-repos` | `$TMPDIR/triad-test-jj-repos.<random>/` | Deleted when the check ends or fails, or stops on Ctrl-C, SIGHUP or SIGTERM. Only SIGKILL leaves one. |
| Test fixtures (gix and jj-lib repositories, files) | `$TMPDIR`, through `tempfile` | Deleted when the test ends. A test that a timeout or a signal stops can leave one. |
| Temporary clones from `script/pre-push` on plain git | `$TMPDIR/triad-pre-push.<random>/` | Deleted when the check ends or fails, or stops on Ctrl-C, SIGHUP or SIGTERM (`script/test-pre-push`). Only SIGKILL leaves one. |
| Build output | `target/` | Becomes larger with each build. `cargo clean` deletes it. `target/release/triad.app` comes from `script/macos-app`. |
| Measurement inputs and log | `target/measure/` | `script/measure-app` writes them and keeps them for the next runs. |
| Benchmark results | `target/criterion/`, `target/tmp/memory.json` | Kept for comparison by `script/check-bench`. |
| Test build of the vendored crate | `target/vendor/` | `script/checks` writes it. |
| Linux packages | `target/linux/` | `script/linux/run` writes them. The package build and the smoke tests run in a container that starts with `--rm`. Their temp files go with the container. |
| Agent scratch space (Claude Code) | A directory for each session in the system temp directory | Holds logs and copies that the agent makes. You can delete it when the session ends. |

## How to remove the files

List the files first. Then delete each item by its full path, one at a time:

```sh
ls -d "$TMPDIR"/triad-conflicts.* "$TMPDIR"/triad-pre-push.* "$TMPDIR"/jj-resolve-* 2>/dev/null
ls -la ~/Library/Caches/triad/journal ~/Library/Caches/triad/logs   # macOS
```
