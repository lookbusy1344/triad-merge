# merge-config

The configuration of triad: the format of the config file, its settings, the key bindings and the names of their values (spec §6.4). It has no repository and no argument parser.

Public API:

- `config::parse`: reads `key = value` lines and their includes.
- `settings::{Settings, load, render, template, write_template}`, with the value type of each setting.
- `keybind::{KeyBindings, Keybind, Chord, KeyAction}`.
- `named::Named`: the names of the values of a setting. The flags of the command line use the same names.
