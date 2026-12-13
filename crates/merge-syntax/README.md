# merge-syntax

Languages, grammars and syntax. It has no UI.

- `language::Language` comes from file names.
- `syntax` parses a text in chunks into highlight spans for each line.
- `boundaries::SyntaxBoundaries` implements `merge_core::boundaries::Boundaries`. This lets syntax-aware merge operate without the view model.
