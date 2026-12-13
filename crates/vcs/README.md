# vcs

The `Repository` trait and the types that the git and jj backends share. The types follow the model of jj: n sides, n − 1 bases, and an optional label for each term.

Public API:

- `Repository`: reads files at a revision, annotates lines (`annotate`, `describe`), lists and reads conflicts (`conflicts`, `read_conflict`, `recorded`), and records a save (`snapshot`, `record_save`).
- `RepoKind`, `RevSpec`, `CommitId`, `Parent`, `Term` and its `title`, `Conflict`, `ConflictTerm`, `ChangeInfo`, `Annotation` and `VcsError`.
- The `testing` feature holds fixture inputs that the `testing` modules of the backends share.

`discover` is `merge_session::native::discover`, above both backends (DESIGN.md §A7.1).
