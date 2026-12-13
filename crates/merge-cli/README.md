# merge-cli

The argument parser, the headless merge, `inspect` and `diff --inspect`, `install` and the log, above `merge-session`. It is a library and has no GUI dependency.

Public API:

- `run`: the whole command line.
- `args::parse`: gives an `Invocation`. Its `Window` forms open a window. Its `Batch` forms do not.
- `ExitCode` and `WindowForm`, from `merge-session`.
- `headless`.
- `inspect::{inspect, diff_inspect}`. `docs/json-schema.md` defines their JSON.
- `jj_native`: the printed lists of the jj commands.
- `install`.
- `logging::init`.
- `forward::forward`: for the Windows console binary.
