# vcs-jj

`Repository` for jj, through jj-lib. Through the trait it writes only working-copy snapshots: one before `resolve` reads a conflict, and one per save, `save <path> in triad`, which `jj undo` reverts (spec §7.4). The jj-native API also rewrites commits and rebases their descendants, in one operation per write (spec §7.5).

Public API: `JjRepository::discover`, `JjError`, and `vcs::Repository` for it (DESIGN.md §A7.1). The jj-native API (DESIGN.md part I) sits on `JjRepository`: `stack`, `conflict_at` and `write_conflict` for conflicts in commits, `history`, `evolog`, `earlier_resolutions`, `interdiff` and `absorb`. `config` reads jj's config; `tool_config` writes the tool entries. jj-lib 0.48.0, pinned with gix 0.90. `testing` feature: `testing::Fixture`, a workspace built through jj-lib in a temporary directory. `Fixture::new` lays it out as `jj git init` does by default (`testing::DEFAULT_STORE`); `Fixture::colocated` and `Fixture::internal` name a layout.
