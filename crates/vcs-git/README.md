# vcs-git

`Repository` for git, through gix. The gix version is the one that jj-lib uses, so the build holds one copy: gix 0.90, pinned with jj-lib 0.48.0.

Public API:

- `GitRepository::discover`, and `vcs::Repository` for it (DESIGN.md §A7.1). Conflicts come from the stages of the index. A save that resolves all conflicts replaces them with one stage-0 entry, as `git add` does (spec §7.4).
- `select`: reads the versions that `stage`, `unstage` and `discard` choose from. It writes the index in one locked write (spec §7.6).
- `tool_config`: writes the merge and diff tool entries.
- `testing` feature: `testing::Fixture`, a repository that gix builds in a temporary directory. `new_in` builds it in a different directory.
