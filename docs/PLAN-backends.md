# triad — repository backend plan

Inputs: [SPEC.md](SPEC.md), [DESIGN.md](DESIGN.md) §A13.6, [ARCHITECTURE.md](ARCHITECTURE.md) §3, §4 and §8. Rules for changes: `AGENTS.md`. This file lives while the work is open; the last commit removes it.

## 1. Goal

A third repository backend, such as Mercurial or Sapling over an in-process library, takes one backend crate and one backend module in `merge-session`. No other crate matches on the VCS to decide behaviour. Behaviour stays as it is: every step is a refactor under the existing tests.

The registry is fixed at build time. Loading backends at run time would need a stable ABI and unsafe code (spec §2.3).

## 2. Design

`merge_session::backend` holds `trait Backend`, one unit type per backend (`Git`, `Jj`) and `BACKENDS`, in the order discovery tries them: jj before git, so a jj repository wins over the git store beside it. `backend::of(RepoKind)` is the one match on `RepoKind` that picks behaviour. `RepoKind` stays in `vcs` as the backend's identity.

A backend answers what the session asks of the VCS before or around a repository:

| Question | git | jj |
|---|---|---|
| Does `dir` hold a repository root? | `.git` exists | `.jj` is a directory |
| Is the probe confirmed by opening? | Yes: a `.git` git cannot open names no repository | No: opening is costly, so the first read opens |
| Open the repository at a root | `GitRepository::open` | `JjRepository::discover` with the run's jj config |
| The only semantics a merge may use | none | jj's |
| Does the VCS config set the marker style? | Yes, `merge.conflictStyle` | No: always diff3 |
| Does a save snapshot the working copy? | No | Yes |
| The marker length the VCS reads back | none | `merge_core::jj::marker_length` |
| Where a merge tool call names the file | The output path | The title |
| How a diff tool's sides find their commits | Working tree, then `HEAD` | Copy candidates |
| The display name | `git` | `jj` |
| Tool install: the user config path and the entries | `vcs_git::tool_config` | `vcs_jj::tool_config` |

These stay jj's own and go through no backend: the jj-native features (spec §1.2, `DESIGN.md` part I), which check for a jj repository and exit with 3 elsewhere; jj's merge config, which belongs to jj's semantics in any repository; and jj's `jj-resolve-` directory, which names jj as the caller before any repository is found.

## 3. Steps

One commit each. Each passes the commit gate; steps 2 and 3 also run the full suite, since they touch jj discovery and saves.

1. This plan.
2. `refactor(session)`: the `backend` module; `native::nearest_repo`, `native::open` and `RunRepository::find` go through `BACKENDS`. Update `ARCHITECTURE.md` §8 and `DESIGN.md` §A13.6.
3. `refactor(session)`: semantics, marker style, working-copy snapshots and marker length from the backend.
4. `refactor(session)`: the tool protocols of line origins (`origin.rs`) from the backend.
5. `refactor(session)`: `install` through the backend.
6. `refactor(app)`: the status bar names the repository by the backend's name, one catalogue key with a `$vcs` argument in every language.
7. `test(session)`: the conformance suite reaches its fixtures through a trait, one impl per backend; expectations that differ match on `RepoKind`, exhaustively.
8. `docs`: `PLAN.md` §1–§3, `ARCHITECTURE.md` § adding a backend; remove this file.
