# merge-language

The language of the windows, and the format of their messages. `merge-app` uses it, and so can an application that opens the windows of triad (`docs/embedding.md`).

Public API:

- `Locale`: the languages that have a catalogue. `choose` finds the one for the `ui-language` setting and the locale of the system.
- `fix` and `current`: the language of the process.
- `Catalogues`: the Project Fluent catalogues of one application. `format_in` gives a message in a language, else in English.
- `Arg`: a text or a count that a message puts in its text.
- `testing` (feature): checks that a set of catalogues is complete and that each message formats.
