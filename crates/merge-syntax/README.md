# merge-syntax

Languages, grammars and syntax. It has no UI.

- `language::Language` comes from file names.
- `syntax` parses a text in chunks into highlight spans for each line. `clean_starts` removes the chunk cuts that fall inside a node.
- `code::in_code` tells whether a byte lies outside the comments and strings of a grammar, for the lookalike marks.
- `boundaries::SyntaxBoundaries` implements `merge_core::boundaries::Boundaries`. This lets syntax-aware merge operate without the view model.
