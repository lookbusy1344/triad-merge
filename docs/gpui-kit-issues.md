# gpui-kit issues

Known problems in `gpui-kit` 0.13.0 (upstream commit `24bbe05a8345e463355792e6d070f2269aec2e7a`) that affect triad, and triad's answer to each. `vendor/gpui-base/PATCHES.md` lists the patch.

## Range fills cover only the text extent

`RangeDecorationStyle::Fill` paints the glyphs' extent, so a short line gets a short band, and the upstream gutter decorations carry no text labels or click events. triad's vendored `gpui-base` adds `RangeDecorationStyle::FullLine` and `GutterMark` ([PATCHES.md](../vendor/gpui-base/PATCHES.md)).

## Published crate tests do not compile

The published crate omits the workspace README that `TextView` tests include. Some tests also use GPUI APIs absent from the published `gpui-pre`. The vendored tests use the crate's README and the published APIs.

## Popup menus have one size

`gpui-component`'s `PopupMenu` has a `size` field and 20 px rows for `Size::Small`, but no setter, and every row sets `text_sm()` (14 px). A toolbar menu is then larger than the toolbar's labels. Custom element rows can set their own text, but lose their accessible names. triad draws its toolbar menus itself on gpui-base's `Popover` (`merge_app::menu_button`).

## Accessibility text in large editors

An editor with an active accessibility client exposes text runs and its selection. Above 1 MiB the editor exposes an excerpt of up to 4 KiB around the caret.

## Soft wrap at start-up

Soft wrap is on by default in `EditorState` and wraps every line before the first frame:

| Lines | First frame, wrap on | Memory, wrap on | First frame, wrap off |
|---|---|---|---|
| 100k | 2.7 s | 570 MB | 202 ms |
| 1M | 26.6 s | 4.8 GB | 687 ms |

triad turns soft wrap off, and allows it only up to `SOFT_WRAP_MAX_LINES` (DESIGN.md §A6.2).

## Scroll bounce

`gpui-base` 0.13.0 keeps rounding from stretching the scroll edge and throws the edge only when it is stretched. triad's tests of both stay in the vendored copy ([PATCHES.md](../vendor/gpui-base/PATCHES.md)). [scroll-debugging.md](scroll-debugging.md) gives the failure modes and how to reproduce them.

## Editors scroll on both axes at once

An editor applies both parts of every wheel packet, with no axis lock and no setting for one, so the drift of a vertical trackpad scroll shifts the text sideways. triad's vendored `gpui-base` adds `EditorState::set_sideways_filter`, through which triad makes the left edge sticky (DESIGN.md §A6.3).

## The search panel cannot be styled

gpui-component's `SearchPanel` (`input/search.rs`) draws the editors' search with its own sizes: 14 px text, 12 px side padding, a full-width field. It takes no style from the editor, and the crate is not vendored, so triad's 12 px chrome cannot reach it. Its layout already follows Zed's buffer search bar.

## gpui-component's catalogue lacks most of triad's languages

gpui-component labels its own text, such as the search panel's Replace buttons and a field's right-click menu, through its `rust-i18n` catalogue, `locales/ui.yml`. It holds English, Brazilian Portuguese, Chinese and some Italian. triad lends gpui-component its own catalogues through `gpui_component::_rust_i18n_extend`, which rust-i18n 4 generates and hides from the docs (`DESIGN.md` §E3.6). A release that renames or drops the hook fails triad's build; the fallback is a vendored copy of gpui-component with the translations added.

## Behaviour triad relies on

Facts about GPUI and the editor that are easy to trip over. Each was checked against `gpui-kit` with a test or a measurement.

- **Frames.** `cx.notify()` inside `render` schedules no new frame. Use `window.request_animation_frame()`.
- **Edits.** The editor reports every edit to its highlighter as an `InputEdit`: `start_byte`, `old_end_byte`, `new_end_byte` and row/column points. It also reports one empty edit on its first parse; ignore it (`merge-app` `recorder` drops empty edits). triad reads edits through the patch's `EditObserver`, so the highlighter slot stays free for syntax.
- **Range decorations follow edits** by Monaco's rules: an insertion at an edge does not grow the range. A decoration whose range becomes empty is dropped. The core keeps its own region list and never counts decorations.
- **Undo.** A binding for ⌘Z in the result's key context, registered after gpui-component's own, wins over the editor's `Undo`; the editor's undo never runs, and the core's history takes every undo (spec §4.4).
- **Blocking.** Running `triad.app/Contents/MacOS/triad-merge` directly blocks the caller until the window closes, which git and jj need. `open triad.app` does not.
- **No unsafe from macros.** GPUI and gpui-component macro output (`actions!`, element builders, `#[gpui_kit::test]`) compiles under `unsafe_code = "forbid"`.
- **Headless tests** run under nextest without a display, through gpui-kit's `test-support` feature.
- **Linux build packages:** `pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libfontconfig-dev libfreetype-dev libasound2-dev libzstd-dev`.
- **gpui-component's `diff` module** is a read-only, virtualized unified-patch viewer with no three-way model and no editing. It shows how gpui-component renders diffs; it does not fit triad's panes.
- **Start-up stall at 1M lines.** A stall of about 195 ms near the start of a 1M-line run showed in early GPUI measurements and was never explained. If one shows in `script/measure-app`, profile the first frames before blaming triad's code.

## Accessibility gaps

- No live-region builder. GPUI's element API has no setter for AccessKit's `Live` property, so a screen reader does not announce a change to the status bar; it reads the new text when the user moves to it. `A11ySubtreeBuilder::parent_node` reaches the raw node, so triad can set `Live` itself (`PLAN.md` §J2). The macOS adapter announces a change of value, not of label.
- Range decorations are visual only. The editors expose their text, but not the region bands or gutter marks, so a screen reader cannot tell which result lines belong to a conflict except through the conflict markers in the text. The diff window's change bands are likewise invisible to it. Synthetic nodes can expose them (`PLAN.md` §J3).
- `uniform_list` takes no role and builds only the rows on screen. triad wraps the merge window's rows in a table that gives the total row count, but a screen reader sees only the visible rows and cannot scroll the list itself. `on_a11y_action` can take the scroll actions (`PLAN.md` §J4).
- The test platform has no AccessKit adapter, so `Window::debug_a11y_tree_json` stays empty in headless tests. triad's tests read the role, label and toggled state that gpui-kit records for elements marked with `test_support()`.

## The load-time constructor

`gpui-pre-macos` runs `build_classes` as a `#[ctor]` at process load, in every binary that links GPUI. It touches `NSView`, whose `+initialize` reads user defaults. On macOS 27.2 it costs no visible time: `triad-merge --version` takes 7.0 ms (debug build, hyperfine, 20 runs).

## Key bindings

`KeyBinding::new` takes a `&'static str` and does not resolve `secondary-`. triad builds the bindings from the settings with `KeyBinding::load` (`merge-app` `keys::binding`).

## TSX and C++ highlight queries cover part of the language

`tsx` comes with `tree_sitter_typescript::HIGHLIGHTS_QUERY` alone: the 35 lines that `tree-sitter-typescript` layers over JavaScript's query. Comments, strings and most keywords colour nothing. triad registers `tsx` again at start-up with the highlights and injections gpui-component gives `typescript`.

`cpp` is the same: `tree_sitter_cpp::HIGHLIGHT_QUERY` alone holds the 70 lines `tree-sitter-cpp` 0.23.4 layers over C's query, as its `tree-sitter.json` lists them. Comments, strings and C's keywords colour nothing. triad registers `cpp` again at start-up with `tree_sitter_c::HIGHLIGHT_QUERY` (MIT) followed by C++'s.

The editor's highlighter builds one query from the injections, locals and highlights, and disables only the injection patterns (`build_for_language`). The locals patterns stay on and capture before the highlights, so a JavaScript or TypeScript identifier takes `@local.reference`, which the theme leaves unstyled, in place of `@variable`. triad's top panes run the same query, so the panes match the editors.

## Injection parses have a wall-clock budget

gpui-component 0.13.0 gives each injection parse 20 ms when the caller sets a parse deadline (`INJECTION_PARSE_TIMEOUT`, `src/highlighter/highlighter.rs`) and drops the layer on timeout. Rust's macro bodies are injections, so their styles depend on machine load. The tests that compare triad's chunked highlighter against `SyntaxHighlighter` fail 7 runs in 8 with the CPU saturated, each at a line inside a macro body. `.config/nextest.toml` runs them alone, which removes the load of other tests. Load from outside the suite can still fail them.

## Linux: a Wayland compositor without a seat

`gpui-pre-linux` 0.3.16 returns an error from the Wayland client when the compositor offers no `wl_seat`. triad has not run it against such a compositor. Weston's headless backend offers no seat. Desktop compositors offer one, so this shows only in headless test setups; `script/linux/smoke` uses sway.

## Linux: modifiers before a keymap panic

`gpui-pre-linux` 0.3.16 unwraps `keymap_state` on `wl_keyboard::Event::Modifiers` (`src/linux/wayland/client.rs`). A virtual keyboard without a keymap, as `wtype -s` holds open, sends modifiers first. Desktop compositors send the keymap first, so this shows only in test setups.

## Linux: the client-side frame takes part of the window

Under client-side decorations, as on GNOME Wayland, gpui-component 0.13.0 draws the frame in `window_border` (`src/window_border.rs`), which pads it by a 20 px shadow and a 1 px border on each side. The frame comes out of the size the window opens at, and GNOME draws no title bar: a fixed-size window clips its content, and a window that relies on the system's title bar has no close button. Every window measures what the frame takes and grows by it, and a window without a toolbar draws its own title bar there (`decorations`, `docs/STYLE.md` § Window sizes).

## Linux: the fallback prompt

GPUI's `FallbackPromptRenderer` cuts off a detail wider than its card, draws a white card in every theme and takes no keys. `merge_app::prompt_view` replaces it through `App::set_prompt_builder`.

## macOS: a mixed toggle reads as on

Both locked versions of `accesskit_macos` give `accessibilityValue` as `toggled != Toggled::False` (`src/node.rs`), so `Toggled::Mixed` reads as 1, the same as on. VoiceOver speaks a mixed toggle as selected. triad reports off for the pick targets of an unresolved conflict and names the state in the label.

## macOS: a menu item's disabled flag has no effect

`gpui-fast-macos` 0.1.22 sets `setEnabled(!disabled)` on each menu item (`src/platform.rs`), but the menus keep AppKit's autoenabling, so `validateMenuItem:` decides. It asks whether the focused window takes the item's action and ignores the flag. The title-bar menu on Linux and Windows honours the flag. triad leaves out an item that cannot run, as View → Blame without line origins (spec §7.3), and registers its action only while it can.

## Spacers are refreshed during layout

The editor asks its `SpacerProvider` as it lays out. A reload restores the viewport from the display map before that layout. Triad calls the patch's `InputBaseState::ask_spacers` to include the new spacer rows in that map.

## The search panel selects its field on every key

`gpui-base` 0.13.0's `set_search_query` writes the session's `anchor_offset`: the top of the viewport when the query changes, `None` when it does not. `gpui-component` 0.13.0's overlay (`src/input/overlay.rs`, `InputOverlayHost::sync`) re-shows the search panel when the anchor changes, which selects the field. The panel calls `set_search_query` on every key and once more on re-show, so the anchor flips each key and each key replaces the one before. triad's patch to `vendor/gpui-base` leaves the anchor to `open_search` (`PATCHES.md`).

## A button's tooltip cannot be styled

`gpui-component` 0.13.0's `Tooltip` draws 14 px text (`text_sm`) on the default line height (`src/tooltip.rs`). `Tooltip` is `Styled`, so a tooltip triad builds takes `merge_app::tooltip`'s style. `Button::tooltip` and `tooltip_with_action` build their own `Tooltip`, and the `tooltip_builder` that would take triad's is private (`src/button/button.rs`). A button with a tooltip sits in `tooltip::wrap`, a box as large as the button that shows triad's tooltip.

## The Kotlin highlight query does not compile

`gpui-component`'s `src/highlighter/languages/kotlin/highlights.scm` names `interpolation_identifier_start` and other nodes that `tree-sitter-kotlin-sg` 0.4.0, the grammar it links, does not have. The query fails to compile, and Kotlin text shows plain. triad registers Kotlin again with `tree_sitter_kotlin_sg::HIGHLIGHTS_QUERY` (`Language::highlight_query`, registered by `merge_app::syntax::register_queries`).
