# merge-config

triad's configuration: the config file's format, the settings it holds, the key bindings and the names of their values (spec §6.4). No repository and no argument parsing.

Public API: `config::parse`, which reads `key = value` lines and their includes; `settings::{Settings, load, render, template, write_template}`, with the type of each setting's value; `keybind::{KeyBindings, Keybind, Chord, KeyAction}`; and `named::Named`, the names of a setting's values, which the command line's flags share.
