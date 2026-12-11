# merge-content

The byte limit on content triad reads: a file, a pipe or a repository blob (spec §4.1). The config, the session and the repository backends share it.

Public API: `ByteLimit`, the `max-file-size-mib` setting (`KEY`) as a limit, with `check` for a length known before the read, and `read` and `read_file`, which stop one byte past the limit; and `LimitError`, which names the limit and the setting.
