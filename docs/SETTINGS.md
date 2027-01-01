# Settings

## The config file

| System | Path |
|---|---|
| macOS, Linux | `$XDG_CONFIG_HOME/triad/config.triad` when `XDG_CONFIG_HOME` is absolute, else `~/.config/triad/config.triad` |
| Windows | `%APPDATA%\triad\config.triad` |

`TRIAD_CONFIG` names a different file. Settings… (⌘, on macOS, Ctrl+, on other systems) opens the file. If the file is missing, triad writes it first, with each key at its default as a comment.

triad reads the file one time, when it starts. A change applies from the next run.

```sh
triad-merge show-config --default --docs   # each key, its default and what it does
triad-merge show-config                    # the settings that apply now
```

## File format

```
# triad config
ignore-whitespace = trailing
font = Iosevka Term
font-size = 12
config-file = ?local.conf
```

- Each line has one `key = value`. Keys are lowercase.
- A line that starts with `#` is a comment. A `#` after a value is part of the value.
- Double quotes keep spaces at the start or end of a value.
- An empty value sets the key back to its default. If a key occurs two times, the later value applies.
- Booleans are `true` and `false`.
- triad reports each bad line on stderr as `PATH:LINE: message`, and in a banner in the window. The other lines apply.

## Colour values

A colour is `#rrggbb`. One value applies to the light and the dark theme. A pair gives a value for each theme: `light:#2273c3,dark:#67a6e4`. `band-opacity` accepts a pair in the same form.

## Command-line overrides

Six keys are also flags. A flag overrides the file for one run:

```sh
triad-merge diff --ignore-whitespace=all --max-file-size-mib=1024 left.log right.log
```

The flags are `--merge-semantics`, `--same-change`, `--hunk-level`, `--diff-algorithm`, `--ignore-whitespace` and `--max-file-size-mib`. `--blame` is one flag for two keys. It sets `show-origin-column = true`, and `--blame=change` or `--blame=commit` also sets `revision-id`:

```sh
triad-merge diff --blame src/lib.rs
triad-merge diff --blame=commit src/lib.rs
```

Other keys are in the file only. For other settings in one run, point `TRIAD_CONFIG` at a different file.

## Merge

| Key | Example | Default | Details |
|---|---|---|---|
| `merge-semantics` | `merge-semantics = git` | `auto` | The merge rules: `auto`, `git` or `jj`. `auto` follows the repository. In a jj repository, triad refuses `git` |
| `same-change` | `same-change = keep` | jj's `merge.same-change` under jj semantics, else `accept` | A change that each side made: `accept` resolves it, `keep` makes it a conflict |
| `hunk-level` | `hunk-level = word` | jj's `merge.hunk-level` under jj semantics, else `line` | Merge conflicts `line` by line or `word` by word |
| `refine-conflicts` | `refine-conflicts = deep` | `true` | Make conflicts smaller: `true`, `false` or `deep`. `deep` also splits conflicts and merges words in them |
| `syntax-boundaries` | `syntax-boundaries = true` | `false` | Keep the splits and word merges of `deep` refinement outside syntax nodes |
| `conflict-style` | `conflict-style = merge` | git's `merge.conflictStyle` under git semantics, else `diff3` | The conflict markers in the output under git semantics. `diff3` writes the base section, `merge` does not. jj semantics always write `diff3` |
| `output-line-ending` | `output-line-ending = lf` | `keep` | The line endings of the saved merge. `keep` keeps the ending of each line. `base` gives each line the most frequent ending of the base. `lf` and `crlf` give each line that ending |
| `confirm-unresolved-save` | `confirm-unresolved-save = false` | `true` | Save & Exit asks first when conflicts are unresolved |

## Comparison

| Key | Example | Default | Details |
|---|---|---|---|
| `diff-algorithm` | `diff-algorithm = myers` | `histogram` | `histogram`, `myers` or `myers-minimal` |
| `ignore-whitespace` | `ignore-whitespace = trailing` | `none` | The whitespace changes to ignore: `none`, `trailing`, `amount` or `all` |
| `merge-ignore-line-endings` | `merge-ignore-line-endings = true` | `false` | Merges compare `\r\n`, `\n` and a missing final newline as equal. Each line keeps its bytes in the output |
| `diff-ignore-line-endings` | `diff-ignore-line-endings = false` | `true` | The same as `merge-ignore-line-endings`, for the diff window and `diff --inspect` |
| `diff-ignore-blank-lines` | `diff-ignore-blank-lines = true` | `false` | The diff window and `diff --inspect` ignore a change that has only blank lines |
| `ignore-case` | `ignore-case = true` | `false` | Merges, the diff window and `diff --inspect` compare lines with no difference between upper and lower case |
| `ignore-pattern` | `ignore-pattern = ^\s*//.*$` | none | A regular expression. triad removes its matches from each line before it compares lines. Each line in the file adds one pattern. An empty value removes the patterns before it |
| `intraline-similarity` | `intraline-similarity = 0.3` | `0.5` | 0–1. How similar two changed lines must be to show highlights in the line. `0` highlights each pair. `1` highlights only pairs that differ in whitespace |

## Windows and panes

| Key | Example | Default | Details |
|---|---|---|---|
| `window-size` | `window-size = 1920x1200` | `1400x900` | `WIDTHxHEIGHT` in points, each 400–16384. The size at which the merge and diff windows open. A window is never larger than the display. It does not follow `font-size` |
| `diff-layout` | `diff-layout = unified` | `side-by-side` | How the diff window opens: `side-by-side` or `unified` |
| `show-base-pane` | `show-base-pane = true` | `false` | The merge window opens with the base pane |
| `show-origin-column` | `show-origin-column = true` | `false` | The line origin column (View → Blame) shows when the origins load |
| `revision-id` | `revision-id = commit` | `change` | The ID that names a jj revision in the origin column and the pane headings: `change` or `commit`. git always shows commits |
| `scroll-sync` | `scroll-sync = false` | `true` | The result pane of the merge window scrolls with the top panes. The diff panes always scroll together |
| `scrollbars` | `scrollbars = hover` | `always` | When the scrollbars show: `always`, `hover` (pointer on the pane) or `when-scrolling` |
| `soft-wrap` | `soft-wrap = true` | `false` | The panes wrap long lines. Files of more than 10 000 lines never wrap |
| `show-whitespace` | `show-whitespace = true` | `false` | The panes show spaces, tabs, carriage returns and a missing final newline as symbols |
| `mark-lookalikes` | `mark-lookalikes = false` | `true` | The panes mark characters that look like ASCII characters, such as the Cyrillic `а` |
| `collapse-unchanged` | `collapse-unchanged = true` | `false` | Windows open with each unchanged region collapsed |
| `context-lines` | `context-lines = 5` | `3` | 0–100. The lines that a collapsed region shows next to each change |
| `tab-width` | `tab-width = 8` | `4` | 1–16. The distance between tab stops. The Tab key types this number of spaces |
| `ui-language` | `ui-language = uk` | `auto` | The language of the windows: `auto`, `en`, `es`, `zh-CN`, `zh-TW`, `ja`, `de`, `fr`, `pt-BR`, `nl`, `ko`, `pl`, `sv`, `uk` or `ru`. `auto` uses the language of the system, else English. The command line is always English |
| `theme` | `theme = dark` | `system` | `system`, `light` or `dark`. `system` follows the system appearance when triad starts |

## Text

| Key | Example | Default | Details |
|---|---|---|---|
| `font` | `font = Iosevka Term` | the monospace font of the theme | The font family of the panes |
| `font-size` | `font-size = 12` | `10` | 6–24, in points. The base size: the text of the panes. Each other size in the windows follows it: text, icons, buttons, rows, space and the size of the dialogs |
| `line-height` | `line-height = 1.3` | `1.5` | 1–3. Line height as a multiple of the text size |
| `toolbar-font-size` | `toolbar-font-size = 10` | 0.84 of `font-size` | 6–12, in points. A fixed size for the text of the toolbar, its conflict badge and its menus. An empty value gives the default |
| `syntax-highlighting` | `syntax-highlighting = false` | `true` | The panes colour text by its language. The language comes from the file name, or from the `#!` line. The Syntax button changes it while a window is open |

## Colours

| Key | Example | Default | Details |
|---|---|---|---|
| `color-left` | `color-left = #1f6feb` | `light:#2273c3,dark:#67a6e4` | The left side |
| `color-right` | `color-right = light:#3022c3,dark:#9d94f0` | `light:#3022c3,dark:#7267e4` | The right side |
| `color-side-3` | `color-side-3 = #bf3989` | `light:#c3228e,dark:#e467bb` | Side 3 of a merge of more than two sides |
| `color-side-4` | `color-side-4 = #1a7f5a` | `light:#17824d,dark:#67e4a6` | Side 4 of a merge of more than two sides |
| `color-base` | `color-base = #b8860b` | `light:#c3b622,dark:#e4da67` | The base |
| `color-conflict` | `color-conflict = #d73a49` | `light:#c36522,dark:#e49b67` | Conflicts |
| `color-result-edit` | `color-result-edit = #8250df` | `light:#8022c3,dark:#b067e4` | Edits in the result |
| `color-same-change` | `color-same-change = #1b7c83` | `light:#22c3c3,dark:#67e4e4` | A change that each side made |
| `color-word-merged` | `color-word-merged = #2da44e` | `light:#22c322,dark:#67e467` | Lines that a word merge resolved |
| `color-current-region` | `color-current-region = #6cbd0f` | `light:#6cbd0f,dark:#92e236` | The bars and frame of the current region, and the blink on the current search match |
| `color-deleted` | `color-deleted = #cf222e` | `light:#c32222,dark:#e46767` | Deletion notes and marks |
| `color-resolved` | `color-resolved = #1a7f37` | `light:#22c358,dark:#67e491` | The conflict badge when no conflict is left |
| `color-inherited` | `color-inherited = #808080` | `light:#737373,dark:#a6a6a6` | The marks of a conflict that a parent commit also has |
| `color-change-id` | `color-change-id = light:#fff3b0,dark:#4d4000` | `light:#ecdafb,dark:#3a2250` | The background of a jj change ID |
| `color-commit-id` | `color-commit-id = #d8e3fb` | `light:#d8e3fb,dark:#172c4d` | The background of a commit ID |
| `color-operation-id` | `color-operation-id = #e4e4e7` | `light:#e4e4e7,dark:#3f3f46` | The background of a jj operation ID in the history window |
| `color-lookalike` | `color-lookalike = #f97316` | `light:#eab308,dark:#facc15` | The frame of a lookalike character. Its fill is the same colour at 50 % opacity |
| `band-opacity` | `band-opacity = light:0.12,dark:0.35` | `light:0.18,dark:0.28` | 0–1. The opacity of the colour band behind changed rows |

## Keys

| Key | Example | Default | Details |
|---|---|---|---|
| `keybind` | `keybind = cmd+j=next-conflict` | the default bindings | `CHORD=ACTION` binds a key. `CHORD=unbind` removes a binding. `clear` removes all bindings. Use one line for each binding. `show-config --default` lists the default bindings |

## Limits

| Key | Example | Default | Details |
|---|---|---|---|
| `max-file-size-mib` | `max-file-size-mib = 1024` | `256` | The maximum MiB that triad reads from one file, pipe or repository file. A larger file stops the run with exit code 3. The setting also limits the lines of a text: 8,388,608 at 256 MiB or less, and in proportion above that |

## Includes

| Key | Example | Default | Details |
|---|---|---|---|
| `config-file` | `config-file = ?local.conf` | none | Reads a different file at this line. Later lines override it. A relative path starts at the file that includes it. A leading `?` makes the file optional. A file that includes itself is an error |
