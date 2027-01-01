# gpui-kit issues

This file lists the known problems in `gpui-kit` 1.1.0 (upstream commit `69b14e8f8481e4e675b179c38dfff33e29b304f5`) and the GPUI 0.3.0 crates that it uses that affect triad. It gives the answer of triad to each problem. `vendor/gpui-base/PATCHES.md` lists the patch.

## Range fills cover only the text extent

`RangeDecorationStyle::Fill` paints the extent of the glyphs. Thus a short line gets a short band. The upstream gutter decorations have no text labels and no click events. The vendored `gpui-base` of triad adds `RangeDecorationStyle::FullLine` and `GutterMark` ([PATCHES.md](../vendor/gpui-base/PATCHES.md)).

## The editor highlighter compiles its query on the UI thread

`TreeSitterInputHighlighter::new` compiles the highlight query of its language for each editor, on the UI thread. Swift takes 128 ms, TypeScript 33 ms and Rust 15 ms. triad installs its own chunked highlighter in each editor, which builds its grammar off the UI thread (`DESIGN.md` §F4.1).

## The tests of the published crate do not compile

The published crate does not include the workspace README that the `TextView` tests include. The vendored tests use the README of the crate.

## Popup menus have one size

The `PopupMenu` of `gpui-component` has a `size` field and 20 px rows for `Size::Small`, but no setter. Each row sets `text_sm()` (14 px). Thus a toolbar menu is larger than the labels of the toolbar. Custom element rows can set their own text, but they lose their accessible names. triad draws its toolbar menus itself on the `Popover` of gpui-base (`merge_app::menu_button`).

## Accessibility text in large editors

An editor with an active accessibility client exposes text runs and its selection. Above 1 MiB, the editor exposes an excerpt of up to 4 KiB around the caret.

## Soft wrap at start-up

Soft wrap is on by default in `EditorState`. It wraps all lines before the first frame:

| Lines | First frame, wrap on | Memory, wrap on | First frame, wrap off |
|---|---|---|---|
| 100k | 2.7 s | 570 MB | 202 ms |
| 1M | 26.6 s | 4.8 GB | 687 ms |

triad sets soft wrap off. It lets the user set it on only up to `SOFT_WRAP_MAX_LINES` (DESIGN.md §A6.2).

After a change of width, the editor wraps the lines on the screen immediately and the other lines over the next frames, with 4 ms for each frame. Until the editor wraps a line, the row count of the line is an estimate or its old count. The diff window levels its panes again each time that `DisplayMap::version` changes.

## Scroll bounce

In `gpui-base` 1.1.0, rounding does not stretch the scroll edge, and the edge gets a throw only when it is stretched. The triad tests of both behaviours stay in the vendored copy ([PATCHES.md](../vendor/gpui-base/PATCHES.md)). [scroll-debugging.md](scroll-debugging.md) gives the failures and how to make them occur again.

## Editors scroll on both axes at the same time

An editor applies both parts of each wheel packet. It has no axis lock and no setting for one. Thus the drift of a vertical trackpad scroll moves the text sideways. The vendored `gpui-base` of triad adds `EditorState::set_sideways_filter`. triad uses it to make the left edge sticky (DESIGN.md §A6.3).

## The search panel has a fixed style

The `SearchPanel` of gpui-component (`input/search.rs`) draws the editor search with its own sizes. It uses 14 px text, 12 px side padding and a field of full width. It takes no style from the editor. The crate is not vendored, so the 12 px chrome of triad cannot change it. Its layout already follows the buffer search bar of Zed.

## The catalogue of gpui-component does not have most triad languages

gpui-component labels its own text through its `rust-i18n` catalogue, `locales/ui.yml`. Examples are the Replace buttons of the search panel and the right-click menu of a field. The catalogue holds English, Brazilian Portuguese, Chinese, French, Korean and some Italian.

triad gives its own catalogues to gpui-component through `gpui_component::_rust_i18n_extend` (`DESIGN.md` §E3.6). rust-i18n 4 generates this hook and hides it from the docs. If a release renames or removes the hook, the triad build fails. The alternative is then a vendored copy of gpui-component with the translations added.

## Behaviour that triad uses

These facts about GPUI and the editor are easy to miss. A test or a measurement against `gpui-kit` checked each of them.

- **Frames.** `cx.notify()` in `render` does not schedule a new frame. Use `window.request_animation_frame()`.
- **Edits.** The editor reports each edit to its highlighter as an `InputEdit`: `start_byte`, `old_end_byte`, `new_end_byte` and row/column points. It also reports one empty edit at its first parse. Ignore that edit (the `recorder` of `merge-app` drops empty edits). triad reads edits through the `EditObserver` of the patch. Thus the highlighter slot stays free for syntax.
- **Range decorations follow edits** by the rules of Monaco. An insertion at an edge does not make the range larger. The editor drops a decoration when its range becomes empty. The core keeps its own region list and never counts decorations.
- **Undo.** triad registers a binding for ⌘Z in the key context of the result, after the binding of gpui-component. This binding has priority over the `Undo` of the editor. The undo of the editor never runs, and the history of the core takes all undo commands (spec §4.4).
- **The caller waits.** When the caller runs `triad.app/Contents/MacOS/triad-merge` directly, the caller waits until the window closes. git and jj must have this. `open triad.app` does not wait.
- **No unsafe from macros.** The macro output of GPUI and gpui-component (`actions!`, element builders, `#[gpui_kit::test]`) compiles under `unsafe_code = "forbid"`.
- **Headless tests** run under nextest without a display, through the `test-support` feature of gpui-kit.
- **Linux build packages:** `pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libfontconfig-dev libfreetype-dev libasound2-dev libzstd-dev`.
- **The `diff` module of gpui-component** is a read-only, virtualized viewer of unified patches. It has no three-way model and no edits. It shows how gpui-component renders diffs. It is not correct for the panes of triad.
- **Start-up stop at 1M lines.** Early GPUI measurements showed a stop of about 195 ms near the start of a 1M-line run. Nobody found the cause. If one shows in `script/measure-app`, profile the first frames before you look for the cause in triad code.

## Accessibility gaps

- **No live-region builder.** The element API of GPUI has no setter for the `Live` property of AccessKit. Thus a screen reader does not announce a change to the status bar. It reads the new text when the user moves to it. `A11ySubtreeBuilder::parent_node` gives access to the raw node, so triad can set `Live` itself (`PLAN.md` §J2). The macOS adapter announces a change of value, not of label.
- **Range decorations are only visual.** The editors expose their text, but not the region bands or gutter marks. Thus a screen reader cannot tell which result lines are in a conflict, other than through the conflict markers in the text. The change bands of the diff window are also not visible to it. Synthetic nodes can expose them (`PLAN.md` §J3).
- **`uniform_list` takes no role** and builds only the rows on the screen. triad wraps the rows of the merge window in a table that gives the total row count. But a screen reader sees only the visible rows and cannot scroll the list itself. `on_a11y_action` can take the scroll actions (`PLAN.md` §J4).
- **The test platform has no AccessKit adapter.** Thus `Window::debug_a11y_tree_json` stays empty in headless tests. The triad tests read the role, label and toggled state that gpui-kit records for elements marked with `test_support()`.

## The load-time constructor

`gpui_platform_macos` 0.3.0 runs `build_classes` as a `#[ctor]` when the process loads, in each binary that links GPUI. It uses `NSView`, and the `+initialize` of `NSView` reads user defaults. On macOS 27.2, its time is not visible: `triad-merge --version` takes 7.0 ms (debug build, hyperfine, 20 runs).

## Key bindings

`KeyBinding::new` takes a `&'static str` and does not resolve `secondary-`. triad builds the bindings from the settings with `KeyBinding::load` (`keys::binding` in `merge-app`).

## TSX and C++ highlight queries cover part of the language

`tsx` comes with only `tree_sitter_typescript::HIGHLIGHTS_QUERY`. These are the 35 lines that `tree-sitter-typescript` adds to the query of JavaScript. Comments, strings and most keywords get no colour. At start-up, triad registers `tsx` again with the highlights and injections that gpui-component gives `typescript`.

`cpp` has the same problem. `tree_sitter_cpp::HIGHLIGHT_QUERY` holds only the 70 lines that `tree-sitter-cpp` 0.23.4 adds to the query of C, as its `tree-sitter.json` lists them. Comments, strings and the keywords of C get no colour. At start-up, triad registers `cpp` again with `tree_sitter_c::HIGHLIGHT_QUERY` (MIT), followed by the query of C++.

The highlighter of the editor builds one query from the injections, locals and highlights. It disables only the injection patterns (`build_for_language`). The locals patterns stay on and capture before the highlights. Thus a JavaScript or TypeScript identifier gets `@local.reference` in place of `@variable`, and the theme gives `@local.reference` no style. The top panes of triad run the same query, so the panes agree with the editors.

## Injection parses have a wall-clock limit

When the caller sets a parse deadline, gpui-component 1.1.0 gives each injection parse 20 ms (`INJECTION_PARSE_TIMEOUT`, `src/highlighter/highlighter.rs`). At the timeout, it drops the layer. The macro bodies of Rust are injections, so their styles change with the machine load.

Some tests compare the chunked highlighter of triad with `SyntaxHighlighter`. When the CPU is saturated, they fail in 7 runs of 8, each at a line in a macro body. `.config/nextest.toml` runs them alone, which removes the load of other tests. Load from outside the suite can still make them fail.

## Linux: a Wayland compositor without a seat

`gpui_platform_linux` 0.3.0 returns an error from the Wayland client when the compositor has no `wl_seat`. triad has not run against such a compositor. The headless backend of Weston has no seat. Desktop compositors have one, so this occurs only in headless test setups. `script/linux/smoke` uses sway.

## Linux: modifiers before a keymap cause a panic

`gpui_platform_linux` 0.3.0 unwraps `keymap_state` on `wl_keyboard::Event::Modifiers` (`src/linux/wayland/client.rs`). A virtual keyboard without a keymap sends modifiers first. `wtype -s` holds such a keyboard open. Desktop compositors send the keymap first, so this occurs only in test setups.

## Linux: the client-side frame takes part of the window

Under client-side decorations, as on GNOME Wayland, gpui-component 1.1.0 draws the frame in `window_border` (`src/window_border.rs`). It adds a 20 px shadow and a 1 px border on each side. The frame takes this space from the size at which the window opens, and GNOME draws no title bar. Thus a window of fixed size clips its content. A window that expects the title bar of the system has no close button.

Each window measures the space that the frame takes and becomes larger by that amount. A window without a toolbar draws its own title bar in that space (`decorations`, `docs/STYLE.md` § Window sizes).

## Linux: the fallback prompt

The `FallbackPromptRenderer` of GPUI cuts a detail that is wider than its card. It draws a white card in all themes and takes no keys. `merge_app::prompt_view` replaces it through `App::set_prompt_builder`.

## Linux: a D-Bus message can stop the connection

`zbus` before 6.9.0 stops the read of a connection when the header of a message has an unknown field (RUSTSEC-2026-0724). Another program on the bus can thus disconnect triad from it. Accessibility, portals, notifications and the keyring can then stop until triad starts again. The advisory applies to Linux only, and tells of no access to data.

`Cargo.lock` has two affected versions:

- `zbus` 5.19.0 has no fixed release in version 5. `gpui_platform_linux` 0.3.0 gets it through `accesskit_unix` 0.22 and `ashpd` 0.13. A new release of `gpui_platform_linux` must remove it.
- `zbus` 6.8.0 has the fix in 6.9.0. `cargo update zbus@6.8.0` takes that version from 2026-12-29, when it is older than the limit of `global-min-publish-age`.

`deny.toml` ignores the advisory for both versions. Remove the entry when `Cargo.lock` has only `zbus` 6.9.0 or later.

## Linux: an empty X11 window on the software Vulkan of Mesa 23

The window stays empty on X11 when the only Vulkan driver is the software renderer of Mesa 23. Ubuntu 22.04 without a GPU driver has Mesa 23.2.1. GPUI opens each X11 window with a 32-bit visual, and this driver shows nothing in such a window. `sort_adapters` in `gpui_renderer_wgpu` 0.3.0 (`src/wgpu_context.rs`) puts Vulkan before GL, also when the two are software renderers. GPUI has no setting for the order.

triad has no fix. To get a window, start triad with `VK_ICD_FILENAMES=/nonexistent`, which hides Vulkan, so that GPUI uses GL. `script/linux/smoke` does this for X11. Thus the smoke test does not find this problem.

The test of the AppImage catalogue runs on Ubuntu 22.04 with Xvfb. It fails on the empty window ([pull request 14962](https://github.com/AppImage/appimage.github.io/pull/14962)).

A possible fix is a vendored `gpui_renderer_wgpu` with one more arm at the start of the `backend_priority` match in `sort_adapters`:

```rust
wgpu::Backend::Vulkan if info.device_type == wgpu::DeviceType::Cpu => 2,
```

GL then comes before software Vulkan, and hardware Vulkan stays first. With this change, the smoke test passes on X11 without `VK_ICD_FILENAMES`, and on Wayland. At each GPUI upgrade, examine if the release fixes the order. After a fix, remove `VK_ICD_FILENAMES` from `script/linux/smoke`.

## macOS: a mixed toggle reads as on

Both locked versions of `accesskit_macos` give `accessibilityValue` as `toggled != Toggled::False` (`src/node.rs`). Thus `Toggled::Mixed` reads as 1, the same as on. VoiceOver speaks a mixed toggle as selected. triad reports off for the pick targets of an unresolved conflict and names the state in the label.

## macOS: the disabled flag of a menu item has no effect

`gpui_platform_macos` 0.3.0 sets `setEnabled(!disabled)` on each menu item (`src/platform.rs`). But the menus keep the autoenabling of AppKit, so `validateMenuItem:` decides. It asks if the focused window takes the action of the item, and it ignores the flag. The title-bar menu on Linux and Windows obeys the flag. triad does not show an item that cannot run, such as View → Blame without line origins (spec §7.3). It registers the action of the item only while the action can run.

## Spacers refresh during layout

The editor asks its `SpacerProvider` during layout. A reload restores the viewport from the display map before that layout. triad calls `InputBaseState::ask_spacers` from the patch to put the new spacer rows in that map.

## The search panel selects its field at each key

`set_search_query` in `gpui-base` 1.1.0 writes the `anchor_offset` of the session. The value is the top of the viewport when the query changes, and `None` when it does not change. The overlay of `gpui-component` 1.1.0 (`src/input/overlay.rs`, `InputOverlayHost::sync`) shows the search panel again when the anchor changes, and this selects the field. The panel calls `set_search_query` at each key and one more time when it shows again. Thus the anchor changes at each key, and each key replaces the key before it. The triad patch to `vendor/gpui-base` lets only `open_search` set the anchor (`PATCHES.md`).

## The tooltip of a button has a fixed style

The `Tooltip` of `gpui-component` 1.1.0 draws 14 px text (`text_sm`) on the default line height (`src/tooltip.rs`). `Tooltip` is `Styled`, so a tooltip that triad builds takes the style of `merge_app::tooltip`. `Button::tooltip` and `tooltip_with_action` build their own `Tooltip`. The `tooltip_builder` that could take the triad tooltip is private (`src/button/button.rs`). Thus a button with a tooltip is in `tooltip::wrap`, a box the size of the button that shows the triad tooltip.
