# merge-content

The byte limit on the content that triad reads: a file, a pipe or a repository blob (spec §4.1). The config, the session and the repository backends use it.

Public API:

- `ByteLimit`: the `max-file-size-mib` setting (`KEY`) as a limit. `check` examines a length that is known before the read. `read` and `read_file` stop one byte after the limit.
- `LimitError`: names the limit and the setting.
