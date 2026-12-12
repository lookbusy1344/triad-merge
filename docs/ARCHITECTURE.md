# triad — architecture

How the code is laid out: what each crate does, its main types, and how a run moves through them. [SPEC.md](SPEC.md) sets the behaviour. [DESIGN.md](DESIGN.md) holds the reasons, the decisions and the measurements; this file cites it by section. AGENTS.md § Layout lists the directories.

## 1. Crates and layers

triad is a Cargo workspace of twelve crates in six layers. Layer 0 holds shared content limits and bounded reads. Layer 1 holds the engine and the VCS contract, which know nothing of the crates above them. Layer 5 at the top holds the binaries, which tie everything together. A crate depends only on crates in lower layers (`DESIGN.md` §A13.7).

| Layer | Crate | Role | Depends on |
|---|---|---|---|
| 5 | `triad-merge` | The binaries `triad-merge` and `triad-merge-gui`. | `merge-cli`, `merge-app`, `merge-session`, `merge-config` |
| 4 | `merge-cli` | Argument parsing and every form that runs without a window. No GPUI. | `merge-session`, `merge-config`, `merge-syntax`, `merge-core`, `vcs`, `merge-content` |
| 4 | `merge-app` | The GPUI shell: windows, panes, toolbar, menus, keys. | `merge-session`, `merge-view`, `merge-config`, `merge-syntax`, `merge-core`, `vcs`, `merge-content` |
| 3 | `merge-session` | The layer under both front ends: semantics, repository discovery, loading, saving, recovery, exit codes. | `merge-config`, `merge-syntax`, `vcs-git`, `vcs-jj`, `merge-core`, `vcs`, `merge-content` |
| 3 | `merge-view` | The view model: rows, scroll sync, navigation, status, origins. No GPUI. | `merge-syntax`, `merge-core`, `vcs` |
| 2 | `merge-config` | The config file's format, the settings, the key bindings. | `merge-core`, `merge-content` |
| 2 | `merge-syntax` | Languages, tree-sitter grammars, highlight spans, syntax boundaries for the merge. | `merge-core` |
| 2 | `vcs-git` | `Repository` over gix. | `vcs`, `merge-content` |
| 2 | `vcs-jj` | `Repository` over jj-lib, plus the jj-native operations. | `vcs`, `merge-content` |
| 1 | `merge-core` | The engine: text decoding, line diff, n-way alignment, resolution, undo, output. No I/O, no VCS, no UI. | none |
| 1 | `vcs` | The `Repository` trait and the types both backends fill. | `merge-content` |
| 0 | `merge-content` | `ByteLimit`, `LimitError`, bounded file and stream reads. | none |

The diagram reads from the top down. The binaries sit at the top; the shared content limits sit below the engine and VCS contract. Each arrow points from a crate to a crate it uses. The diagram draws the main uses; the table lists every dependency.

```
5 binaries                  triad-merge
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

`merge-cli` and `merge-app` both stand on `merge-session`; only `merge-app` uses `merge-view`. `merge-core` and `vcs` know nothing of each other.

Three boundaries carry the design:

- **No GUI below `merge-app`.** `merge-cli`, and with it `--headless`, `inspect` and their tests, never link GPUI (`DESIGN.md` §A2).
- **No backend choice below `merge-session`.** `merge-core` knows no VCS. `merge-view` takes only `vcs`'s plain types for line origins. `merge-session` is the one crate that opens a git or jj repository.
- **The core is the source of truth.** Every change to a merge's result goes through `MergeDocument::apply` and comes back as patches. The editors show the text; they do not own it.

### 1.1 A run, end to end

1. `triad-merge`'s `main` loads the settings path and calls `merge_cli::run` with the process arguments.
2. `merge_cli::args` parses them into an `Invocation`: `Window`, `Batch` or `ShowConfig`.
3. A `Batch` runs to completion in `merge-cli` over `merge-session` and returns `Outcome::Exit(code)`.
4. A `Window` form is settled first: `merge-cli` finds its repository (`RunRepository`), chooses the semantics and, for `resolve`, the target. It returns `Outcome::Window(WindowForm)`. A bad input exits with 3 here, before any window shows.
5. `triad-merge` hands the `WindowForm` to `merge_app::run`. On Windows the console binary starts `triad-merge-gui` with the same arguments and forwards its exit code (`DESIGN.md` §A4.13).
6. `merge_app::run` loads the inputs through `merge-session`, opens the window and returns the `ExitCode` the window finishes with.

Exit codes are spec §6.2's and live in `merge_session::ExitCode`: 0 resolved, 1 conflicts left, 2 cancelled, 3 error.

### 1.2 Shared content resources

`merge-content` holds `ByteLimit`, the most bytes triad reads from one file, pipe or blob, and `LimitError`. `merge-config` parses `max-file-size-mib` into a `ByteLimit`; the front ends put it on `Discovery`, which the backends read, and pass it to plain-file reads. `read_file` checks the opened file's length, then reads through a bound one byte past the limit; `read` does the same for a pipe or a filter's output. Front ends keep the source error and show it through their normal error flow. The rename search in `merge-core` takes the size of its source cache as a number; `dir_diff` sets it to the limit.

## 2. `merge-core`

The engine. It turns decoded texts into aligned regions, holds each region's resolution, builds the result text, and undoes and redoes. It reads no files, opens no repository and draws nothing, so it runs the same under the CLI, the GUI, the benchmarks and the property tests.

### 2.1 Text

`text::Text` is a decoded, immutable file: a `String` and its line starts, behind an `Arc`, so a clone costs a pointer. `Text::decode` reads a byte order mark, then UTF-16 without one, then UTF-8, then Windows-1252, and rejects binary input (spec §4.1). Lines end at `\n` and include it; a lone `\r` is an ordinary character. The `Encoding` travels with the text so the output encodes back the same way.

### 2.2 Diff

`diff::diff_lines` diffs two `Text`s into `Hunk`s under a `DiffOptions`: the algorithm, whitespace, line-ending, blank-line and case rules, and `ignore-pattern` regexes (`pattern`). The options change only the key a line is interned under, never its bytes. `histogram` is a port of git's histogram diff with git's slider compaction, so conflicts form where `git merge-file` puts them; with git's indent heuristic it serves the two-way diff, whose hunks are then `git diff --histogram`'s. imara-diff serves `Myers` and `MyersMinimal`. `jj` wraps `jj_core::diff::ContentDiff` and `trivial_merge` for jj's semantics (`DESIGN.md` §B2).

### 2.3 Alignment

`merge3` aligns a merge's inputs. `Inputs` holds n sides and n − 1 bases in jj's order; a three-way merge is left = side 0, base = base 0, right = side 1. Base 0 is the reference: every other input diffs against it, and regions are found in its line coordinates. `merge3::align` returns `Vec<Region>`: one line range per side and per base, and a `Kind`: `Unchanged`, `OneSide(i)`, `AllSame`, `WordMerged` or `Conflict`. The regions cover every input in order, with no gaps.

`Alignment` picks the rules: `Semantics::Git` joins overlapping or touching changes as `merge-file` does; `Semantics::Jj` makes each jj hunk a region. `Refine` splits shared lines off a conflict's ends (`zdiff3`-style) or deeper. `HunkLevel::Word` merges a conflict word by word when every word resolves. A caller with a grammar passes `boundaries::Boundaries` to keep refinement cuts out of syntax nodes (`DESIGN.md` §B5.8); `merge-core` itself knows no grammar. `merge3::moves` finds blocks a side moved.

### 2.4 The document

`document::MergeDocument` is one merge session's state:

- the `Inputs`, labels, options and regions;
- one `Resolution` per region: `Auto`, `Pick(sources)`, `Lines(picked runs)`, `Edited` or `Unresolved`;
- the result text in a `ropey::Rope`, which is the concatenation of every region's text;
- each region's byte length and line count in Fenwick trees (`lengths`, `region_lines`), so offset↔region lookups cost O(log n);
- undo and redo stacks of steps.

`MergeDocument::apply(Command) -> Result<Applied, CommandError>` is the one way to change it. `Command` is `Toggle`, `ToggleLines`, `SetLines`, `Clear`, `Pick`, `PickAll`, `PickFile`, `Edit(EditBatch)`, `Undo` or `Redo`. `Applied` carries the `TextPatch`es that turn the old result into the new one, sorted and disjoint, and whether regions merged or split. A pick returns the patch the editor must apply; a typed edit, which the editor has already made, returns only the line-ending corrections. `output()` gives `Output::Resolved(text)` or `Output::Conflicted(text with markers)`; `markers` writes and reads git's and jj's marker styles.

Typed edits that cross region boundaries merge regions; `Edited` marks text that lives only in the result. `suggest` offers resolutions the user may take from a region's menu; the core never applies them itself.

### 2.5 Two-way diff

`diff2` is the two-way counterpart: `regions(left, right)` gives `Region2`s of `Kind2`, and `DiffDocument` holds two editable buffers with their regions and undo. `Recompute`, `Marking` and `Patching` are snapshots of both texts (O(1) rope clones, with each side's flattened `Text` shared among the jobs alive on it) that compute regions, intra-line marks and a patch off the UI thread; each result carries the version it belongs to. `diff2::moves` finds moved blocks; `patch` prints regions as a `git diff`-style unified patch.

### 2.6 Around the edges

- `journal`: the recovery journal's format, JSON Lines of a header (input hashes, options) and one `Command` per line; restore replays them.
- `edit`: `TextPatch` and `EditBatch`, shared by the merge result and the diff buffers.
- `index`: newtypes `RegionIx`, `Line`, `ByteOffset`, so a swapped argument does not compile (`DESIGN.md` §A13.1).
- `line_map`: where old lines land after a reload from disk, to keep the caret.
- `earlier`: the conflict regions an earlier version of the conflict was resolved in, and the lines each was resolved to, for `resolve --reuse`.
- `inherited`: the conflict regions a commit inherits from a parent's conflict, which the merge window's bands and ruler mark.
- `rename`: content-based rename and copy detection, as jj's git backend does it.
- `unusual`: characters that draw as nothing or as a plain space.
- `testing` (feature): a seeded generator of large triples for benchmarks and app measurement.

## 3. `vcs`

The contract between triad and a version control system. It holds the `Repository` trait and the types both backends fill, and depends on nothing but `camino` and `thiserror`.

The types follow jj's model (spec §1.2): a `Conflict` has n `sides` and n − 1 `bases`, each a `ConflictTerm` with an optional label (`Term`) and `TermContent`. git fills the same types with two sides and one base. A fact only one VCS records is an optional field, never a second code path in the front ends.

`Repository` (object-safe, `Send`) groups its methods by job:

- **Identity:** `kind() -> RepoKind`, `root()`.
- **Reading trees:** `file_at(path, &RevSpec)`, `entry_at`, `tree(rev) -> Box<dyn Tree>`, `working_tree()`, `changed_paths(rev)`, `default_parent(path)`, and `pin(rev)` and `default_base()`, which resolve a revision once to a `Pinned` name and `RevSpec`.
- **Conflicts:** `conflicts()` lists conflicted paths; `read_conflict(path)` gives the terms; `recorded(path)`; `conflict_style()` reads the user's marker style.
- **Line origins** (spec §7.3): `annotate(path, commit) -> Annotation`, `describe(commit) -> LineOrigin`, `merge_candidates()`, `copy_candidates()`, `working_copy_id()`, `index_base()`, `commits(revset)`, `merge_base`. Each backend says which commits an input may come from; `merge-session` matches them by content.
- **Writing:** `snapshot()` takes the working copy in; `record_save(path, resolved)` records a save. `conflict_save(path)` returns an optional shared `ConflictSave` that retains the conflict a resolved save removes; `refresh()` reads at the newest state after it saves.

`RevSpec` names a revision as the user typed it, one commit by ID, or several by ID as a merge in a set order (`Merge`, jj's alone); `CommitId` wraps a hex ID. `VcsError` covers a missing repository, a path outside it, non-UTF-8 paths, a missing working copy, and `Backend { context, source }` for anything the library returns.

`merge-session` picks the backend through its registry, `backend::BACKENDS` (§8.1, `DESIGN.md` §A13.6).

A jj-native feature, one git cannot have, does not join the trait. It lives in `vcs-jj`'s own API and reaches the front ends through `merge-session` (§4.2).

## 4. The backends: `vcs-git` and `vcs-jj`

Both reach their VCS only through its library, never its executable. gix is exact-pinned to the version jj-lib uses, so the build holds one copy (`DESIGN.md` §A3); `script/check-workspace` enforces it.

Each reads and writes what a repository holds through the library's own abstractions. §4.4 lists the exceptions.

### 4.1 `vcs-git`

`GitRepository` wraps a `gix::Repository`. `discover` searches up from a path; `open` takes a root.

- **Conflicts** come from the index: `read_conflict` reads stages 1–3 of a path, and labels them from the operation git stopped in (merge, rebase, cherry-pick, revert), which `merge_candidates` also reports.
- **Origins** use gix's `blame`.
- **Saving:** `snapshot` does nothing, since git takes the working tree in only at `git add`. `record_save` stages a resolved file through git's clean filters, as `git add` would. `conflict_save` retains the original index entries without their blob contents; the session shares that record across saves. Its resolved saves update stage 0, and its saves with markers restore the original stages, through a fresh repository and the index lock.
- **Selections** (`select`, `DESIGN.md` §H9): `selectable(action, paths)` lists the paths `stage`, `unstage` or `discard` has a change for, through gix's status. `BoundedComparison` takes a worktree file past the size limit for changed without reading it, unless its length is the one the index recorded. `Changes::versions` gives a path's two versions, through git's filters, or why it is left out. `IndexSave` writes a selection into the index in one locked write, and refuses when another program changed one of its entries. `IndexSave::hold` makes the same check and keeps the index locked while `discard` writes files. These are git's own API, outside the trait.
- `tool_config` writes the `mergetool` and `difftool` entries of spec §7.1 into a git config file.
- `testing` (feature) builds repositories in temporary directories through gix, conflicted ones through `gix-merge`; the product never merges trees.

### 4.2 `vcs-jj`

`JjRepository` holds a jj-lib `ReadonlyRepo` at the workspace's single head operation, the workspace name and root, and the jj config its snapshots read. More than one head operation is an error: triad refuses concurrent operations and never reconciles them.

- **Conflicts** are the working-copy commit's merged tree value: its adds are the sides and its removes the bases, in jj's order, so an n-sided conflict reaches the core whole.
- **Saving:** `snapshot` and `record_save` take a working-copy snapshot as jj-cli does, first importing a moved git `HEAD` in a colocated workspace. `record_save` is an ordinary operation that `jj undo` reverts. `conflict_save` retains the working-copy commit's conflict, so a save with markers after a resolved save of the same merge puts it back; `refresh` reads the head operation after such a save.
- `config` layers jj's config as jj-cli 0.48 does (defaults, system, user or `JJ_CONFIG`, repository and workspace secure config, `JJ_*` overrides) and resolves `--when` scopes. Snapshots honour the user's ignore and track rules; `merge_settings` reads `merge.same-change` and `merge.hunk-level` (`DESIGN.md` §A13.6, §B3).
- `tool_config` writes the merge and diff tool entries through jj-lib's config layer.
- `prefix` finds the shortest prefixes that name a change or commit, among the commits of `revsets.short-prefixes` first, as `jj log` highlights them. Revision arguments resolve through the same context (`DESIGN.md` §I1).

The jj-native API (`DESIGN.md` part I) sits on `JjRepository` outside the trait:

- `native`: `stack(revset)` lists conflicted commits and their paths; `conflict_at`, `parent_conflicts_at` read a conflict in any commit; `write_conflict` writes a resolution into a commit in one transaction and rebases its descendants. `CommitEffect` reports what a write would do to each descendant, for the stack window's preview.
- `history`: a file's versions in the working-copy commit across the operation log, each with the version it replaced; `version_content`, a version's text, conflicts written with jj's markers in the `Markers` style the caller picks; and `working_copy_at(op)`.
- `evolog`: the versions of a change across the operations that rewrote it, and the earlier resolutions of a conflict among them.
- `interdiff`: an earlier version of a change rebased onto the change's parents, by revset or by commit ID (`interdiff_of`), as `jj interdiff` builds it; the paths that differ and what each side holds, conflicts written with jj's markers; `interdiff_conflict`, the conflict on the old side as terms.
- `absorb`: the working copy's hunks against its parents, each with the ancestor it goes into, and the moves the user chose.
- `undo`: the undo of the absorb triad wrote last, as `jj undo` writes it.

Every write follows jj's own order: snapshot, rewrite in one transaction, rebase descendants, check out a moved working-copy commit. `testing` (feature) builds jj repositories through jj-lib, in the default (colocated) layout unless a test names another, and turns on the vendored `jj-local-util`'s `skip-sync`, so jj-lib does not flush its writes to disk (`DESIGN.md` §A13.5). `examples/` generate the jj oracle corpora from jj-lib and from jj's CLI (`DESIGN.md` §B5.2, §I5).

### 4.3 Adding a backend

A backend for another VCS, such as Mercurial or Sapling over an in-process library, takes these steps:

1. A crate `crates/vcs-<name>` that implements `vcs::Repository` and `vcs::Tree` over the library, with a `testing` feature that builds repositories of it. The workspace takes it from `crates/*`; add it to `[workspace.dependencies]` in the root `Cargo.toml`, as a dependency of `merge-session`, and as a dev-dependency of the crates whose tests build its repositories. Its library and that library's tree pass `cargo deny check` and `cargo audit`.
2. A variant of `vcs::RepoKind`.
3. A module in `merge-session/src/backend/` that implements `Backend`, an entry in `backend::BACKENDS` at its place in the discovery order, its arm in `backend::of`, and its kind in the registry test's `every_kind`, whose tests fail until the registry and `backend::of` agree.
4. Its config, when the VCS reads its own files: the environment variables that locate them in `env::Env`, and what `Backend::open` reads in `repository::Discovery`, which holds only jj's config.
5. `script/check-workspace`, which names `vcs-jj` and `vcs-git` and holds every crate but `merge-session` to them as dev-dependencies: name the new crate there too.
6. An impl of the conformance suite's `Fixture` trait for the crate's testing fixture, a line in `suite!`, and an arm in each check that matches on `RepoKind`.
7. The front ends: an `install` flag in `merge-cli`'s arguments beside `--jj` and `--git`, and the text of `VcsError::NotARepository`, which names git and jj.
8. The docs: spec §1.2 (the VCSs triad serves) and §7.1 (`install`'s flags and the tool entries), `docs/USER-GUIDE.md`, and here the crate table of §1 and a section of §4 for the crate.

The compiler names every match the new variant reaches. The status bar takes the backend's name, and `install` writes through the backend, so neither needs a change. The jj-native features stay jj's (spec §1.2).

### 4.4 Direct access to `.jj` and `.git`

The libraries own the layout of `.jj` and `.git`. A path or parser of triad's own can get their rules wrong (encoding, canonical paths, linked work trees, secondary workspaces, locks) and can go stale when jj or git changes. triad names an entry in either directory only where the library offers no way to do the job. This is the whole list; `AGENTS.md` § jj first, git parity holds the rule for adding to it.

| Where | What it touches | Why the library cannot do it | What keeps it right |
|---|---|---|---|
| `Backend::is_root`, `JjRepository::discover` | Whether `.jj` or `.git` exists. Reads nothing inside. | The nearest repository of either kind wins, so one walk up the tree looks for both. jj-lib's workspace loader takes a root and does not search for one. | jj-lib or gix then opens what the walk found. |
| `vcs_jj::config`: `secure_paths`, `read_id` | Reads `config-id` and `config.toml` in the repository directory, `workspace-config-id` and `workspace-config.toml` in `.jj`. Writes nothing. | jj-lib's `SecureConfig` migrates and writes files as it looks. Reading the merge settings must leave the repository as it was. | The workspace loader gives the repository directory. An ID passes the same check as in jj-lib, and jj-lib parses the config. |
| `vcs_jj::config`: `base_ignores` | Names `info/exclude` in the git directory. jj-lib reads it. | jj-lib chains the ignore files it is given and finds none itself. | jj-lib gives the git directory, and the path is the one jj-cli uses. |
| `vcs_jj`: `lock_git_import_export` | Creates and locks `git_import_export.lock` in the repository directory. | jj-lib has the lock type but not the file's name, which lives in `jj-frontend` behind a `WorkspaceEnvironment` triad does not build. | The name is jj's. Under another name, triad and jj would not exclude each other. jj-lib gives the directory and takes the lock. |

`info/exclude` follows jj where jj and git differ. In a repository initialised inside a linked git work tree, jj 0.48 reads the work tree's own git directory and git reads the common one, so jj tracks files git excludes. A snapshot that followed git would drop those files from the change jj records.

One read goes round a jj-lib abstraction without naming a file: `read_blob` reads a git-backed file through the gix repository jj-lib hands out. It checks the size in the object's header first; jj-lib's read holds the whole object before it returns, so a file past `ByteLimit` would already be in memory.

`jj-upgrade.md` §5 checks each copy of jj's behaviour against the new release.

## 5. `merge-syntax`

Languages and their tree-sitter grammars, for two consumers: syntax colours in the top panes, and syntax boundaries in the merge. tree-sitter stops here; no crate below it links a grammar, and it has no UI.

### 5.1 Languages

`language::Language` enumerates the supported languages and maps each to its grammar. A merge tool's inputs often carry temporary names such as `BASE_1234.rs`, so the caller lists every name it knows, best first: the inputs, the output, then the `--title` path. The first whole name or extension triad knows wins; failing that, a `#!` line; failing that, plain text (`DESIGN.md` §F5).

### 5.2 Highlighting

`syntax::Grammar` wraps a tree-sitter language with its highlight and injection queries. A tree-sitter tree costs about 90 bytes per byte of text, so a 100k-line input does not fit the memory target whole. `syntax::highlight` parses the text in chunks of about `CHUNK_LINES` lines, each cut before a top-level line, and keeps only the spans: `LineSpans`, one list of `Span`s per line. A span keeps every capture over it, outermost first, so the theme can fall back to an outer colour. Injections parse one level deep: Rust macro bodies as Rust, HTML scripts as JavaScript.

`chunk_starts`, `cut` and `highlight_lines` serve `merge-view::chunks`, which parses the chunks on screen on demand (§7).

### 5.3 Boundaries

`boundaries::SyntaxBoundaries` implements `merge_core::boundaries::Boundaries`. For each region it parses a window from the top-level line at or before the region to the next top-level line after it, never the whole file. Refinement and the word merge then avoid cuts that would split a syntax node (`DESIGN.md` §B5.8). A window over `MAX_WINDOW_LINES`, or a parse error across the region, leaves every cut allowed, so a bad parse never blocks a merge.

## 6. `merge-config`

The config file and what it holds: its format, the settings, the key bindings, and the names of their values. It reads files but writes none except the template, opens no repository and parses no command line. `script/check-workspace` holds it to `merge-core`.

- **`config`** parses the format (`DESIGN.md` §E3.1–3.2): `key = value` lines, `#` comments, and `config-file` includes read in place. It returns `Parsed`: the `Entry`s in order and the `ConfigError`s. It does not know the keys. File access goes through a `Files` trait (`Disk` in the product), so tests run on in-memory files.
- **`settings`** knows the keys. `Settings` is one struct of every setting: merge options, diff options, colours (`Themed<Colour>` per light and dark), fonts, wrap, layout, scrollbars, the revision ID kind, the UI language, window size and the key bindings. `load(path) -> Loaded` reads a file into `Settings` plus a list of `SettingsError`s; a bad line is reported and skipped, never fatal, and `merge-app` shows the list in its settings banner. `render` prints the settings back in the file's form for `--show-config`; `template` writes a commented default file for Settings….
- **`keybind`** parses `keybind` lines into `KeyBindings`: `Chord`s of `Modifier`s and a key, per `Platform`, bound to `KeyAction`s. It knows no GUI; `merge-app::keys` turns the bindings into GPUI's (`DESIGN.md` §E9).
- **`named`** gives each enum a setting or flag names its kebab-case name and help text through strum derives. Parsers in the config file, the key bindings and `merge-cli`'s clap setup are built from `Named::names` and `Named::help`, so no list of names can miss a variant.

A command-line flag overrides the config file for one run. Under jj's semantics, `merge.same-change` and `merge.hunk-level` start from the user's jj config, and a triad setting or flag overrides each (`merge-session::jj_config`, `DESIGN.md` §B3).

## 7. `merge-view`

The view model: everything the windows compute that is not drawing. It turns a `MergeDocument` or a `DiffDocument` into rows, positions, marks, labels and counts. Pure Rust with no GPUI, so its logic runs under plain unit tests.

### 7.1 The merge window

- **`rows`**: `RowMap` aligns the top panes. Each region takes as many rows as its longest visible pane; shorter panes get filler rows at the region's end. `PaneSet` says which inputs show; `RowIx` indexes rows. `RowMap` keeps a Fenwick tree of row counts, so a region's rows cost O(log n).
- **`heights`** maps items to display rows when lines wrap or regions fold. Scroll sync and jumps work in item positions; panes scroll by display rows.
- **`scroll`**: `ScrollSync` keeps the top panes and the result in step. Each pane has an anchor, a content position at the middle of its view that moves to the edge near the top or end. Anchors line up by region and by share of the way through it: a point 40 % through a region's rows meets 40 % through its result lines and placeholder rows.
- **`left_edge`**: `LeftEdge` holds a pane's text at its left edge until a wheel move is clearly sideways. The top panes and every editor use it.
- **`nav`**: next, previous, first and last region of a `Target`: `Difference` or `Unresolved`. Navigation stops at the ends; it never wraps. `held_region` resolves the caret and a stored `Pin` to a valid region after an undo or a realignment (`DESIGN.md` §A13.2).
- **`marks`**, **`ruler`**, **`placeholder`**, **`merge_fold`**: each region's gutter label and tone, the overview ruler's marks, the hatched row that stands for an empty region in the result, and folded unchanged regions.
- **`status`**: `Status` counts conflicts, unresolved regions and differences for the status bar; `pane_headings` and `result_heading` title the panes.
- **`origin`**: line origins per row and per result line, the gutter label at the start of each run, and the hover text.
- **`local_time`**: `LocalOffset` shows a `vcs::Timestamp` as `jj log` does, for every window.
- **`moves`**, **`line_pick`**, **`selection`**, **`search`**: moved-block ends, which lines a press picks, selection in a read-only pane, and literal search over every visible input with Aho-Corasick.

### 7.2 The diff window

`diff` gives the two-way window its bands, pieces, spacer rows, moved-block ends and navigation over a `DiffDocument`. `fold` collapses unchanged regions, keeping `context` lines facing each change. `unified` builds the read-only unified view's text with both sides' line numbers.

### 7.3 Drawing support

- **`chunks`**: `ChunkedSpans` schedules syntax parses for the top panes. A row on screen asks for its line; that queues its chunk and neighbours. `next_parse` hands out the queued chunk nearest the focus while fewer than `Limits::in_flight` parses run; at most `Limits::cached` chunks keep their spans. The window runs the parses on GPUI's background executor.
- **`highlight`**: intra-line character highlights per region, in a small LRU cache that survives edits that keep the regions.
- **`runs`**: a cell's text as styled runs, syntax colours with highlights and search matches over them. The style type is generic, so no GPUI type crosses in.
- **`tabs`**: a line as it draws outside an editor: tabs to stops, invisible characters as badges, visible whitespace as symbols.
- **`blink`**: the blink state after a jump. The window owns the timers.
- **`spacer`**: `LineSpacer`, the spacer rows above one buffer line that level a pane with the others, and `RegionSpacer`, one with the region it levels. Both windows hand them to the editor.

## 8. `merge-session`

The layer under both front ends. It owns everything a merge does outside the engine and outside the UI: which semantics apply, which repository a run works in, how inputs load, how output saves, how the journal keeps work across a crash, and what each exit means. No GUI and no argument parser.

### 8.1 Forms and the repository

`invocation::Window` lists the forms that open a window: `OpenDialog`, `Merge`, `Diff`, `DiffDirs`, `DiffChanges`, `DiffNative`, `Edit`, `Resolve`, `Stack`, `History`, `Absorb`. `merge-cli` fills them; `merge-app` matches on them. `WindowForm` bundles one with its settings, settings errors, working directory and repository.

`repository::RunRepository` is the one repository of a run. It holds the directories the repository may lie in, in order, and opens the first match on first use; semantics, marker style, `resolve`, origins and saves all read the same open repository. `native::nearest_repo` finds the nearest directory that a backend takes as a repository root, in the order of `backend::BACKENDS`: jj's `.jj` directory before git's `.git` entry. A `.git` git cannot open is `NotARepository`, never a climb to an outer repository. A `Handoff` carries the repository to a second window, such as from the stack window to a merge window. `repository::Discovery` is how a run finds its repositories: a front end builds it once from the run's `Env` (`Discovery::from_env`), and every repository of the run, the windows' later ones included, comes from its constructors, so jj's snapshots, writes and revsets read the user's jj config. `RunRepository::discovery` hands it to the next window.

`backend` is the registry of backends. `Backend` is what the session asks of a VCS before and around an open repository: whether a directory is a repository root, whether finding one opens it to confirm it, how to open it, the name of its data directory, which the directory diff skips, whether a merge there takes jj's semantics only, whether a save snapshots the working copy, the marker length the VCS reads markers back at, and the tool protocols line origins follow: where a merge tool call names the file (`MergeToolFile`) and how a diff tool's sides find their commits (`DiffToolSides`); and where the VCS's user config file lies and how to write triad's tool entries to it. `Git` and `Jj` implement it, each in its own module; `backend::of(RepoKind)` is the one match on `RepoKind` that picks behaviour.

`diff_tool` holds the two-way diff's file rules: `read_pair` reads the sides of `diff LEFT RIGHT` and opens the working-copy file for jj's right-side copy (spec §7.1); `save` writes a diff window's sides and snapshots the jj working copy. `diff_session::DiffSession` is one open two-way diff: the `DiffDocument`, each side's file and encoding, its unsaved edits and its own writes (`own_writes`), and the saves that write it. The diff window drives it.

`edit` holds the rules of `edit LEFT RIGHT OUTPUT`, jj's diff editor (`DESIGN.md` §H3): `load` builds the `MergeDocument` whose base and left are LEFT, with `Purpose::Selection`, and the `Target`: both `Version`s of the path and OUTPUT, which `Destination::Selection` writes as a file, a link or nothing; `title` and `journal_name` take the file's path from jj's temporary directory. Both front ends then drive it as a merge.

### 8.2 Choosing how to merge

`semantics::choose` picks `Semantics::Git` or `Semantics::Jj`. A repository whose backend takes jj's semantics only, jj's, merges with them, and a git merge there is an error (`DESIGN.md` §B3). `jj_config` maps jj's `merge.same-change` and `merge.hunk-level` onto the engine's options. `choose_marker_style` reads the conflict style the repository's config sets, under git's semantics. `apply_semantics` runs both and sets the result in a form's `MergeOptions`, the one step each front-end form takes. `MergeRules` holds the run's settings and environment, from which a diff window's Resolve takes the same step. `language` names the grammar for syntax boundaries.

### 8.3 Loading

- `load` reads a merge's files into `Inputs` and builds the `MergeDocument`.
- `resolve::load` reads a conflict for `resolve`: from the repository through `read_conflict`, or else from the file's conflict markers (`merge_core::markers`). `load_at_commit` reads one in another jj commit for the stack window. `load_resolved` merges a conflict jj stores, in a commit, an interdiff's old side or a revision, with the resolutions a later version or a given text holds, through `merge_core::earlier`; `load_stored` reads a commit's conflict alone. Both feed the read-only merge a conflicted diff opens as (spec §7.5.4).
- `native` loads the inputs of `diff PATH` (the working-copy file and its parent revision, or a jj operation's version) and of one history version against the one it replaced (`load_version`), and lists changed files for `diff [--rev]` and `diff --since`; `unchanged_since` finds the evolog versions that differ in no file from the current one.
- `dir_diff` lists the files that differ between two directories.
- `edit_tree` is `edit` on three directories (`DESIGN.md` §H7): `Tree::read` pairs the trees into entries, each an `edit::Target`; `document` opens one; `write` puts the selection into OUTPUT. `replay::apply_tree_file` applies a command file to it.
- `git_select` is git's `stage`, `unstage` and `discard` (`DESIGN.md` §H9): `open` copies the versions of each changed path from `vcs_git::select` into two trees and gives an `edit_tree::Tree` whose `Sink` is the index or the working tree.
- `origin` finds which commit each input's line origins come from: one whose file holds the input's exact bytes, or for the working copy its parent by a line diff (`DESIGN.md` §C3). `carry` moves an annotation onto an edited text.

### 8.4 Saving and ending

`session::Session` holds one merge window's state below the UI: the `MergeDocument`, its `Recovery`, the `SaveTarget`, whether a save runs, and the last save's outcome. A save becomes a `SaveJob` with no borrow of the session, which the window runs on a background thread; `Session::saved` takes back the result. A commit save previews that job while the session stays locked through confirmation and write. `Session::cancel_save` returns its journal and unlocks the session when the user keeps editing. `Session::read_only` builds a session with no recovery that refuses every command and save with `ReadOnly` and closes at once. `Session::finish` ends the session, which then takes no command or save, and hands the journal's last write or removal to a `JournalEnd`, which the window runs on a background thread before it exits.

`ending` decides each step of Save, Save & Exit and Close as pure functions: they take what the window knows and return a `Next` that says what to ask, write or finish. The window does the asking. This keeps the decision table under unit tests and the GPUI code thin.

`resolve::Destination` says where a result goes: a file, with the VCS conflict a save records when there is one, or a jj commit's conflict (`InCommit`). `EncodedOutput` encodes the result; `save` writes a file atomically (`io::write_atomic`: a temporary file beside the target, synced and renamed over it) and then records it, or hands the bytes to the commit. `SaveError` says which part failed and whether anything was written.

### 8.5 Recovery

`recovery::Recovery` builds the journal's writes, which share its commands through `Arc`; the front end runs each write, its encoding and its sync on a background thread, since a sync on macOS costs about 4 ms. `Locator` claims the journal for the session, through a lock file beside it, and finds an earlier journal for the same inputs; a session that cannot claim it keeps none (`Off`); a private `Gate` orders writes and removals across journal generations with one lock (`DESIGN.md` §A13.4). `replay` applies a file of commands for `--headless --commands`, in the journal's encoding.

### 8.6 Other services

`install` writes tool entries through the backend: `Backend::user_config` names the file and `Backend::install` writes it, through the backend crate's `tool_config`. `jj_native` opens the jj repository for `stack`, `history`, `evolog` and `absorb` and refuses a git one, and reads a conflict's earlier resolutions. `stamp` fingerprints OUTPUT so the window can tell another program changed it. `env` captures the environment variables that locate git's, jj's and triad's config.

## 9. `merge-cli`

The command line and every form that runs without a window. A library with no GUI dependency, so its tests run without GPUI.

- **`args`** parses spec §6.1's command line with clap's derive API into an `Invocation`:
  - `Window(merge_session::invocation::Window)`;
  - `Batch`: `Headless`, `Edit` (headless), `Resolve` (headless), `Inspect`, `DiffInspect`, `ChangesInspect`, `Install`, or `Jj(JjBatch)` with `Stack`, `History`, `Evolog`, `Interdiff` and `Absorb`;
  - `ShowConfig`.

  `parse_with` takes the loaded `Settings`, so a flag's default is the config file's value. Flag names and values come from `merge-config::named`.
- **`lib`**: `run(args, settings_path, stdout, reader, stderr) -> Outcome` is the entry point. It loads the settings, parses, and either runs a batch form to an `ExitCode` or settles a window form (repository, semantics, `resolve` target) and returns `Outcome::Window(WindowForm)`. stdout and stderr are parameters, so the tests capture them. `Reader` says whether a terminal or a program reads stdout: a `--unified` patch goes to a terminal escaped and to a program byte for byte. `headless` writes the automatic merge, with replayed commands, without a window. `resolve --reuse` matches earlier resolutions with `merge_core::earlier`.
- **`inspect`** prints a merge's regions, or a two-way diff, as text or as the JSON of `docs/json-schema.md`, or a unified patch.
- **`jj_native`** formats the reports of the jj-native batch forms as text or JSON.
- **`install`** names this program and reports what `merge_session::install` wrote.
- **`logging`** sets up `tracing` to stderr and a daily file in the platform cache directory, both filtered by `TRIAD_LOG`.
- **`forward`** is the Windows console binary's half of a GUI launch: start `triad-merge-gui`, wait, pass its exit code on.

Errors are `CliError`, wrapping `merge-session`'s; `run` prints one line and exits with 3.

## 10. `merge-app`

The GPUI shell: windows, panes, editors, toolbar, menus and keys. It draws what `merge-view` computes and sends what the user does to `merge-core` through `merge-session`. The editor is gpui-component's, from the vendored, patched `gpui-base` (`DESIGN.md` §A6.1).

### 10.1 Entry

`run::run(WindowForm) -> ExitCode` sets the UI language and the offset times show at, builds the window settings from `Settings`, loads the inputs, opens the window for the form and runs the GPUI app until it finishes. `resolve_queue` opens each conflicted file in turn for `resolve` without a path.

### 10.2 The merge window

`window::MergeWindow` (`DESIGN.md` §A6.2) keeps each job's methods in a child module of `window`: `output` (watching OUTPUT), `origins` (line origins), `inputs` (input selection), `measuring` (the measurement harness), `scrolling` (scroll sync, wrapping, folds), `journal` (the recovery journal), `save` (the save flow) and `search` (find). `window.rs` holds the type, its construction and its rendering. It holds the `Session`, the `RowMap`, the result editor (`Entity<EditorState>`), region bands, highlights, syntax state, scroll, status counts, ruler marks and the journal tasks. Its loop:

1. The user types in the result editor. The editor applies the edit at once.
2. `recorder` turns the editor's report into an `EditBatch`; `editor_sync` sends it as `Command::Edit` through the session to `MergeDocument::apply`.
3. A pick, undo or redo goes to `apply` directly.
4. `apply` returns patches. `editor_sync` applies them to the editor with recording muted; `patches` places the caret.
5. When regions changed, the window rebuilds its `RowMap`, bands and marks from `merge-view`.
6. The command goes to the journal, written on the background executor.

The top panes are rows, not editors: `pane_scroll`, `row_wrap` and `sideways` scroll and wrap them; `input_select` and `input_find` give them selection and search driven by the result's search session.

### 10.3 Other windows

- `diff_window`: the two-way diff, two editable panes over a `DiffDocument`, with region recomputation debounced off the UI thread; `unified_pane` for the unified layout. `diff_window/resolving.rs` holds the conflict-marker banners and Resolve, which opens a merge window over the diff as a `child_window::Child`, and the `MergeSource` and `ConflictMerge` types: where a diff's stored conflicts come from, which the history and evolog windows, `diff PATH`, `diff --since` and the `diff` listing hand over through `DiffSettings::merge`.
- `conflict_view`: opens triad's own diffs. A side whose conflict opens as a merge (spec §7.5.4) opens the merge window in place of the diff window, carrying a `StandIn`, the diff that Show as diff swaps in as the window's root view; any other diff opens `diff_window`.
- `child_window`: a window one window opens over itself and waits on, as Resolve's merge window over the diff. The parent takes over the app's `Finish` while the child is open and gives it back when the child ends.
- `dir_window`, `stack_window`, `history_window`, `absorb_window`, `whole_window`: tool windows. `whole_window` keeps or drops a path `edit` offers whole. The directory window lists two directories, the working copy's changes, or a jj change's edits since an earlier version (`diff --since`).
- `tree_window`: `edit` on three directories, and git's `stage`, `unstage` and `discard` (`git_start`). It hosts a merge window per file as a page (`window/page.rs`) and saves and closes for them all; `file_list` is the list beside the panes.
- `evolog_window`: a jj change's versions over the change's edits since the selected one; a file opens in `diff_window` through `dir_window`'s loader.
- `tool_window` opens all five tools under the `theme` setting and frames them, delivers job and child-window task results to the tool, and defers a close until they settle. `pick_list` draws the lists and handles selection, keyboard navigation and scrolling for the single-list tools.
- `open_dialog`, `about`, `prompt_view` (Linux alerts), `menu_bar` (Linux and Windows in-window menus).
- `decorations`: what a window draws of its frame under client-side decorations on Linux. `Fit` grows every window by what gpui-component's frame and a title bar take, so the content keeps the size the window opened at; `plain_root` gives a window without a toolbar its title bar there. `tool_window`, `open_dialog` and `about` build on `plain_root`; the merge and diff windows hold a `Fit`.

### 10.4 Shared parts

- Chrome: `toolbar`, `menu_button`, `button`, `tooltip`, `id_chip` (a change, commit or operation ID), `status_bar`, `alert`, `settings_banner`, `elevation`, `corners`, after Zed's components and `docs/STYLE.md`.
- Panes: `ruler`, `scrollbars`, `wrap`, `origin_column`, `move_pill`, `blink`, `go_to_line`, `tones` (region colours from the settings). `editor_sync` configures the common editor controls and reloads text with edit recording muted. `spacer_rows` turns alignment gaps and fold placeholders into editor spacer rows and refreshes the display map before the viewport is restored.
- Syntax: `syntax` and `editor_syntax` colour the top panes and editors, parsing off the UI thread; `syntax_colours` adjusts the light theme for contrast.
- Files: `file_watch` owns the OS watcher on a background worker and follows file symlinks, watching each link and target directory and updating subscriptions after a link changes. `output_watch` stamps merge output to notice changes another program makes; `merge_session::diff_session` tells the diff window's own writes apart.
- Text: `strings` holds every string a window shows, each a Fluent message from `locales/` formatted by `i18n`; `error_text` names each error in the run's language; `load_error::LoadError` carries a window's failed background load to the UI thread.
- `keys` turns `merge-config`'s `KeyBindings` into GPUI's.
- `choice`: the ways to fill a region from the two sides, for the result pane's right-click menu.
- `recovery`: the tasks that write a window's recovery journal on the background executor. `Journaled` is the part `MergeWindow` and `TreeWindow` share.
- `settings_file`: Settings… opens the config file in the default editor, writing the template first when the file is missing.
- `assets` and `logo`: the icons and the logo, in the tones that read on the theme.
- `measure`: `TRIAD_MEASURE=<mode>` makes the merge window drive itself and report frame times (`DESIGN.md` §A6.7).

### 10.5 Threads

The UI thread never waits on disk, a repository or a parse. Saves, journal writes, line-origin lookups, syntax parses, search and diff recomputation run on GPUI's background executor over cheap clones (`Text` and `Rope` share their buffers). A result carries the generation it began in; one from an older generation drops.

## 11. `triad-merge`

The binaries. It holds no logic.

- `main.rs` (`triad-merge`): initialise logging, find the settings path, call `merge_cli::run`. On `Outcome::Window` it calls `merge_app::run`, except on Windows, where it starts `triad-merge-gui` beside it and forwards the exit code, so the console process keeps git's or jj's console.
- `gui.rs` (`triad-merge-gui`): the Windows GUI-subsystem entry point. It takes the same command line and runs window forms itself.

The crate depends on `merge-cli` and `merge-app`, so it is the only place the GUI and the CLI meet.
