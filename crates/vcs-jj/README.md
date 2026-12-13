# vcs-jj

`Repository` for jj, through jj-lib: jj-lib 0.48.0, pinned with gix 0.90.

Through the trait, it writes only working-copy snapshots. It writes one before `resolve` reads a conflict. It writes one for each save, `save <path> in triad`, and `jj undo` reverts it (spec §7.4). The jj-native API also rewrites commits and rebases their descendants, in one operation for each write (spec §7.5).

Public API:

- `JjRepository::discover`, `JjError`, and `vcs::Repository` for it (DESIGN.md §A7.1).
- The jj-native API on `JjRepository` (DESIGN.md part I): `stack`, `conflict_at` and `write_conflict` for conflicts in commits, and `history`, `evolog`, `earlier_resolutions`, `interdiff` and `absorb`.
- `config`: reads the config of jj.
- `tool_config`: writes the tool entries.
- `testing` feature: `testing::Fixture`, a workspace that jj-lib builds in a temporary directory. `Fixture::new` uses the default layout of `jj git init` (`testing::DEFAULT_STORE`). `Fixture::colocated` and `Fixture::internal` name a layout.
