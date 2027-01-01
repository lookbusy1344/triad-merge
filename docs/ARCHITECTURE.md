# triad — architecture

This file gives the layout of the code: what each crate does, its main types, and how a run moves through them. [SPEC.md](SPEC.md) sets the behaviour. [DESIGN.md](DESIGN.md) holds the reasons, the decisions and the measurements. This file cites it by section. AGENTS.md § Layout lists the directories.

## 1. Crates and layers

triad is a Cargo workspace of fourteen crates in six layers. Layer 0 holds the shared content limits and bounded reads. Layer 1 holds the engine and the VCS contract, which know nothing of the crates above them. Layer 5 at the top holds the binaries and the library for other applications, which connect all the parts. A crate uses only crates in lower layers (`DESIGN.md` §A13.7).

| Layer | Crate | Role | Depends on |
|---|---|---|---|
| 5 | `triad-merge` | The binaries `triad-merge` and `triad-merge-gui`. | `merge-cli`, `merge-app`, `merge-session`, `merge-config` |
| 5 | `triad-embed` | The library that opens the windows in the process of another GPUI application. | `merge-cli`, `merge-app`, `merge-session`, `merge-config`, `merge-core`, `merge-view` |
| 4 | `merge-cli` | The argument parser and all forms that run without a window. No GPUI. | `merge-session`, `merge-config`, `merge-syntax`, `merge-core`, `vcs`, `merge-content` |
| 4 | `merge-app` | The GPUI shell: windows, panes, toolbar, menus, keys. | `merge-session`, `merge-view`, `merge-language`, `merge-config`, `merge-syntax`, `merge-core`, `vcs`, `merge-content` |
| 3 | `merge-session` | The layer under both front ends: semantics, repository discovery, load, save, recovery, exit codes. | `merge-config`, `merge-syntax`, `vcs-git`, `vcs-jj`, `merge-core`, `vcs`, `merge-content` |
| 3 | `merge-view` | The view model: rows, scroll sync, navigation, status, origins. No GPUI. | `merge-syntax`, `merge-core`, `vcs` |
| 3 | `merge-language` | The language of the process, and the format of the Fluent messages of an application. No GPUI. | `merge-config`, `merge-core` |
| 2 | `merge-config` | The format of the config file, the settings, the key bindings. | `merge-core`, `merge-content` |
| 2 | `merge-syntax` | Languages, tree-sitter grammars, highlight spans, syntax boundaries for the merge. | `merge-core` |
| 2 | `vcs-git` | `Repository` over gix. | `vcs`, `merge-content` |
| 2 | `vcs-jj` | `Repository` over jj-lib, and the jj-native operations. | `vcs`, `merge-content` |
| 1 | `merge-core` | The engine: text decode, line diff, n-way alignment, resolution, undo, output. No I/O, no VCS, no UI. | none |
| 1 | `vcs` | The `Repository` trait and the types that both backends fill. | `merge-content` |
| 0 | `merge-content` | `ByteLimit`, `LimitError`, bounded file and stream reads, the digest of a listing token. | none |

Read the diagram from the top down. The binaries are at the top. The shared content limits are below the engine and the VCS contract. Each arrow points from a crate to a crate that it uses. The diagram shows the main uses. The table lists all dependencies.

```
5 binaries,            triad-merge, triad-embed
  library
                                 │
                    ┌────────────┴──────────────┐
                    ▼                           ▼
4 front ends    merge-app                   merge-cli
                    │                           │
                    ├───────────────────┬───────┘
                    ▼                   ▼
3 view model,   merge-view        merge-session
  session           │                   │
                    │              ┌────┴──────┬──────┐
                    ▼              ▼           ▼      ▼
2 grammars,     merge-syntax  merge-config  vcs-git vcs-jj
  config,           │              │           │      │
  backends          └──────┬───────┘           └───┬──┘
                           ▼                       ▼
1 engine,             merge-core                  vcs
  VCS contract
```

`merge-cli` and `merge-app` both use `merge-session`. Of the front ends, only `merge-app` uses `merge-view`. `merge-core` and `vcs` know nothing of each other.

The design has three boundaries:

- **No GUI below `merge-app`.** `merge-cli` never links GPUI, and thus `--headless`, `inspect` and their tests never link it (`DESIGN.md` §A2).
- **No backend choice below `merge-session`.** `merge-core` knows no VCS. `merge-view` takes only the plain types of `vcs` for line origins. `merge-session` is the only crate that opens a git or jj repository.
- **The core is the source of truth.** Each change to the result of a merge goes through `MergeDocument::apply` and comes back as patches. The editors show the text. They do not own it.

### 1.1 A run from start to end

1. The `main` of `triad-merge` loads the settings path. It calls `merge_cli::run` with the process arguments.
2. `merge_cli::args` parses them into an `Invocation`: `Window`, `Batch` or `ShowConfig`.
3. A `Batch` runs to completion in `merge-cli` over `merge-session`, and returns `Outcome::Exit(code)`.
4. `merge-cli` first settles a `Window` form. It finds the repository of the form (`RunRepository`) and chooses the semantics. For `resolve`, it also chooses the target. It returns `Outcome::Window(WindowForm)`. A bad input exits with 3 here, before a window shows.
5. `triad-merge` gives the `WindowForm` to `merge_app::run`. On Windows, the console binary starts `triad-merge-gui` with the same arguments and forwards its exit code (`DESIGN.md` §A4.13).
6. `merge_app::run` loads the inputs through `merge-session` (`form::load`), starts GPUI and opens the window. The process exits with the `ExitCode` that the window finishes with. A GPUI application that runs already calls `merge_app::open_form` in its place. It loads the same form off the UI thread, and gives the window, or a typed `FormError`.

The exit codes are those of spec §6.2. They are in `merge_session::ExitCode`: 0 resolved, 1 conflicts left, 2 cancelled, 3 error.

### 1.2 Shared content resources

`merge-content` holds `ByteLimit` and `LimitError`. `ByteLimit` is the maximum number of bytes that triad reads from one file, pipe or blob. `merge_content::digest` holds the digest of the token of a listing, which `vcs-jj` and `merge-session` share.

- `merge-config` parses `max-file-size-mib` into a `ByteLimit`.
- The front ends put the limit on `Discovery`, which the backends read. They also give it to the reads of plain files.
- `read_file` checks the length of the opened file. Then it reads through a bound one byte past the limit. `read` does the same for a pipe or for the output of a filter.
- The front ends keep the source error and show it through their usual error flow.
- The rename search in `merge-core` takes the size of its source cache as a number. `dir_diff` sets it to the limit.

## 2. `merge-core`

The engine. It changes decoded texts into aligned regions and holds the resolution of each region. It builds the result text, and does undo and redo. It reads no files, opens no repository and draws nothing. Thus it runs in the same way under the CLI, the GUI, the benchmarks and the property tests.

### 2.1 Text

`text::Text` is a decoded file that does not change: a `String` and its line starts, behind an `Arc`. Thus a clone costs a pointer. `Text::decode` reads a byte order mark, then UTF-16 without one, then UTF-8, then Windows-1252. It rejects binary input (spec §4.1). Lines end at `\n` and include it. A `\r` alone is an ordinary character. The `Encoding` stays with the text, so the output uses the same encoding.

### 2.2 Diff

`diff::diff_lines` diffs two `Text`s into `Hunk`s under a `DiffOptions`. The options are the algorithm, the whitespace, line-ending, blank-line and case rules, and `ignore-pattern` regexes (`pattern`). The options change only the key under which triad interns a line, never its bytes.

- `histogram` is a port of the histogram diff of git with the slider compaction of git. Thus conflicts occur where `git merge-file` puts them. With the indent heuristic of git, it serves the two-way diff, and the hunks are then those of `git diff --histogram`.
- `gix-imara-diff`, under the name `imara_diff`, serves `Myers` and `MyersMinimal`.
- `jj` wraps `jj_core::diff::ContentDiff` and `trivial_merge` for the semantics of jj (`DESIGN.md` §B2).

### 2.3 Alignment

`merge3` aligns the inputs of a merge. `Inputs` holds n sides and n − 1 bases in the sequence of jj. A three-way merge is left = side 0, base = base 0, right = side 1. Base 0 is the reference. All other inputs diff against it, and triad finds regions in its line coordinates. `merge3::align` returns `Vec<Region>`. Each region has one line range for each side and each base, and a `Kind`: `Unchanged`, `OneSide(i)`, `AllSame`, `WordMerged` or `Conflict`. The regions cover all inputs in sequence, with no gaps.

`Alignment` chooses the rules:

- `Semantics::Git` joins changes that overlap or touch, as `merge-file` does.
- `Semantics::Jj` makes each jj hunk a region.
- `Refine` splits shared lines from the ends of a conflict (`zdiff3` style) or more.
- `HunkLevel::Word` merges a conflict one word at a time, when all words resolve.

A caller with a grammar gives `boundaries::Boundaries` to keep refinement cuts out of syntax nodes (`DESIGN.md` §B5.8). `merge-core` itself knows no grammar. `merge3::moves` finds the blocks that a side moved.

### 2.4 The document

`document::MergeDocument` is the state of one merge session:

- the `Inputs`, labels, options and regions
- one `Resolution` for each region: `Auto`, `Pick(sources)`, `Lines(picked runs)`, `Edited` or `Unresolved`
- the result text in a `ropey::Rope`, which is the text of all regions in sequence
- the byte length and line count of each region in Fenwick trees (`lengths`, `region_lines`). Thus a lookup from offset to region, or back, costs O(log n).
- undo and redo stacks of steps

`MergeDocument::apply(Command) -> Result<Applied, CommandError>` is the only way to change it. `Command` is `Toggle`, `ToggleLines`, `SetLines`, `Clear`, `Pick`, `PickAll`, `PickFile`, `Edit(EditBatch)`, `Undo` or `Redo`. `Applied` holds the `TextPatch`es that change the old result into the new result, sorted and disjoint. It also tells if regions merged or split.

- A pick returns the patch that the editor must apply.
- A typed edit is already in the editor. It returns only the line-ending corrections.
- `output()` gives `Output::Resolved(text)` or `Output::Conflicted(text with markers)`.
- `markers` writes and reads the marker styles of git and jj.

Typed edits that cross region boundaries merge regions. `Edited` marks text that is only in the result. `suggest` offers resolutions that the user can choose from the menu of a region. The core never applies them itself.

### 2.5 Two-way diff

`diff2` is the two-way version. `regions(left, right)` gives `Region2`s of `Kind2`. `DiffDocument` holds two editable buffers with their regions and undo.

`Recompute`, `Marking` and `Patching` are snapshots of both texts. They are O(1) rope clones. The jobs that are active on a side share its flattened `Text`. They calculate regions, intra-line marks and a patch outside the UI thread. Each result holds the version that it is for. `diff2::moves` finds moved blocks. `patch` prints regions as a unified patch in the style of `git diff`.

### 2.6 Other modules

- `journal`: the format of the recovery journal. It is JSON Lines: a header (input hashes, options), then one `Command` on each line. A restore replays them.
- `edit`: `TextPatch` and `EditBatch`. The merge result and the diff buffers share them.
- `index`: the newtypes `RegionIx`, `Line`, `ByteOffset`. Thus code with arguments in the wrong sequence does not compile (`DESIGN.md` §A13.1).
- `line_map`: the new position of old lines after a reload from disk, to keep the caret.
- `earlier`: for `resolve --reuse`, the conflict regions in which an earlier version of the conflict was resolved, and the lines of each resolution.
- `inherited`: the conflict regions that a commit gets from the conflict of a parent. The bands and the ruler of the merge window mark them.
- `rename`: rename and copy detection by content, as the git backend of jj does it.
- `unusual`: characters that draw as nothing or as a plain space.
- `lookalike`: the characters that Unicode's `confusables.txt` maps to printable ASCII, with their prototypes and names (`lookalike/table.rs`, from `script/gen-lookalikes`). `in_line` gives the lookalikes of a line to mark, after the word rule (`DESIGN.md` §A6.8). `in_window` gives those of a window of a long line, from the parts of the rule that it touches.
- `testing` (feature): a seeded generator of large triples for benchmarks and app measurement.

## 3. `vcs`

The contract between triad and a version control system. It holds the `Repository` trait and the types that both backends fill. It uses only `camino` and `thiserror`.

The types follow the model of jj (spec §1.2). A `Conflict` has n `sides` and n − 1 `bases`. Each is a `ConflictTerm` with an optional label (`Term`) and `TermContent`. git fills the same types with two sides and one base. If only one VCS records a fact, the fact is an optional field, never a second code path in the front ends.

`Repository` (object-safe, `Send`) groups its methods by job:

- **Identity:** `kind() -> RepoKind`, `root()`.
- **Tree reads:** `file_at(path, &RevSpec)`, `entry_at`, `tree(rev) -> Box<dyn Tree>`, `working_tree()`, `changed_paths(rev)`, `default_parent(path)`. Also `pin(rev)` and `default_base()`, which resolve a revision one time to a `Pinned` name and `RevSpec`.
- **Conflicts:** `conflicts()` lists the paths with conflicts. `read_conflict(path)` gives the terms. `recorded(path)`. `conflict_style()` reads the marker style of the user.
- **Line origins** (spec §7.3): `annotate(path, commit) -> Annotation`, `describe(commit) -> LineOrigin`, `merge_candidates()`, `copy_candidates()`, `working_copy_id()`, `index_base()`, `commits(revset)`, `merge_base`, `parents(commit)`. Each backend tells which commits an input can come from. `merge-session` matches them by content.
- **File history** (spec §6.1): `last_changes(path)` gives the latest commits that changed a file, `name_of(commit)` gives the shortest name of one commit in the syntax of the VCS, and `before(commit)` gives the revision that a commit changed. `diff --last-change` uses them.
- **Writes:** `snapshot()` takes the working copy in. `record_save(path, resolved)` records a save. `conflict_save(path)` returns an optional shared `ConflictSave`, which keeps the conflict that a resolved save removes. `refresh()` reads at the newest state after it saves.
- **Order of the writes:** a backend can hold a `WriteQueue` of the host. Each write waits for its turn there, before it takes a lock of the VCS and reads its targets. `merge_session::repository::Discovery` carries the queue to each repository that a run opens.

`RevSpec` names a revision as the user typed it. It is one commit by ID, or more than one by ID as a merge in a set sequence (`Merge`, only for jj). `CommitId` wraps a hex ID. `VcsError` covers a missing repository, a path outside it, paths that are not UTF-8, a missing working copy, and `Backend { context, source }` for all errors that the library returns.

`vcs::split` holds the model of `split` that both backends share: `SplitRequest`, the `Item` of each change, the choices (`choose`, `assign_lines`), the listing (`describe`), the text of a file with a part of its changes (`text_with`) and `SplitError`. A backend lists the changes and writes the trees and commits: `JjRepository::split` in its jj-native API, and `GitRepository::split` (`vcs-git::split`), which divides the working tree against `HEAD` through a snapshot commit. `merge_session::jj_native::split` chooses the backend from the repository.

`merge-session` chooses the backend through its registry, `backend::BACKENDS` (§8.1, `DESIGN.md` §A13.6).

A jj-native feature is a feature that git cannot have. It is not part of the trait. It is in the own API of `vcs-jj`, and the front ends get to it through `merge-session` (§4.2).

## 4. The backends: `vcs-git` and `vcs-jj`

Both get to their VCS only through its library, never through its executable. gix has an exact pin to the version that jj-lib uses, so the build holds one copy (`DESIGN.md` §A3). `script/check-workspace` enforces this.

Each backend reads and writes the content of a repository through the abstractions of its library. §4.4 lists the exceptions.

### 4.1 `vcs-git`

`GitRepository` wraps a `gix::Repository`. `discover` searches up from a path. `open` takes a root.

- **Conflicts** come from the index. `read_conflict` reads stages 1–3 of a path. It labels them from the operation in which git stopped (merge, rebase, cherry-pick, revert). `merge_candidates` also reports this operation.
- **Origins** use the `blame` of gix.
- **Saves:**
  - `snapshot` does nothing, because git takes the working tree in only at `git add`.
  - `record_save` stages a resolved file through the clean filters of git, as `git add` does.
  - `conflict_save` keeps the original index entries without their blob contents. The session shares that record across saves.
  - Its resolved saves update stage 0. Its saves with markers restore the original stages. Both use a new repository and the index lock.
- **Selections** (`select`, `DESIGN.md` §H9). These are the own API of git, outside the trait.
  - `selectable(action, paths)` lists the paths for which `stage`, `unstage` or `discard` has a change, through the status of gix.
  - `BoundedComparison` takes a worktree file past the size limit as changed, without a read. The exception is a file with the length that the index recorded.
  - `Changes::versions` gives the two versions of a path, through the filters of git, or the reason that it is not included.
  - `IndexSave` writes a selection into the index in one locked write. It refuses when a different program changed one of its entries. `IndexSave::hold` does the same check and keeps the index locked while `discard` writes files.
  - `GitRepository::fill_lock` writes each index of `resolve`, `stage`, `unstage` and `split`. First it compares each file from the second of the old index with its entry. If the content is different and the size and times are the same, it sets the size of the entry to 0. git then compares the content, as after `git add`.
- `tool_config` writes the `mergetool` and `difftool` entries of spec §7.1 into a git config file.
- `testing` (feature) builds repositories in temporary directories through gix. It builds repositories with conflicts through `gix-merge`. The product never merges trees.

### 4.2 `vcs-jj`

`JjRepository` holds a jj-lib `ReadonlyRepo` at the single head operation of the workspace, the workspace name and root, and the jj config that its snapshots read. If there is more than one head operation, a load first merges them with `RepoLoader::load_at_head`, as each jj command does.

- **Conflicts** are the merged tree value of the working-copy commit. Its adds are the sides and its removes are the bases, in the sequence of jj. Thus an n-sided conflict gets to the core whole.
- **Saves:**
  - `snapshot` and `record_save` take a working-copy snapshot as jj-cli does. In a colocated workspace, they first import a moved git `HEAD`.
  - `record_save` is an ordinary operation that `jj undo` reverts.
  - `conflict_save` keeps the conflict of the working-copy commit. Thus a save with markers after a resolved save of the same merge puts the conflict back. `refresh` reads the head operation after such a save.
- `config` makes the layers of the jj config as jj-cli 0.48 does: defaults, system, user or `JJ_CONFIG`, repository and workspace secure config, `JJ_*` overrides. It resolves `--when` scopes. Snapshots obey the ignore and track rules of the user. `merge_settings` reads `merge.same-change` and `merge.hunk-level` (`DESIGN.md` §A13.6, §B3).
- `tool_config` writes the merge and diff tool entries through the config layer of jj-lib.
- `prefix` finds the shortest prefixes that name a change or commit. It looks first in the commits of `revsets.short-prefixes`, as `jj log` highlights them. Revision arguments resolve through the same context (`DESIGN.md` §I1).

The jj-native API (`DESIGN.md` part I) is on `JjRepository`, outside the trait:

- `native`: `stack(revset)` lists the commits with conflicts and their paths. `conflict_at` and `parent_conflicts_at` read a conflict in a commit. `write_conflict` writes a resolution into a commit in one transaction and rebases its descendants. `CommitEffect` reports what a write does to each descendant, for the preview of the stack window.
- `history`: the versions of a file in the working-copy commit through the operation log, each with the version that it replaced. `version_content` gives the text of a version, with conflicts written with the markers of jj in the `Markers` style that the caller chooses. Also `working_copy_at(op)`.
- `converge`: the divergent changes of a repository, and the one commit that replaces the copies of a change.
- `evolog`: the versions of a change through the operations that rewrote it, and the earlier resolutions of a conflict among them.
- `interdiff`: an earlier version of a change, rebased onto the parents of the change, by revset or by commit ID (`interdiff_of`), as `jj interdiff` builds it. It gives the paths that are different and what each side holds, with conflicts written with the markers of jj. `interdiff_conflict` gives the conflict on the old side as terms. `changes_of` compares a commit with its parents in the same form.
- `absorb`: the hunks of the working copy against its parents, each with the ancestor that it goes into, and the moves that the user chose.
- `split`: the changes of the working copy against its parents, hunks and whole paths, written into new commits under `@` or beside it. In jj it is the routing of `absorb` with no existing commits and no annotation (`DESIGN.md` §I8).
- `parts`: the changes of a commit, and the write of the part that the user selected, in one operation. The part goes to another commit, as `jj squash --from --into -i` moves it, or the rest goes away, as with `jj restore -i`. The write stops if the commit or its parents have different content now.
- `undo`: the undo of the last absorb or split that triad wrote, as `jj undo` writes it. `undo_operation` does the same for an operation by its ID, if it is the last one.
- `describe`: `describe_commit` gives a commit a new description, and `commit_working_copy` commits `@`, as `jj describe` and `jj commit` do. `commit_working_copy_to` also moves a bookmark forward to the commit, in the same operation. The caller gives the description that it read. If the commit has a different one now, the call writes nothing. No window of triad uses them. They are for a host.

Each write follows the sequence of jj: snapshot, rewrite in one transaction, rebase descendants, check out a moved working-copy commit.

`testing` (feature) builds jj repositories through jj-lib, in the default (colocated) layout if a test does not name a different layout. It sets `skip-sync` of the vendored `jj-local-util`, so that jj-lib does not flush its writes to disk (`DESIGN.md` §A13.5). `examples/` generate the jj oracle corpora from jj-lib and from the CLI of jj (`DESIGN.md` §B5.2, §I5).

### 4.3 How to add a backend

Use these steps to add a backend for a VCS with an in-process library, such as Mercurial or Sapling:

1. Make a crate `crates/vcs-<name>` that implements `vcs::Repository` and `vcs::Tree` over the library. Give it a `testing` feature that builds repositories of that VCS. The workspace takes it from `crates/*`.
   - Add the crate to `[workspace.dependencies]` in the root `Cargo.toml`.
   - Add it as a dependency of `merge-session`.
   - Add it as a dev-dependency of each crate with tests that build repositories of this VCS.
   - Check the VCS library and its dependencies with `cargo deny check`. Then run `cargo audit`. Both checks must pass.
2. Add a variant of `vcs::RepoKind`.
3. Add a module in `merge-session/src/backend/` that implements `Backend`.
   - Add the new backend to `backend::BACKENDS` at its position in the discovery sequence.
   - Add a match arm in `backend::of`.
   - Add the new kind to `every_kind` in the registry test. This test checks that the registry and `backend::of` agree.
4. If the VCS reads its own config files, add its config.
   - Add the environment variables that locate the files to `env::Env`.
   - Add the config that `Backend::open` reads to `repository::Discovery`.
5. Add the new crate to the backend list in `script/check-workspace`. The script restricts other crates to dev-dependencies on the backends. `merge-session` can use them as regular dependencies.
6. Implement the conformance suite's `Fixture` trait for the new crate's test fixture.
   - Add the fixture to `suite!`.
   - Add a match arm to each check that matches on `RepoKind`.
7. Add an `install` flag to the `merge-cli` arguments, next to `--jj` and `--git`.
   - Add the VCS to the message for `VcsError::NotARepository`.
8. Document the backend in the spec, user guide and architecture.
   - Add the VCS to spec §1.2.
   - Add the `install` flag and tool entries to spec §7.1.
   - Add the VCS commands to `docs/USER-GUIDE.md`.
   - Add the crate to the table in §1 of this file.
   - Add a section for the crate in §4 of this file.

The compiler names each match that the new variant gets to. The status bar takes the name of the backend, and `install` writes through the backend, so neither must change. The jj-native features stay for jj only (spec §1.2).

### 4.4 Direct access to `.jj` and `.git`

The libraries own the layout of `.jj` and `.git`. A path or parser that triad writes itself can get their rules wrong: encoding, canonical paths, linked work trees, secondary workspaces, locks. It can also become out of date when jj or git changes. triad names an entry in either directory only where the library has no way to do the job. This is the full list. `AGENTS.md` § jj first, git parity holds the rule for additions to it.

| Where | What it touches | Why the library cannot do it | What keeps it correct |
|---|---|---|---|
| `Backend::is_root`, `JjRepository::discover` | If `.jj` or `.git` exists. Reads nothing in them. | The nearest repository of either kind wins, so one walk up the tree looks for both. The workspace loader of jj-lib takes a root and does not search for one. | jj-lib or gix then opens what the walk found. |
| `vcs_jj::config`: `secure_paths`, `read_id` | Reads `config-id` and `config.toml` in the repository directory, and `workspace-config-id` and `workspace-config.toml` in `.jj`. Writes nothing. | The `SecureConfig` of jj-lib migrates and writes files while it looks. A read of the merge settings must not change the repository. | The workspace loader gives the repository directory. An ID passes the same check as in jj-lib, and jj-lib parses the config. |
| `vcs_jj::config`: `base_ignores` | Names `info/exclude` in the git directory. jj-lib reads it. | jj-lib chains the ignore files that it gets, and finds none itself. | jj-lib gives the git directory, and the path is the path that jj-cli uses. |
| `vcs_jj`: `lock_git_import_export` | Creates and locks `git_import_export.lock` in the repository directory. | jj-lib has the lock type but not the name of the file. The name is in `jj-frontend`, behind a `WorkspaceEnvironment` that triad does not build. | The name is the name that jj uses. With a different name, triad and jj do not exclude each other. jj-lib gives the directory and takes the lock. |

`info/exclude` follows jj where jj and git are different. Consider a repository initialised in a linked git work tree. jj 0.48 reads the own git directory of the work tree, and git reads the common one. Thus jj tracks files that git excludes. If a snapshot followed git, it would drop those files from the change that jj records.

One read goes around a jj-lib abstraction without a file name. `read_blob` reads a git-backed file through the gix repository that jj-lib gives. It first checks the size in the header of the object. The read of jj-lib holds the whole object before it returns. Thus a file past `ByteLimit` would already be in memory.

`jj-upgrade.md` §5 checks each copy of the behaviour of jj against the new release.

## 5. `merge-syntax`

Languages and their tree-sitter grammars, for two users: syntax colours in the top panes and editors, and syntax boundaries in the merge. tree-sitter stops here. No crate below it links a grammar, and it has no UI.

### 5.1 Languages

`language::Language` lists the supported languages and maps each to its grammar. The inputs of a merge tool frequently have temporary names such as `BASE_1234.rs`. Thus the caller lists all names that it knows, best first: the inputs, the output, then the `--title` path. The first whole name or extension that triad knows wins. If there is none, a `#!` line decides. If there is no such line, the language is plain text (`DESIGN.md` §F5).

### 5.2 Highlights

`syntax::Grammar` wraps a tree-sitter language with its highlight and injection queries. A tree-sitter tree costs about 90 bytes for each byte of text. Thus a whole 100k-line input does not fit the memory target. `syntax::highlight` parses the text in chunks of about `CHUNK_LINES` lines, each cut before a top-level line. It keeps only the spans: `LineSpans`, one list of `Span`s for each line. A span keeps all captures over it, outermost first, so that the theme can use an outer colour if necessary. Injections parse one level deep: Rust macro bodies as Rust, HTML scripts as JavaScript.

`chunk_starts`, `cut` and `highlight_lines` serve `merge-view::chunks`, which parses the chunks on the screen when they are necessary (§7). A cut can fall inside a block comment or a multi-line string. `clean_starts` checks the cuts in one pass and removes each cut that a node crosses (`DESIGN.md` §F4). `checked_starts` also gives the first cut that it keeps without proof. `SharedCheck` holds the check of the cuts of an input, which its clones share.

### 5.3 Prose

`Language::is_prose` names Markdown and HTML. The lookalike marks use it (§7.3).

### 5.4 Boundaries

`boundaries::SyntaxBoundaries` implements `merge_core::boundaries::Boundaries`. For each region, it parses a window from the top-level line at or before the region to the next top-level line after it, never the whole file. Refinement and the word merge then do not cut a syntax node (`DESIGN.md` §B5.8). If the window is larger than `MAX_WINDOW_LINES`, or a parse error crosses the region, all cuts are permitted. Thus a bad parse never stops a merge.

## 6. `merge-config`

The config file and its content: its format, the settings, the key bindings, and the names of their values. It reads files, but it writes only the template. It opens no repository and parses no command line. `script/check-workspace` lets it use only `merge-core`.

- **`config`** parses the format (`DESIGN.md` §E3.1–3.2): `key = value` lines, `#` comments, and `config-file` includes, which it reads in place. It returns `Parsed`: the `Entry`s in sequence and the `ConfigError`s. It does not know the keys. File access goes through a `Files` trait (`Disk` in the product), so tests run on files in memory.
- **`settings`** knows the keys. `Settings` is one struct of all settings: merge options, diff options, colours (`Themed<Colour>` for light and dark), fonts, wrap, layout, scrollbars, the revision ID kind, the UI language, window size and the key bindings.
  - `load(path) -> Loaded` reads a file into `Settings` and a list of `SettingsError`s. It reports and skips a bad line. A bad line is never fatal. `merge-app` shows the list in its settings banner.
  - `render` prints the settings in the form of the file, for `--show-config`.
  - `template` writes a default file with comments, for Settings….
- **`keybind`** parses `keybind` lines into `KeyBindings`: `Chord`s of `Modifier`s and a key, for each `Platform`, bound to `KeyAction`s. It knows no GUI. `merge-app::keys` changes the bindings into the bindings of GPUI (`DESIGN.md` §E9).
- **`named`** gives each enum that a setting or flag names its kebab-case name and help text, through strum derives. The parsers of the config file and the key bindings, and the clap setup of `merge-cli`, use `Named::names` and `Named::help`. Thus no list of names can miss a variant.

A command-line flag overrides the config file for one run. Under the semantics of jj, `merge.same-change` and `merge.hunk-level` start from the jj config of the user. A triad setting or flag overrides each (`merge-session::jj_config`, `DESIGN.md` §B3).

## 7. `merge-view`

The view model: all that the windows calculate other than the drawing. It changes a `MergeDocument` or a `DiffDocument` into rows, positions, marks, labels and counts. It is pure Rust with no GPUI, so its logic runs under plain unit tests.

### 7.1 The merge window

- **`rows`**: `RowMap` aligns the top panes. Each region takes as many rows as its longest visible pane. Shorter panes get filler rows at the end of the region. `PaneSet` tells which inputs show, and which sides are collapsed to a strip. `PaneSet::columns` gives the panes and the strips in order. `RowIx` indexes rows. `RowMap` keeps a Fenwick tree of row counts, so the rows of a region cost O(log n).
- **`heights`** maps items to display rows when lines wrap or regions fold. Scroll sync and jumps operate in item positions. Panes scroll by display rows.
- **`scroll`**: `ScrollSync` keeps the top panes and the result in step. Each pane has an anchor: a content position at the middle of its view, which moves to the edge near the top or the end. Anchors align by region, and by the fraction of the distance through it. A point 40 % through the rows of a region meets the point 40 % through its result lines and placeholder rows.
- **`left_edge`**: `LeftEdge` holds the text of a pane at its left edge until a wheel move is clearly sideways. The top panes and all editors use it.
- **`nav`**: next, previous, first and last region of a `Target`: `Difference` or `Unresolved`. Navigation stops at the ends. It never wraps. `held_region` resolves the caret and a stored `Pin` to a valid region after an undo or a new alignment (`DESIGN.md` §A13.2).
- **`marks`**, **`ruler`**, **`placeholder`**, **`merge_fold`**: the gutter label and tone of each region, the marks of the overview ruler, the hatched row for an empty region in the result, and folded unchanged regions.
- **`cancelled`**: the sides that jj cancels in each conflict of a merge with more than two sides. `marks::input_look` shows them as sides that did not change.
- **`status`**: `Status` counts conflicts, unresolved regions and differences for the status bar. `pane_headings` and `result_heading` give the titles of the panes.
- **`origin`**: line origins for each row and each result line, the gutter label at the start of each run, and the hover text.
- **`local_time`**: `LocalOffset` shows a `vcs::Timestamp` as `jj log` does, for all windows.
- **`moves`**, **`line_pick`**, **`selection`**, **`search`**: the ends of moved blocks, the lines that a press picks, the selection in a read-only pane, and literal search over all visible inputs with Aho-Corasick.

### 7.2 The diff window

`diff` gives the two-way window its bands, pieces, spacer rows, ends of moved blocks and navigation over a `DiffDocument`. `fold` collapses unchanged regions, and keeps `context` lines next to each change. `unified` builds the text of the read-only unified view, with the line numbers of both sides.

### 7.3 Support for the drawing

- **`chunks`**: `ChunkedSpans` schedules syntax parses for the top panes. A row on the screen asks for its line, and that queues its chunk and the chunks next to it. `next_parse` gives the queued chunk nearest the focus, while fewer than `Limits::in_flight` parses run. A maximum of `Limits::cached` chunks keep their spans. The window runs the parses on the background executor of GPUI.
- **`lookalikes`**: `Marking` gives the lookalike characters of one line to mark. It marks letters in each text and punctuation only in code, its comments and strings included.
- **`highlight`**: intra-line character highlights for each region, in a small LRU cache. The cache stays valid after edits that keep the regions.
- **`runs`**: the text of a cell as styled runs: syntax colours, with highlights and search matches over them. The style type is generic, so no GPUI type gets in.
- **`long_lines`**: the columns of the long lines of an input, and the part of one that a top pane draws.
- **`tabs`**: a line as it draws outside an editor: tabs to stops, invisible characters as badges, visible whitespace as symbols.
- **`blink`**: the blink state after a jump. The window owns the timers.
- **`spacer`**: `LineSpacer` gives the spacer rows above one buffer line, which make a pane level with the others. `RegionSpacer` gives one, with the region that it makes level. Both windows give them to the editor.

## 8. `merge-session`

The layer under both front ends. It owns all that a merge does outside the engine and outside the UI: which semantics apply, which repository a run uses, how inputs load, how output saves, how the journal keeps work through a crash, and what each exit means. It has no GUI and no argument parser.

### 8.1 Forms and the repository

`invocation::Window` lists the forms that open a window: `OpenDialog`, `Merge`, `Diff`, `DiffDirs`, `DiffChanges`, `DiffNative`, `Edit`, `Resolve`, `Stack`, `History`, `Absorb`. `merge-cli` fills them. `merge-app` matches on them. `WindowForm` holds one of them with its settings, settings errors, working directory and repository.

`repository::RunRepository` is the one repository of a run. It holds the directories where the repository can be, in sequence. It opens the first match at the first use. The semantics, the marker style, `resolve`, the origins and the saves all read the same open repository.

- `native::nearest_repo` finds the nearest directory that a backend accepts as a repository root, in the sequence of `backend::BACKENDS`: the `.jj` directory of jj before the `.git` entry of git. If git cannot open a `.git`, the result is `NotARepository`. triad never climbs to an outer repository.
- A `Handoff` gives the repository to a second window, such as from the stack window to a merge window.
- `repository::Discovery` is how a run finds its repositories. A front end builds it one time from the `Env` of the run (`Discovery::from_env`). All repositories of the run come from its constructors, the later repositories of the windows included. Thus the snapshots, writes and revsets of jj read the jj config of the user. `RunRepository::discovery` gives it to the next window.

`backend` is the registry of backends. `Backend` is what the session asks of a VCS before and around an open repository:

- if a directory is a repository root, and if the search for one opens it to confirm it
- how to open it
- the name of its data directory, which the directory diff skips
- if a merge there uses only the semantics of jj
- if a save makes a snapshot of the working copy
- the marker length at which the VCS reads markers back
- the tool protocols that line origins follow: where a merge tool call names the file (`MergeToolFile`), and how the sides of a diff tool find their commits (`DiffToolSides`)
- the location of the user config file of the VCS, and how to write the triad tool entries to it

`Git` and `Jj` implement it, each in its own module. `backend::of(RepoKind)` is the only match on `RepoKind` that chooses behaviour.

`diff_tool` holds the file rules of the two-way diff. `read_pair` reads the sides of `diff LEFT RIGHT`, and opens the working-copy file for the right-side copy of jj (spec §7.1). `read_pair_from` decodes the bytes of a side that the caller already read, such as a pipe. `save` writes the sides of a diff window and makes a snapshot of the jj working copy. `diff_session::DiffSession` is one open two-way diff: the `DiffDocument`, the file and encoding of each side, its unsaved edits and its own writes (`own_writes`), and the saves that write it. The diff window drives it.

`edit` holds the rules of `edit LEFT RIGHT OUTPUT`, the diff editor of jj (`DESIGN.md` §H3).

- `load` builds the `MergeDocument` whose base and left are LEFT, with `Purpose::Selection`. It also builds the `Target`: both `Version`s of the path, and OUTPUT. `Destination::Selection` writes OUTPUT as a file, a link or nothing.
- `title` and `journal_name` take the path of the file from the temporary directory of jj.

Both front ends then drive it as a merge.

### 8.2 Choice of the merge rules

`semantics::choose` chooses `Semantics::Git` or `Semantics::Jj`. In a repository whose backend uses only the semantics of jj, that is the jj repository, a merge uses them. A git merge there is an error (`DESIGN.md` §B3).

- `jj_config` maps `merge.same-change` and `merge.hunk-level` of jj onto the options of the engine.
- `choose_marker_style` reads the conflict style that the config of the repository sets, under the semantics of git.
- `apply_semantics` runs both and sets the result in the `MergeOptions` of a form. This is the one step that each front-end form takes.
- `MergeRules` holds the settings and environment of the run. Resolve in a diff window takes the same step from them.
- `language` names the grammar for syntax boundaries.

### 8.3 Load

- `load` reads the files of a merge into `Inputs` and builds the `MergeDocument`.
- `resolve::load` reads a conflict for `resolve`, from the repository through `read_conflict`. If there is none, it reads the conflict markers of the file (`merge_core::markers`). `load_at_commit` reads one in a different jj commit for the stack window.
- `load_resolved` merges a conflict that jj stores, in a commit, in the old side of an interdiff or in a revision. It merges it with the resolutions that a later version or a given text holds, through `merge_core::earlier`. `load_stored` reads only the conflict of a commit. Both supply the read-only merge that a diff with conflicts opens as (spec §7.5.4).
- `native` loads the inputs of `diff PATH`: the working-copy file and its parent revision, or the version of a jj operation. It also loads one history version against the version that it replaced (`load_version`). It lists changed files for `diff [--rev]` and `diff --since`. `unchanged_since` finds the evolog versions with no file different from the current version.
- `dir_diff` lists the files that are different between two directories.
- `image` finds an image file by its signature.
- `edit_tree` is `edit` on three directories (`DESIGN.md` §H7). `Tree::read` pairs the trees into entries, each an `edit::Target`. `document` opens one. `write` puts the selection into OUTPUT. `replay::apply_tree_file` applies a command file to it.
- `git_select` is `stage`, `unstage` and `discard` of git (`DESIGN.md` §H9). `open` copies the versions of each changed path from `vcs_git::select` into two trees. It gives an `edit_tree::Tree` whose `Sink` is the index or the working tree. `Selection` also gives the token of `--listed-at`, and holds the commands of a proposal.
- `commit_select` is the selection in a jj commit (spec §7.5.8). `open` copies the versions of each changed path from `JjRepository::parts` into two trees. The `Sink` of its `edit_tree::Tree` writes the selection into the commits.
- `repo_path` finds the path in the repository that an argument of `stage`, `split` or `absorb` names. It does not follow a symbolic link below the root.
- `origin` finds the commit that gives the line origins of each input. This is a commit whose file holds the exact bytes of the input. For the working copy, it is its parent, by a line diff (`DESIGN.md` §C3). `carry` moves an annotation onto an edited text.

### 8.4 Save and end

`session::Session` holds the state of one merge window below the UI: the `MergeDocument`, its `Recovery`, the `SaveTarget`, if a save runs, and the outcome of the last save.

- A save becomes a `SaveJob` with no borrow of the session. The window runs it on a background thread. `Session::saved` takes back the result.
- A commit save shows a preview of that job. The session stays locked through the confirmation and the write. `Session::cancel_save` returns its journal and unlocks the session when the user continues to edit.
- `Session::read_only` builds a session with no recovery. It refuses all commands and saves with `ReadOnly`, and closes immediately.
- `Session::finish` ends the session, which then takes no command or save. It gives the last write or removal of the journal to a `JournalEnd`. The window runs it on a background thread before it exits.

`ending` decides each step of Save, Save & Exit and Close as pure functions. They take what the window knows and return a `Next`, which tells what to ask, write or finish. The window asks the questions. Thus the decision table stays under unit tests, and the GPUI code stays thin.

`resolve::Destination` tells where a result goes: a file, with the VCS conflict that a save records if there is one, or the conflict of a jj commit (`InCommit`). `EncodedOutput` encodes the result. `save` writes a file atomically and then records it, or gives the bytes to the commit. `io::write_atomic` writes a temporary file next to the target, syncs it and renames it over the target. `SaveError` tells which part failed and if triad wrote something.

### 8.5 Recovery

`recovery::Recovery` builds the writes of the journal, which share its commands through `Arc`. The front end runs each write, its encoding and its sync on a background thread, because a sync on macOS costs about 4 ms.

- `Locator` claims the journal for the session, through a lock file next to it. It finds an earlier journal for the same inputs. A session that cannot claim the journal keeps none (`Off`).
- A private `Gate` puts writes and removals in sequence across journal generations, with one lock (`DESIGN.md` §A13.4).
- `replay` applies a file of commands for `--headless --commands`, in the encoding of the journal.

### 8.6 Other services

- `install` writes tool entries through the backend. `Backend::user_config` names the file, and `Backend::install` writes it, through the `tool_config` of the backend crate.
- `jj_native` opens the jj repository for `stack`, `history`, `evolog`, `absorb` and `converge`, and refuses a git repository. It reads the earlier resolutions of a conflict.
- `converge_report` writes the text that `converge` prints. The other jj-native reports share its lines for descendants and times.
- `converge_json` builds the JSON of `converge`. The command line prints it for `--json`. The converge window prints one line of it for a write under `--review --json`.
- `route_json` builds the JSON of `split` and `absorb`. The command line prints it for `--json`. The windows print one line of it for each write and Undo under `--review --json`.
- `stamp` makes a fingerprint of OUTPUT, so that the window can tell if a different program changed it.
- `env` captures the environment variables that locate the config of git, jj and triad.

## 9. `merge-cli`

The command line and all forms that run without a window. It is a library with no GUI dependency, so its tests run without GPUI.

- **`args`** parses the command line of spec §6.1 with the derive API of clap into an `Invocation`:
  - `Window(merge_session::invocation::Window)`
  - `Batch`: `Headless`, `Edit` (headless), `Resolve` (headless), `Inspect`, `DiffInspect`, `ChangesInspect`, `Install`, or `Jj(JjBatch)` with `Stack`, `History`, `Evolog`, `Interdiff`, `Absorb`, `Split`, `Divergences` and `Converge`
  - `ShowConfig`

  `parse_with` takes the loaded `Settings`, so the default of a flag is the value of the config file. Flag names and values come from `merge-config::named`.
- **`lib`**: `run(args, settings_path, stdout, reader, stderr) -> Outcome` is the entry point. It loads the settings and parses. Then it runs a batch form to an `ExitCode`, or settles a window form (repository, semantics, `resolve` target) and returns `Outcome::Window(WindowForm)`. stdout and stderr are parameters, so the tests capture them. `Reader` tells if a terminal or a program reads stdout. A `--unified` patch goes to a terminal escaped, and to a program byte for byte. `headless` writes the automatic merge, with replayed commands, without a window. `resolve --reuse` matches earlier resolutions with `merge_core::earlier`.
- **`inspect`** prints the regions of a merge, of a conflict that `resolve` loads (`resolve_regions`), or of a two-way diff, as text, as the JSON of `docs/json-schema.md`, or as a unified patch.
- **`jj_native`** formats the reports of the jj-native batch forms as text or JSON. The JSON of `split` and `absorb` comes from `merge_session::route_json`.
- **`converge`** runs the batch forms of `converge`. The text comes from `merge_session::converge_report`, and the JSON from `merge_session::converge_json`.
- **`install`** names this program and reports what `merge_session::install` wrote.
- **`logging`** configures `tracing` to stderr and to a daily file in the platform cache directory. `TRIAD_LOG` filters both.
- **`forward`** is the part of a GUI start in the Windows console binary. It starts `triad-merge-gui`, waits, and gives its exit code.

Errors are `CliError`, which wraps the errors of `merge-session`. `run` prints one line and exits with 3.

## 10. `merge-app`

The GPUI shell: windows, panes, editors, toolbar, menus and keys. It draws what `merge-view` calculates. It sends the actions of the user to `merge-core` through `merge-session`. The editor comes from gpui-component, from the vendored, patched `gpui-base` (`DESIGN.md` §A6.1).

### 10.1 Entry

`run::run(WindowForm) -> ExitCode` sets the UI language and the offset for the times that it shows. It builds the window settings from `Settings`, loads the inputs, opens the window for the form, and runs the GPUI app until it finishes. For `resolve` without a path, `resolve_queue` opens each file with conflicts in sequence.

### 10.2 The merge window

`window::MergeWindow` (`DESIGN.md` §A6.2) keeps the methods of each job in a child module of `window`:

- `output`: the watch of OUTPUT
- `origins`: line origins
- `inputs`: input selection
- `measuring`: the measurement harness
- `scrolling`: scroll sync, wrap, folds
- `journal`: the recovery journal
- `save`: the save flow
- `search`: find

`window.rs` holds the type, its construction and its render. It holds the `Session`, the `RowMap`, the result editor (`Entity<EditorState>`), region bands, highlights, syntax state, scroll, status counts, ruler marks and the journal tasks. Its loop:

1. The user types in the result editor. The editor applies the edit immediately.
2. `recorder` changes the report of the editor into an `EditBatch`. `editor_sync` sends it as `Command::Edit` through the session to `MergeDocument::apply`.
3. A pick, undo or redo goes directly to `apply`.
4. `apply` returns patches. `editor_sync` applies them to the editor with the recorder muted. `patches` puts the caret in position.
5. If regions changed, the window builds its `RowMap`, bands and marks again from `merge-view`.
6. The command goes to the journal, which the background executor writes.

The top panes are rows, not editors. `pane_scroll`, `row_wrap` and `sideways` scroll and wrap them. `input_select` and `input_find` give them selection and search, which the search session of the result drives.

### 10.3 Other windows

- `diff_window`: the two-way diff, two editable panes over a `DiffDocument`. It calculates the regions again outside the UI thread, with a debounce. `unified_pane` is for the unified layout. `diff_window/resolving.rs` holds:
  - the conflict-marker banners, and Resolve, which opens a merge window over the diff as a `child_window::Child`
  - the `MergeSource` and `ConflictMerge` types, which tell where the stored conflicts of a diff come from. The history and evolog windows, `diff PATH`, `diff --since` and the `diff` list give them through `DiffSettings::merge`.
- `conflict_view`: opens the diffs of triad. If the conflict of a side opens as a merge (spec §7.5.4), it opens the merge window in place of the diff window. That window holds a `StandIn`, the diff that Show as diff puts in as the root view of the window. All other diffs open `diff_window`.
- `form`: loads the inputs of each `WindowForm` and opens its window in an application that runs (`open_form`). It does not exit the process.
- `run`: the process around a form: the platform start, the messages on stderr and the exit code.
- `closing`: what the close button of each window does (`on_close`), the same close on the request of another application (`request_close`), and the end of a window that something removes without a question (`on_removed`).
- `child_window`: a window that a window opens over itself and waits on, such as the merge window of Resolve over the diff. The `Finish` of the child runs on the parent, which then closes the child.
- `dir_window`, `stack_window`, `history_window`, `absorb_window`, `split_window`, `converge_window`, `whole_window`, `image_window`: tool windows. `whole_window` keeps or drops a path that `edit` offers whole. `image_window` shows two versions of an image, from `diff LEFT RIGHT` or the directory and evolog windows. `ImagePair::decode` decodes each side to one frame before the window opens, off the UI thread. The directory window lists two directories, the changes of the working copy, or the edits of a jj change since an earlier version (`diff --since`).
- `tree_window`: `edit` on three directories, and `stage`, `unstage` and `discard` of git (`git_start`), and the selection in a jj commit (`parts_start`). It holds a merge window for each file as a page (`window/page.rs`), and saves and closes for all of them. `file_list` is the list next to the panes.
- `route_view`: the changes of `@`, each sent to a target commit or kept in `@`. It holds a `file_list` with a dot for each change, and a `DiffWindow` in `Chrome::Embedded` for each file, which draws only its panes. It binds the digit keys and the change menus. `split_window` and `absorb_window` use it.
- `route_host`: the parts that `split_window` and `absorb_window` share round `route_view`. `Host` holds the window, its frame, the state of a job, the status line, the focus, the `Routing` of the last listing and the `NewCommits`. Each window keeps its request, its targets before the new commits, its own buttons and its footer. `route_host::take_window` makes a new routing view the root of an open window. The split window uses it for Absorb: The split window first lists the source for absorb with its choices, at the operation of its own listing. `Host::hand_over` then gives the report, the end of the run and the writes (`Written`, for Undo and the saved rows) to the absorb window. `absorb_window::Handed` carries the new commits and the placement.
- `new_commits`: the new commits of a routing window, each a target with a row and a description field. It adds a commit while a digit reaches it, removes the last one while it takes no change, and gives the reason a write is off.
- `evolog_window`: the versions of a jj change over the edits of the change since the selected version. A file opens in `diff_window` through the loader of `dir_window`.
- `converge_window`: the divergent changes of a repository, with the choices for the solution of one change. One dry run of all the changes gives the files. The window keeps the files that the user resolves or edits, and one operation writes them all.
- `version_files`: the file list that `evolog_window` and `converge_window` have under their commits. `FilesHost` gives it the two commits to compare, or one commit to compare with its parents. It lists off the UI thread and opens a file in `diff_window` or the merge window. A host can take the files that the user edits there.
- `tool_window` opens the tools under the `theme` setting and frames them. It gives the results of job and child-window tasks to the tool. It postpones a close until the tasks finish. `pick_list` draws the lists, and handles selection, keyboard navigation and scroll for the tools with one list.
- `open_dialog`, `about`, `prompt_view` (Linux alerts), `menu_bar` (menus in the window on Linux and Windows).
- `decorations`: the part of its frame that a window draws under client-side decorations on Linux. `Fit` makes each window larger by the space that the frame of gpui-component and a title bar take. Thus the content keeps the size at which the window opened. `plain_root` gives a dialog its title bar there. `open_dialog` and `about` use `plain_root`. The other windows draw their title bar on all platforms (`menu_bar::title_bar`) and hold a `Fit`.

### 10.4 Shared parts

- Chrome: `toolbar`, `menu_button`, `button`, `tooltip`, `id_chip` (a change, commit or operation ID), `status_bar`, `alert`, `settings_banner`, `elevation`, `corners`, after the components of Zed and `docs/STYLE.md`.
- Panes: `ruler`, `scrollbars`, `wrap`, `origin_column`, `move_pill`, `blink`, `go_to_line`, `tones` (region colours from the settings). `editor_sync` configures the common editor controls, and loads text again with the edit recorder muted. `spacer_rows` changes alignment gaps and fold placeholders into editor spacer rows. It refreshes the display map before the viewport is restored.
- Syntax: `syntax` and `editor_syntax` colour the top panes and editors, and parse outside the UI thread. `syntax_colours` adjusts the light theme for contrast.
- Lookalikes: `EditorFrames` gives an editor the frames of the lines near its viewport, and names a mark in the hover. `text_frames` paints the marks of the top panes.
- Files: `file_watch` owns the OS watcher on a background worker. It follows file symlinks: it watches each link and target directory, and updates subscriptions after a link changes. `output_watch` stamps merge output, to find changes that a different program makes. `merge_session::diff_session` tells the own writes of the diff window from other writes.
- Text: `strings` holds each string that a window shows. Each is a Fluent message from `locales/`. `i18n` holds the catalogues, and `merge-language` formats the messages. `error_text` names each error in the language of the run. `load_error::LoadError` takes the failed background load of a window to the UI thread.
- `keys` changes the `KeyBindings` of `merge-config` into the bindings of GPUI.
- `choice`: the ways to fill a region from the two sides, for the right-click menu of the result pane.
- `recovery`: the tasks that write the recovery journal of a window on the background executor. `MergeWindow` and `TreeWindow` share the `Journaled` part.
- `settings_file`: Settings… opens the config file in the default editor. If the file is missing, it first writes the template.
- `assets` and `logo`: the icons and the logo, in the tones that are easy to read on the theme.
- `measure`: `TRIAD_MEASURE=<mode>` makes the merge window or the diff window drive itself and report frame times (`DESIGN.md` §A6.7). `diff_window/measuring.rs` drives the diff window.

### 10.5 Threads

The UI thread never waits for the disk, a repository or a parse. Saves, journal writes, line-origin lookups, syntax parses, search and diff calculation run on the background executor of GPUI, over cheap clones (`Text` and `Rope` share their buffers). A result holds the generation in which it started. A result from an older generation is dropped.

## 11. `triad-merge`

The binaries. The crate holds no logic.

- `main.rs` (`triad-merge`): starts the log, finds the settings path, and calls `merge_cli::run`. On `Outcome::Window`, it calls `merge_app::run`. On Windows, it starts `triad-merge-gui` next to it and forwards the exit code. Thus the console process keeps the console of git or jj.
- `gui.rs` (`triad-merge-gui`): the Windows GUI-subsystem entry point. It takes the same command line and runs window forms itself.
- `build.rs` and `triad.rc`: put `images/triad.ico` into the two Windows programs.

The crate uses both `merge-cli` and `merge-app`. Only `triad-embed` also does.

## 12. `triad-embed`

The library for another GPUI application, the host. [embedding.md](embedding.md) gives the steps for a host.

- `Request` names a window and its inputs. It becomes an `invocation::Window` with the options of the config file.
- `open` settles the form through `merge_cli::prepare`, as the command does. Then it calls `merge_app::open_form`. Both load off the UI thread.
- `close` asks a window to close, through `merge_app::request_close`.
- `End` gives the outcome, the reports and the problems to the callback of the host.
- `Options::write_queue` goes through `merge_cli::prepare` into the `Discovery` of the request.
- `init` calls `merge_app::init_embedded`, and fixes the language and the time offset.
- `diff_view` decodes the two texts and finds their differences (`RevisionDiff::compare`) off the UI thread. Then `merge_app::diff_view` builds the panes for a panel of the host. `DiffPanes` holds their view, and gives the host the steps between differences and the wrap.
- `examples/host.rs` is a host with two buttons.
