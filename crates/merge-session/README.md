# merge-session

The layer under both front ends. It has no GUI and no argument parser. The settings and key bindings of the config file are in `merge-config`.

Public API:

- `load`, `save` and `read_text`: the files of a merge.
- `io::{write_atomic, write_private}` (spec §6.2) and `journal_dir`.
- `ExitCode`, `WindowForm` and `invocation::Window`: the forms that open a window.
- `repository::RunRepository`: the repository that a run finds one time and opens at the first read. `repository::Handoff` moves it to the origin lookup of a window.
- `semantics`, `choose_semantics`, `choose_marker_style` and `apply_semantics`: choose the merge semantics of git or jj in the repository of the run.
- `jj_config::merge_config`: reads `merge.same-change` and `merge.hunk-level` from the config files of jj. It does not write them.
- `env::Env`: the location of the config files.
- `native::{load, discover}`: for `diff PATH`.
- `diff_tool::{read_pair, save}`: the sides of `diff LEFT RIGHT`, and the save of a diff window.
- `dir_diff`: the files that are different between two directories.
- `edit` and `edit_tree`: the files of the diff editor (spec §6.1).
- `git_select`: the versions that `stage`, `unstage` and `discard` choose from (spec §7.6).
- `jj_native`: the lists of the jj commands (spec §7.5).
- `resolve`: conflicts that it reads from the repository.
- `replay::{apply, apply_file}`: for `--commands` files.
- `origin::{find_merge, find_diff, find_diff_tool, carry}`: choose the commit that gives the line origins of each input (spec §7.3).
- `backend`: the fixed rules of each VCS around a repository.
- `ending`: how a merge saves and stops (spec §6.2).
- `recovery`: the commands and writes of the recovery journal.
- `stamp`: what OUTPUT holds, to find a change that a different program makes (spec §6.3).
- `diff_session::DiffSession`: one two-way diff, from open to end.
- `install`: the tool entries that `install` writes (spec §7.1).
