# UI style

The windows of triad are compact and quiet, in the manner of Zed. This file sets the defaults for type, size, spacing and colour in `merge-app`. If a view does not follow them, a comment in the view gives the reason.

The reference is Zed, checked out at `~/Documents/dev/other/zed`. Its `ui` crate sets the scale (`crates/ui/src/styles/`: `TextSize`, `IconSize`, `DynamicSpacing`) and the components (`crates/ui/src/components/`: `list/list_item.rs`, `context_menu.rs`, `button/`). Its panels set the layout of a window that shows lists: `crates/git_ui/src/git_panel.rs` and `crates/project_panel/`.

## Working from Zed

Before you build or change a view, find the Zed view that does the same job. Read how it draws: its heights, padding, colours, icons and keys. Copy that, in the triad sizes below. Copy the job, not the look of one theme. A colour comes from the theme, never from a literal that Zed shows.

- Where Zed and this file are different, this file has priority.
- Where this file says nothing, Zed decides. Add the choice to this file in the same change.
- If a view follows neither, a comment in the view gives the reason.

| triad view | Zed view to read |
|---|---|
| A tool window: title bar, list, status line, footer | git panel (`git_panel.rs`), project panel |
| A list row, a heading | `ListItem`, `ListHeader`, the entries of the git panel |
| The state of a file | `GitStatusIcon` (`crates/git_ui/src/git_ui.rs`), `path_formatted` of the git panel |
| A menu | `ContextMenu` |
| A dialog, a prompt | the modals in `crates/ui/src/components/modal.rs`, `crates/ui_prompt` |
| A tooltip | `Tooltip` (`crates/ui/src/components/tooltip.rs`) |
| A button | `Button` and `ButtonLike` (`crates/ui/src/components/button/`), the buttons of the settings window (`crates/settings_ui`) |
| A choice of one value from a few | `ToggleButtonGroup` (`crates/ui/src/components/button/toggle_button.rs`), as `crates/git_ui/src/git_picker.rs` uses it |
| The toolbar | the toolbar items of the editor, `crates/editor/src/items.rs` |

## Units

A px is the `Pixels` of GPUI, a logical pixel. On macOS it is a point. The settings of the spec in points map to `px()` without change. Each size in this file is the size at the default base size (§ Scale), where one rem is 16 px. Spacing helpers follow Tailwind: `gap_1` is 4 px, `gap_2` 8 px, `p_3` 12 px, `gap_4` 16 px. Sizes are on a 4 px grid, with 2 px for insets.

## Scale

The `font-size` setting is the base size of the windows, 10 by default and 6 to 24. Each other size follows it in proportion. At 20, each size in this file is two times as large.

`scale::install` makes the base the `font_size` of the theme: 1.6 times the setting, so 16 px at the default. The `Root` of gpui-component gives it to each window as the rem. The radii of the theme follow it too.

- Give each length as a `Rems`, through `scale::at_base`: `at_base(24.)` is 24 px at the default. The Tailwind helpers (`gap_2`, `text_xs`) are rems already.
- Use `scale::pixels` where GPUI takes only pixels, such as the size of a window.
- A component that sets its padding in pixels gets one in rems: `scale::small_field` for an input.

These sizes do not follow the base:

- borders, dividers and the caret, which are 1 px
- shadows
- the `window-size` setting, which has its own points
- the traffic lights of macOS and the window buttons of Windows, which the system or gpui-component sizes
- the padding of a text area at the left and right of its text, which gpui-component fixes at 8 px

`script/test-scales` opens each window at sizes from 6 to 24 and measures each element against its size at the default. It also checks that each control is in a window of 1280 × 740 px. The commit gate and the push checks leave these tests out.

## Type

| Use | Size | Helper |
|---|---|---|
| Dialog and menu text, tab labels, field labels, errors | 12 px | `text_xs()` |
| The base text of a window, under its controls | 14 px | `text_sm()` |
| Toolbar labels, the conflict badge, and the menus that the toolbar opens | 0.84 of the base, 8.4 px by default | `Typography::toolbar_size` |
| Editor and pane text | the `font-size` setting, 10 px by default (spec §6.4) | `Typography` |

Chrome uses the UI font of the theme, as Zed does: the toolbar, the headings, the status bar, the dialogs and the tool windows. The panes and editors use the `font` setting. If it is not set, they use the monospace font of the theme (`Typography::editor_font`). An ID on its chip uses the monospace font of the theme (§ Controls).

The scale of Zed is 14, 12 and 10 px. The chrome of triad uses 12 px. Two settings set the size of text:

- `font-size` sets the editors and panes, and is the base of each other size (§ Scale).
- `toolbar-font-size` fixes the text of the toolbar, its badge, its menus and the labels of its Save and Save & Exit buttons. They use one value, so they change together.

Other chrome sizes are constants in rems. Secondary text, such as field labels, uses `muted_foreground`. Text has normal weight. Semibold marks a heading: the heading of a pane, the message of a prompt, the group heading of a list. Italic marks deletion notes and spacer notes.

## Errors

### Place of a message

The place of a message tells what it is about, as in Zed and quickjj.

| Message | Place |
|---|---|
| Work of the user that failed | A card at the lower right (§ Cards) |
| A save that failed, or another question that must have an answer | A prompt |
| A problem that stays until its cause goes away, such as a file watch that stopped | The status bar or the status line, with a warning icon |
| A state of the content with actions, such as conflict markers in a file | A banner over the panes |
| Progress, a result, or the reason why a button is off | The status line, or the status bar |
| An error in a field or in the open dialog | Next to the field |
| Content that triad cannot show, such as an image it cannot read | In the place of that content, as alert text |
| Work that the user cancelled | No message |

- **Reason:** give the full reason. If the place cuts the text, one action shows all of it. The user can copy each error.
- **Field:** the user corrects the error in that field, so the text stays there. A card puts the reason far from the field.
- **Cancel:** a file dialog that fails is a failure, not a cancel.
- **Prompt:** use `alert::ask`. It adds Copy Message after the answers.
- **Log:** work that the user started never fails only in the log.
- **Close:** if a write fails while a close waits, the window stays open with the reason. Never report success for a write that failed.
- **Host:** `End::problems` of `triad-embed` holds each problem that the user did not read. The user read a message when they closed it or answered it. A message that is still open when its window goes counts as not read.
- **Keys:** the user can get to each message and its buttons with the keyboard. Enter on a button with the focus presses that button, never the default action. Buttons in a view that binds Enter are in the `TriadButtons` key context.

### Cards

The figures are those of `MessageNotification` in Zed (`crates/workspace/src/notifications.rs`), and quickjj has the same card.

- **Place:** over the lower right corner of the content, 12 px from the edges and above the status bar. In a tool window, the card covers part of the footer. The card is opaque and is drawn after all other parts of the window. No pane moves. Cards are 8 px apart, with the newest at the bottom.
- **Card:** 448 px wide, or the width of a smaller window. It is a raised surface (§ Elevation) with a padding of 12 px and gaps of 8 px.
- **Content:** a 12 px error icon in `danger` on the first line, then the reason in `foreground`. If the reason does not tell what failed, a title is above it in `foreground`, and the reason is in `muted_foreground`. The text wraps. It is at most 60 % as tall as the window, then it scrolls.
- **Buttons:** **Copy Message** and **Close** are icons at the upper right. Other buttons are below the text, 4 px apart.
- **Keys:** F6 goes to the card. Tab goes to its buttons. Escape closes the card, and the list gets the focus again.
- **Life:** a card stays until the user closes it or starts the same work again. A new failure replaces the one before it of the same work.

### Text of an error

Each error and warning uses `alert::style`: 12 px chrome text on 16 px lines, as in a tooltip and the status bar. The text wraps and has a status colour. An error on the background is `danger`, with the accessible role of an alert.

A banner across a window uses `alert::banner_style`. It has a `danger` fill, or `warning` for a warning. Its text has the almost black colour of the theme: `foreground` in a light theme and `background` in a dark theme. The reason is that `danger_foreground` and `warning_foreground` of the theme are below 4.5:1 on those fills. The banner keeps 12 px text in a window whose base text is the text of the editor.

The button of a banner, such as Resolve in the diff window, is an outlined text button, 8 px after the text. It has `foreground` text on the `background` of the theme, so it is easy to read on the fill in both themes.

A note, a banner, a status line and an empty list have no full stop at the end. Each one is one statement. Join two parts with a colon, such as `New conflict in CHANGE: undo, or run triad-merge stack`. A note of more parts puts each part on a line of its own. A place that holds one line shows the parts with ` · ` between them. The text of a dialog is sentences, with full stops, as macOS and Zed write it. A note in the title bar of the split and absorb windows fits that line at the default window width in each language. `route_host::tests` checks each note against a budget: 6.5 px for each narrow character and 12 px for each CJK or Hangul character. A debug build logs a warning when a note is wider than its line in the real font.

A dialog keeps space for one line of error under its fields. Thus a short error shows completely, and the controls do not move when it shows. A longer error scrolls in that space.

A message never goes to a window that the user cannot see. Examples are a window under a different window, such as a tool window behind the merge window that it opened. Other examples are a window that is minimised or that closes. The message goes where the user sees it: in a banner or the status line of the visible window. A test makes sure that it shows there.

## Surfaces

The panes and the lists are on `background`. The chrome round the panes is on one shade, `pick_list::shade`: `muted` in a light theme, and `muted` at 60 % over the background in a dark theme. This chrome is the title bar, the pane headings, the top of the column between the panes, the status bar, and the header of the files in converge. A 1 px `border` is between two surfaces. Muted text on the shade is `pick_list::shaded_muted`, because `muted_foreground` is below 4.5:1 there.

## Pane headings

Each pane of the merge, diff, split and absorb windows has the heading `window::pane_heading`, on the shade (§ Surfaces). The panes of the image window have a heading of the same height and shade.

- It is 26 px tall (`HEADING_HEIGHT`), with room for an 18 px button. It is taller when the text size makes its line taller.
- The chip of the role, and the number on a collapsed pane, have a fill of the tone at 18 %. The text has the hue of the tone. Where the tone is less than 4.5:1 on that fill, the text takes the nearest lightness that gives 4.5:1 (`contrast::readable`). This also applies to a colour that a user sets.
- Its text and its buttons are 12 px in from the sides, so the text aligns with that of a list header.
- A 2 px bar in the tone of the pane is at its foot. The bar and the shade go across the window without a break.
- The column between the two panes of a diff is 28 px wide, for the copy buttons. When neither pane takes a copy, as in split and absorb, it is only a 1 px `border`.

## Controls

- **Text button.** A text button is `button::outlined`, after the `Button` of Zed at `ButtonSize::Default` in `ButtonStyle::Outlined` with a `LabelSize::Small` label. It is 22 px tall, with 4 px side padding and a 12 px label. It has a faint 1 px edge: `border` at 85 % of the distance from the background, one step lighter than a divider. The `border.variant` of Zed is at one third of the distance. The edge of triad is stronger, so it stays visible on a white dialog. On hover, the edge changes to `input` over `input` at half strength. The default variant of gpui-kit at `.xsmall()` gives the hover, label and padding. The module sets the height and the edge at rest.
- **Default action.** A button that finishes a dialog or writes from a tool window is `button::default_action`. In a prompt, Enter selects it. It is the outlined button on a light grey fill: `muted` at rest, `secondary` on hover and `secondary_active` while pressed. Its label has the text colour. Zed tints the default action of a prompt in its accent colour. triad keeps it grey, because the accent is too strong on a small dialog. A dialog or tool window has a maximum of one. A button that only shows something, such as Preview Save, is outlined.
- **Write buttons in the toolbar.** The merge window, Select changes and the windows of `stage`, `unstage` and `discard` show Save and Save & Exit at the right end of the toolbar, after the conflict badge, one group apart. Save is an icon button, the Lucide `save` of the split window. Save & Exit is the default action, a text button 22 px tall with its label in the toolbar text. Their tooltips show the keys. A read-only merge window does not show them. The split and absorb windows keep their write buttons in the title bar, which every tool window draws.
- **Icon and toolbar buttons.** An icon button and a toolbar button are `.ghost()` and `.small()`. They are transparent, with the `accent` of the theme on hover, as the `IconButton`s of Zed are subtle. Each `Input` is `.small()`. That size gives 14 px text. The description fields of the split, absorb and converge windows are in lists of 12 px text, so they take `pick_list::field_text`: 12 px on 16 px lines. A field of one line is 24 px tall.
- **Move pill.** A pill over one end of a moved block is a `move_pill::move_pill`. § Moved blocks tells where it goes.
- **Menu.** A menu is a `menu_button::MenuButton`, or a `menu_button::RightClickMenu` for a right-click. It has 20 px rows, a 12 px icon, the label and the key of the action, in the text size that it gets. A row that toggles a state is a checkbox row, with a tick after its label while the state is on. The `PopupMenu` of gpui-component has 26 px rows with 14 px text, and triad cannot make them smaller (`docs/gpui-kit-issues.md`). The tooltip of a menu goes through `MenuButton::tooltip`, which hides it while the menu is open, as Zed does.
- **Heights.** A text button is 22 px. An icon button or input is 24 px. A list row is 24 px. A title bar is 34 px. The header of a list in a window is 32 px. A menu row is 20 px. A tab is 22 px, in a 2 px inset.
- **Button icons** have the size of the button.
- **Tooltip.** A tooltip is `tooltip::tooltip`, after the tooltip of Zed. It has 12 px text on 16 px lines, 4 px above and below, and 8 px at the sides. It is at most 384 px wide, on the popover surface of gpui-kit with its border and shadow. Zed stops at 288 px. The widest line of triad is a full commit ID. An element gets the tooltip through `tooltip::build`, or `build_with_action` to show the keys of an action. A gpui-kit button builds its own tooltip, and triad cannot change its style (`docs/gpui-kit-issues.md`). Thus a button with a tooltip is in `tooltip::wrap` and never calls `Button::tooltip`.
- **Placeholder heading.** If the text of a heading is in place of missing content, such as `(no description set)`, the heading shows it muted, at normal weight.
- **ID chip.** A change, commit or operation ID is `id_chip::id_chip`. It shows 8 characters (spec §6.5) at normal weight, in the monospace font of the theme.
  - Size: 10 px in a list, because that font looks larger than the UI font next to it. In a pane heading and in the origin column, it has the chip text size. The text is 4 px in from the sides of a chip with the radius of the theme.
  - Background: the `color-change-id`, `color-commit-id` or `color-operation-id` setting. By default, these are shades of the magenta and blue that `jj log` gives a change and a commit, and grey for an operation. Thus an operation does not look like a commit.
  - Text: the hue of the background at 25 % lightness, or at 85 % on a background below 50 %. This gives 4.5:1 on the defaults, and on each pale or dark colour that a user sets.
  - The prefix that is sufficient to name the commit (spec §6.5) is bold, at 12 % or 97 % lightness. The rest has no space to fade and stay easy to read.
  - Each list, each pane heading and the origin column use the chip. In the origin column, the chip is on the first line of each run of lines from one commit. Its background tells the changes apart, not the kind of ID (`id_chip::series_chip`). Each change takes the next hue, one golden angle from the last, in order of appearance. The change has that hue in all panes until the window closes. `@` takes no hue: it shows as a row mark, `@` on `pick_list::MARKED_BAND` in the text colour of the theme. The three colour settings do not apply there. It is 1.5 times its text size tall, with at least 1 px of the row over and under it, so the chips of adjacent rows stay apart. It has no menu.
  - Run line: in the origin column, a 1 px line goes from the middle of the chip down to the last line of the run, as the stem of an `I`. The `@` chip is centred in the width of an 8-character ID, so all the chips and lines of a column share one axis. The foot is 7 px wide. The space under the foot is the space over the chip, so adjacent runs stay apart. The colour is the hue of the chip, or the lime of the mark for `@`, at 55 % saturation. The lightness is 38 % in a light theme and 60 % in a dark theme, at least 3:1 on the background (`id_chip::series_line`).
  - Right-click menu: `id_chip::copyable` gives a chip the compact menu that copies its IDs in full (spec §6.5). It is a `menu_button::RightClickMenu`, with the rows of a `MenuButton` in 12 px text and a copy icon. The chips of the origin column have it too. The ID of a chip in a row or heading is `id_chip::chip_id(n)`, counted from 0 across the parts of the row. A host with its own right-click menu adds the rows of `id_chip::copy_items`.
- **Standing choice.** Some lists show the choices for a row of a different list, as the commits of absorb are the choices for a hunk. Such a list outlines the standing choice with `pick_list::choice`. The outline is 1 px of the `list_active_border` of the theme, mixed one quarter toward `foreground`, at least 3:1 against the background. The selected fill marks only the row where the keys operate. Each choice is a card (§ Tool windows, Commit cards). A choice row that a click acts on, such as a new commit, whose click puts the caret in its description, takes the `muted` fill of the theme on hover, a neutral grey. A row that a click does not act on, such as an existing commit in absorb, `@`, or the row over the panes, shows no hover (`pick_list::inert`). A card that is not the standing choice has a 1 px `border` edge. On hover, that edge is `border` mixed 35 % toward `foreground`. The outline lies over the row, so it takes no room. A new commit's outline goes round its row and its description field.
- **Row button.** The button of a row is after the other parts of the row, in its 8 px padding, through `pick_list::row_with`. It is a 24 px icon button whose tooltip is also its accessible name. In absorb, it is the Lucide `file-diff`, `Open in the diff window`. In history, it is `git-compare`, `Compare with the current file`. It shows on each row. A key does the same on the selected row, and the tooltip names the key. In absorb, a double click on the row also does the same. In history, a click opens the change of the version, and the compare button and Space open it against the current file.
- **Segmented control.** A choice of one value from a few is `button::segments` of `button::segment`, after the `ToggleButtonGroup` of Zed. In the converge window, it chooses the copy that gives a value.
  - Each segment is 22 px tall with a 1 px `border`, and adjacent segments share one edge. A control wraps when it is wider than its row. In converge, `/0` to `/9` fit on one row. The label is 10 px in the monospace font, as an ID on its chip.
  - The selected segment has the colours of the chip of a commit ID and a 10 px tick. The other segments keep the room for the tick, so a choice moves nothing. They are muted, on the window background.
  - A choice in words is `button::word_segment`: 12 px in the UI font, as a text button. Its selected segment has `list_active_border` at 25 % over the background, the `foreground` text and the same tick. The text of the other segments is in the middle, and a choice moves no edge. Only the two ends of the control (`button::word_segments`) have round corners, as in Zed. Zed also tints a selected toggle with its accent. A host gets it as `triad_embed::segment`.
  - The control has no selected segment while the value needs a choice. The status line names the value, so the row has no text for it.
  - The label is short, such as `/0`. The tooltip tells what the segment takes, then gives the value in full. The accessible name also gives the value.
  - Do not use a glyph in a label, such as `●` and `○`, to show a choice. It does not look like a control, and the unselected glyph looks off.
- **Reason of a proposal.** The reason that `--note` gives is a `pick_list::note`: muted text that wraps. In the split and absorb windows it is under the row over the panes. In the converge window, it is under the row of its value, at the left edge of the form, and starts with `Agent’s reason:`. The label tells the user who wrote the text.
- **Row mark.** Some headings and rows have a mark: the `@` of jj in the stack, absorb, evolog and converge windows, or `current` on the current version of an evolog when that is not `@`. The mark is before the lead of the row, on `pick_list::MARKED_BAND`: lime at 35 % strength, with 4 px on each side and the radius of the theme. The heading of a pane that shows `@` has the same mark, 4 px before its ID chip, in the chip text size. Only the chips of its IDs share the row with it.
- **Corners.** Corners use `theme.radius`, 4 px. This is the `rounded_sm` of Zed on its buttons, list items and inputs. `corners::install` writes it into both theme files, over the 6 px of gpui-component. Dialogs, menus and other raised surfaces use `theme.radius_lg`, 8 px, the `rounded_lg` of Zed (§ Elevation). An element in a rounded element uses the outer radius minus the inset. For example, a menu row 4 px inside the edge of the menu uses 4 px.

## Tool windows

The directory, stack, history, evolog, absorb, split and converge windows use `tool_window` and `pick_list`, after the git panel of Zed. A new window that shows lists also uses them.

- **Frame.** `tool_window::frame` fills the window with the background of the theme, at 12 px text. It holds the `TriadToolWindow` key context. The name of each key context starts with `Triad`, so that no key acts in a window of another application (`DESIGN.md` §A6.4). Escape in a list, Cancel (⌘W) and Save & Exit (⌘Q) close the window through the same check as its close button.
- **Title bar.** The window draws it (§ Title bar), and it holds the title, the summary and the buttons, 8 px apart.
  - At the left: the title in `foreground`, then a muted summary that counts what the list holds, such as `10 files` or `4 commits`.
  - A title that is too long ends in an ellipsis. In a narrow window, the title gives up its width first, then the note, then the summary. The buttons keep their width.
  - At the right: the buttons, 4 px apart, 12 px in from the side, or from the window buttons. Refresh is first, then the buttons of the window.
  - Refresh is a 24 px icon button, the Lucide `refresh-cw`, through `tool_window::refresh_button`. Its tooltip `Refresh` is also its accessible name.
  - A button that only shows something is outlined. The button that writes is the default action.
- **List header.** A list that is not the only list of its window can have a header (`tool_window::header`). It is 32 px tall over a 1 px `border`, 12 px in from each side, with a muted summary at the left and buttons at the right.
- **Status line.** It is under the title bar, 12 px in from the sides, with 4 px above and below, on 16 px lines. It wraps. In the split and absorb windows, the status line is in the title bar, at the right of the summary and before the buttons, so the lists start under the title bar and never move. There it takes one line, which ends in an ellipsis. Its tooltip and its accessible name give the whole text. A warning has the warning fill with 4 px at each side. An outcome is muted. An outcome that gives the user something to do, such as a new conflict, is a `warning` banner. A failure is a card (§ Cards).
- **Lists.** They fill the space under the title bar, with an inset of 4 px, so that the round corners of a selected row show. Two lists next to each other, as in absorb, have a 1 px `border` between them. The list takes the focus when its window opens. ↑ and ↓ move the selection, Enter opens the selected row, and the selection scrolls into view. The fill of a selected row is `list_active_border` of the theme at 50 % strength. It is at least 1.5:1 against the background. Muted text on it is `muted_foreground` mixed 40 % toward `foreground`, 4.5:1 or more.
- **Scrollbar.** A list whose rows are taller than its space has a vertical scrollbar at its right edge (`pick_list::with_scrollbar`). The bar shows all the time, so the user sees that there are more rows. A list that fits has no bar. The bar is 12 px wide, the inset of the list and the padding of a row, so it covers no text. The rows keep their height and never shrink to fit.
- **Rows.** `pick_list::row`: 24 px tall, with 8 px side padding, so that its text aligns with the text of a list header at 12 px. Then these parts, 8 px apart: a status icon, the lead, the main text, and a muted trail such as a state or a count. The main text ends in an ellipsis when it is too long. The IDs of the lead are on their chips (§ Controls). The rest of the lead, such as a time, is muted. A heading with indented rows under it is semibold.
- **Row end.** When the rows of a list all count one thing, the count is a chip (`Row::counting`), not text.
  - The chip is grey, at least 20 px wide, and holds only the number: `foreground` at 8 % with the text of `pick_list::shaded_muted`. Its tooltip and the accessible name of the row give the unit, such as `2 hunks`.
  - A count of zero has its chip too, `0`, so that each row ends in the same way.
  - The chip is the last part of the row, so the counts stand in one column. A remove button is before the chip.
  - A row without a remove button gives that room to its main text.
  - A trail that joins different counts or states, such as `2 conflicts` in converge, stays text, because a number alone does not tell what it counts.
- **Tabular figures.** The plain parts of a lead, such as a time, use digits of one width. Thus the times of a list align.
- **Mark column.** When only the first row of a list has a mark, as in evolog, each other row keeps the width of that mark (`Row::mark_room`). Thus the IDs of all the rows start in one column.
- **Commit cards.** The commits of split and absorb are cards, 4 px apart: the background of the theme, a 1 px `border` edge and the radius of the theme. A 3 px stripe at the left is in the colour of the commit, and in `muted_foreground` for `@`. The row of each commit other than `@` starts with a chip. The chip holds only the number of the commit, and is at least 20 px wide. The row of a new commit is 32 px tall. Its description field, 24 px tall, takes the place of the name, between the chip and the count. The placeholder of the field and the accessible name of the row give the name, such as `Commit 1`. The chip has the colours of the badge of the commit in the gutter: the colour of the commit at `band-opacity`, with the number in `foreground` (`route_view::chip_colour`). The row ends with the count of its hunks (Row end). The outline of the chosen commit takes the place of the edge, in the colour of the commit.
- **Paths.** A window shows a path with the separator of the platform: `\` on Windows, `/` on macOS and Linux (`strings::shown_path`). The code, JSON output and patches keep `/`. A row whose text is a path shows the file name, then its directory, muted. The directory is cut first. The name and directory of a deleted file are struck through and muted.
- **Quiet rows.** A row that has no action of its own shows its icon and text muted. An example is a conflict that the resolution of its parent resolves. Zed's project panel mutes ignored files in the same way. The file name of a muted path is halfway between `foreground` and `muted_foreground`, so it stands apart from its directory.
- **Open item.** In a list where one item is open and shows its own form and rows, as the selected change of converge, one outline goes round all of its parts (`pick_list::framed`).
  - The outline has the colour, the width and the corners of a standing choice (§ Controls). It lies over the rows, so it takes no room. It is 4 px from the item on each side.
  - Each part stays a child of the list and draws its part of the outline, so that the list can scroll to each row.
  - All the parts are on the background of the theme. The outline alone tells which item is open.
  - The heading has a title. An ID alone does not tell the user which item is open.
- **Form.** Each value has a row 26 px tall: its name, muted, in a column 80 px wide, then the value. The names, the reasons and the fields all start at 12 px, under the IDs of the other rows. A field for text of several lines is under its row and takes the full width. A value that gives the user nothing to decide or to edit has no row, as the parents and the author in converge when all the copies have the same ones. A row without a choice tells why (`same in both copies`).
- **Number of a copy.** A copy of a divergent change shows the number of jj, `/0`, on the chip of a change ID, then its commit ID. The heading over it has the change ID, so the row does not repeat it. Text away from that heading uses the full `CHANGE/0`. The origin column cuts the end of the change ID, `kxqvmn/0`, to keep the width of 8 characters. It never cuts the unique prefix. All the copies of a change have the hue of that change. The number comes from jj, never from the place of the row.
- **Two lists, one over the other.** In converge, the changes take the height of their content, at most 65 %, and the files take the rest. The header of the files is on the shade (`tool_window::shaded_header`, § Surfaces). It stays while no file is listed, so the lists do not move. The files are in two groups, `Conflicted` and `Merged`, each under a heading of rows (`pick_list::heading`). The rows have no indent, as a file has no parent row.
- **Status icons.** 12 px, the squares of Zed in the status colours of the theme. The accessible name of the row tells the state in words.
  - added: `SquarePlus` in `success`
  - modified: `SquareDot` in `warning`
  - renamed: `SquareArrowRight` in `info`
  - copied: as added, because the git panel of Zed has no copy state
  - deleted: `SquareMinus` in `danger`
  - conflict: `TriangleAlert` in `danger`
- **Icon of a count.** A trail that counts conflicts has the conflict icon before it, 4 px apart (`Row::trail_status`), in rows and in headings. The icon is at the right with the count, so the IDs of all the rows stay in one column.
- **Footer.** A result for the whole window, such as the result of Preview Save, is under the lists over a 1 px `border`. It has the layout of the status line.
- **Empty list.** One muted line where the first row would be: `No files differ.`

## File list beside the panes

`file_list`, in `edit` on directories, after the git panel of Zed docked at the left. It is 260 px wide, with a 1 px `border` at its right. In the split and absorb windows, the file list fills the top of a column 320 px wide, with the 1 px `border` at the right of the column. The commit list is under it, under a 1 px `border` and a header that counts the commits as changes, as the header of the file list counts the files. The buttons that add or place commits stand at the right of that header, and the title bar keeps the buttons that write. The two lists each take half of the column, and each scrolls on its own. The column is wider than the file list of `edit`, to hold the summaries and description fields of the commits. It is under the toolbar and over the status bar, at 12 px chrome text. It uses the header, rows and list inset of a tool window (§ Tool windows).

- **Dots.** In the split and absorb windows, the mark column holds one 8 px dot for each change of the file, 4 px apart, in the colour of its commit, or `muted_foreground` for `@`. The commits take nine fixed hues (`route_view::COMMIT_COLOURS`), because the theme has no series of nine. The same colour marks the change in the gutter of the panes. On the `@` side, a change in a commit takes the commit's colour for its band and changed characters. A change in `@` takes the `resolved` colour there. The `@-` side takes a neutral grey for every change: `#737373` light and `#a6a6a6` dark, the tones' lightness with no hue. With more than one commit, a commit's number in the gutter stands on a badge, because a bare digit reads as a line number. The badge has the commit's colour at `band-opacity`, and the number is in `foreground`. A count in the file list has the same badge. The 8 px dots have the solid colour, because they are too small for a pale fill. The chip on the card of the commit has the same colours as the badge (§ Tool windows, Commit cards). `○`, `●` and `@` need no badge. A mark in the split panes has no strip, because the band shows its lines. Its label and badge take the whole 15 px mark column, to the left of the line numbers (§ Gutter order). These colours take the place of the left and right colours, because a split always compares a parent with `@`. The nine hues leave out red and green, which mean removed and added. Each hue is 25° or more from the default change-ID chip, so a chip stands out next to the badge of its row. In the absorb window, the commits a hunk may go into take the hues in order, children first, and commit 10 takes the first hue again. Each commit row starts with its digit, 1 to 9, as a lead.
- **Marks.** `●` kept whole, `◐` kept in part, `○` not kept. These are the glyphs of the pick targets. They are in a 16 px column, 8 px in from the right edge of the row and 8 px from the path. The mark of the header is in the same column. A mark that keeps nothing is muted. Its accessible name tells the state in words.
- **Note.** The instructions of jj are between the header and the list, over a 1 px `border`. They are muted, 12 px in from the sides, with 4 px above and below. They wrap, and scroll after 160 px.

## Image window

`image_window`, after the image viewer of Zed (`crates/image_viewer`). It is a tool window frame with no summary and no buttons. The title is the path.

- **Panes.** Two panes of the same width fill the space under the title bar, with a 1 px `border` between them.
- **Headings.** Each pane has a heading (§ Pane headings) with muted 12 px text. A path is cut at its start. The details of the image (`PNG · 640 × 480 · 12345 bytes`) are at the right of the heading. Zed shows them in its status bar.
- **Image.** It is centred in the pane, 12 px in from each side. It shows at its own size in pixels, or smaller to fit, with its shape kept. A 1 px `border` goes round it. A checkerboard of 16 px squares in `secondary` is under it, which shows the transparent pixels. Zed uses 32 px squares, because it zooms an image to fit and this window does not enlarge one.
- **No image.** In place of the image, `No file` is muted text. An image that does not read, or is too large, shows its reason as alert text in `danger` (§ Errors).

## Elevation

A surface over the window is `elevation::surface`, after the `ElevationIndex` of Zed. It has the fill and text of the popover, a 1 px `border`, `theme.radius_lg`, and a shadow for its height.

- `Elevation::Raised`, the `ElevatedSurface` of Zed, holds a surface that lets the rest of the window operate: a menu, Go to Line.
- `Elevation::Modal`, the `ModalSurface` of Zed, holds a dialog that takes the window until it closes: a prompt. It is over a scrim of black at 20 %.

The shadows are the figures of Zed, in `elevation.rs`. Inline parts, such as the toolbar, the headings and the status bar, are flat.

## Go to Line

This follows the go-to-line modal of Zed. It is a raised card, 384 px wide, 8 px under the top of the result and centred over it, so that the text does not move. The field is over a 1 px `border`. Under it is one muted line: `Current line 5 of 1018` while the field names no line, and `Go to line 120` when it names a line. Both are 12 px chrome text, 8 px in from the sides of the card, with 4 px above and below. The field draws no frame of its own.

## Find

The search panel of the result comes from gpui-component, with the layout of the buffer search bar of Zed. It has the query with a case toggle, the replace toggle, previous and next, the match count, and a close button. triad cannot change its style (`docs/gpui-kit-issues.md`).

## Bands and conflicts

A band goes from the start of the text to the ruler or the edge of the pane, through the right padding of the editor. The shade of the caret's line has the same width.

In the result, one 1 px frame in the conflict tone goes round all the blocks of an unresolved conflict. Between two blocks is a 1 px line in that tone at 35 % (`DIVIDER_ALPHA`). In the top panes, `!` is on the first row of a conflict, and its strip is on each row.

## Current region and ruler

At rest, the current region shows as a 3 px bar, 6 px in from the left edge of each pane. In the top panes, `BAR_INSET` and `PICK_INSET` set this. In the result and the panes of the diff window, the padding of the editor and `EDGE_STRIP_WIDTH` set it. A 6 px gap follows before the line numbers, so the bar looks the same in all panes. In the split and absorb panes, the routing mark column follows in place of the gap (§ Gutter order). The panes of the diff window and its unified pane draw the same bar next to the current difference.

The frame of a jump is 1 px (`blink::BORDER`), so it looks like an outline next to the borders of the blocks. It shows only while the jump blinks. In an editor, it is around the text of the lines. In a top pane, it is over the text column of each row. The bar also goes down the filler rows and placeholder rows of the current region, as it does in the top panes.

The overview ruler paints the mark of a change at 60 % of its tone (`ruler::SOFT_MARK`), and the conflict tone at full strength. In Zed, the scrollbar markers also stay faint next to the thumb.

## Title bar

The merge, diff and tool windows draw their own title bar, the `TitleBar` of gpui-component, as Zed does (`menu_bar::title_bar`). It is 34 px tall with its 1 px border, and the title of the system is hidden.

- In a merge or diff window on macOS, it holds the toolbar next to the traffic lights. On Linux and Windows, it holds the mark and the menus over the toolbar.
- In a tool window on each platform, it holds the title, the summary and the buttons (§ Tool windows).
- On macOS, its content starts after the traffic lights. The traffic lights are 9 px in from the top left. The bar keeps 80 px for them, and 12 px in full screen, which hides them.
- A drag on its empty space moves the window, and a double click zooms it.
- On Windows, and on Linux under client-side decorations, it holds the window buttons at the right. Where the system draws the frame on Linux, the bar is under the title bar of the system and has no window buttons.
- A control in the title bar claims its left press (`stop_propagation`). On Windows, the bar is the caption of the window. If nothing claims a press, the system starts its window move. That move takes the release, and thus the click.

The open dialog and About keep the title bar of the system where the system draws one. On Linux under client-side decorations, as GNOME on Wayland, the system does not draw one. Those windows then get a title bar with the same parts. It holds the title of the window and its controls. Its close button runs the close check of the window (`decorations::title_bar`).

Select changes and the windows of `stage`, `unstage` and `discard` use the title bar of the merge window, which holds the toolbar. So the file-list header shows the window title beside the file count.

## Window sizes

Where the system draws the frame, a window opens at the size of its content:

| Window | Size (px) |
|---|---|
| Merge, two-way diff, image | the `window-size` setting |
| Open dialog | 440 × 236 |
| About | 360 × 170, and 24 more with a build line |
| Directory | 520 × 560 |
| Evolog: the versions over the files, half each | 520 × 720 |
| History: space for a description next to the compare button of each row | 600 × 560 |
| Converge: the changes over the files, at most 65 % for the changes | 520 × 720 |
| Stack | 420 × 560 |
| Split and absorb: the file list, two panes of the diff window and the commits | 1280 × 800 |
| Whole-file choice of `edit` | 520 × 136: the title bar, two rows and an error of two lines |

Where triad draws the frame, it adds the frame of gpui-component (a 20 px shadow and a 1 px border on each side) and, for the open dialog and About, a title bar. The title bar of the other windows is part of their size. Thus the content keeps its size (`decorations::Fit`). The window changes size again when the owner of the frame changes. A size that the user sets stays.

## Status bar

The merge and diff windows end in `status_bar::bar`, after the `StatusBar` of Zed. It is 24 px tall, under a 1 px `border` outside its height, across the window, on the shade (§ Surfaces). Its text is 12 px on 16 px lines in the UI font, muted, 8 px in from the sides. Its items are 8 px apart. An item that warns, such as mixed line endings, has its own colour.

A problem that stays (§ Place of a message) is an item of `notice::status_items`: a 12 px warning icon in `warning`, then the first line of the text in the muted colour of the bar. The item is at most 320 px wide, so that the other items keep their space, and its text ends in an ellipsis. It has the `accent` fill on hover. A click opens a card with the full text, and F6 opens the cards of all these problems if no other card is open. The tooltip has the full text, but it does not show while the card is open.

## Spacing

| Between | Size | Helper |
|---|---|---|
| The edge of a dialog and its content | 12 px | `p_3()` |
| The title bar or status line of a tool window and the sides of the window | 12 px | `px_3()` |
| The list of a tool window and its rows | 4 px | `p_1()` |
| Rows of a dialog, a label and its field | 8 px | `gap_2()` |
| Controls in one toolbar group | 4 px | `gap_1()` |
| Toolbar groups | 16 px | `gap_4()` |
| The ends of a toolbar and the window edge | 8 px | `px_2()` |

## Gutter order

In every pane, a control that picks or routes a change stands to the left of the line numbers. A mark that names the source or state of a line stands to the right of the line numbers.

- Left: the pick targets of the top panes, and the routing marks of the split and absorb panes.
- Right: the origin column, the conflict mark of the top panes, the input marks of the result, and the move mark `M` of the diff window.

A click on a mark at the right can also act, as on a mark of the result. That mark stays at the right because its first job is to name the line.

From the left, a pane of the split and absorb windows has these parts:

1. The padding of the editor, 6 px.
2. The 3 px bar of the current change (`EDGE_STRIP_WIDTH` in `vendor/gpui-base`).
3. The routing mark column, 18 px, the width of a pick target. The mark is 15 px wide, 2 px in from its left edge (`GutterMark::outer`).
4. The line numbers.
5. A 6 px gap, then the text.

Thus the line numbers start 27 px from the left edge of the pane, as in the top panes. These panes have no mark column after the line numbers, so they show no `M`. The band and the pill of a move show it. The diff window outside split and absorb has no routing mark column. A 6 px gap follows its bar, and its mark column after the line numbers holds `M`.

## Top panes

The gutter of a top-pane row follows the gutter of the result. From the left, it has these parts:

1. A 6 px inset (`BAR_INSET`), as the editor of the result and the panes of the diff window inset their content.
2. The 3 px bar of the current region (`PICK_INSET`).
3. The pick target, 18 px. Its glyph is 2 px in from its left edge (`PICK_GLYPH_GAP`), so it does not touch the bar. The pick target is where the result has its gutter padding.
4. The line numbers.
5. The origin column, while it shows: an 8 px gap, the chip, then a 4 px gap. The column fits an ID of 8 characters at the chip text size, or the longest ID in the window when that is longer. The gutters of the result and of the diff panes have the same column.
6. The conflict mark: a 12 px label at the centre, then a 3 px strip in its colour down each row that the line wraps to.
7. A 6 px gap, the gutter margin of the editors.
8. The text.

The line number column fits the digits of the last line of the longest input, with a minimum of three. Each digit is as wide as the widest digit in the regular weight or the picked bold weight of the pane font. Thus a picked number also fits in a proportional font. The numbers are right-aligned in the column. All inputs count, a hidden base included. Thus all top panes have one width, and when the base shows or hides, no text moves.

**Collapse button.** It is the `FoldHorizontal` icon, 18 px square, 4 px after the title of the pane. Its icon has the tone of the pane, on a fill of that tone: 20 % at rest, 35 % on hover and 50 % while pressed. The button always keeps its width. In a narrow pane, the role chip and the title lose their width first, then the controls of a search. The whole button fits in a pane of 40 px. The heading has room for the button (§ Pane headings).

**Title with an ID.** In a merge window, the title of a jj commit is the chip of its change ID, then its summary. The commit ID is in the hover card. A copy of a divergent change has the chip of its number and the chip of its commit ID, as in the list of the copies. The chips have the chip text size. The summary loses its end when it is too long. One box holds the chips and the summary, so they look like one label beside the button. The box is 18 px tall, with 4 px side padding, the radius of the theme and a fill of `foreground` at 7 % (`COPY_TITLE_ALPHA`).

**Panes that open first.** A merge with more than two sides opens at most 5 panes (`MAX_OPEN_PANES`), each at least 200 px wide (`MIN_OPEN_PANE`). The others are strips. A pane that the user opens can make the panes narrower.

**Strip of a collapsed pane.** It is 24 px wide (`STRIP_WIDTH`). When the strips do not fit beside 40 px for each open pane (`MIN_PANE_BESIDE_STRIPS`), each gets narrower, down to half of an equal share of the window (`MIN_STRIP_SHARE`). A gutter label that is wider than its space gets a smaller text size. It has a 1 px divider on its left as a pane has. Its heading is on the `secondary` fill over the bar in the tone of the pane, and takes the `accent` fill on hover. At its centre is the chip of the number for a copy, or a chip in the tone of the pane with the number of the side, `B`, or `B1`. Each row has the band of the pane, and the `!` at the centre.

Constants: `PICK_WIDTH`, `PICKED_WEIGHT`, `INPUT_MARK_WIDTH`, `INPUT_MARK_STRIP_WIDTH` and `LINE_NUMBER_GAP` in `window.rs`. The digits come from `merge_view::rows::number_digits`.

## Colour

Take all colours from the theme: `foreground`, `muted_foreground`, `background`, `muted`, `border`, and the status colours `success`, `warning`, `info` and `danger`. Merge colours come from `tones.rs` and the settings. Syntax colours come from `syntax_colours.rs`. Removed and added lines outside an editor, as in the absorb window, use the font and size of the editor and the bands of the left and right tones, as in the diff window. A new colour literal in a view is a named constant with a comment that gives the reason.

## Moved blocks

One look marks a moved block wherever triad shows one (spec §4.3, §4.6, §5). Build from these parts. A new view of moves uses them, never a variant.

| Part | Look | Where | Source |
|---|---|---|---|
| Band | The move tone, `MOVE_TONE` (`Tone::Moved`): the teal of `Tone::Both` at half the band opacity (`MOVED_BAND_SHARE`), full-line, in place of the tone of the region or side. A move tells where text came from and gives the user nothing to do. Thus it is fainter than the change of a side | Both ends in the diff window. Both ends in the side panes of the merge window. Never base, whose lines keep the look of their region. Never the result, whose bands name the input of each line | `merge_view::diff::MOVE_TONE` |
| Pill | One row tall, 4 px padding, 16 px in from the right edge of the pane. Translucent pale blue, with bold deep blue text at the chip text size. An arrow toward the other end, then the initial of its input and its first line: `R5 →`, `↓ L40`, `↑ B1` | The first row of each end in the diff window and in the top panes of the merge window, base included. Never in the result. More than one pill on a row are in move sequence, 4 px apart (`MOVE_PILL_GAP`), then the inherited pill | `move_pill::move_pill` |
| Inherited pill | The shape of the pill, filled with the inherited colour at 85%, with bold text in the background colour: `inherited` | The first row of each unresolved inherited conflict in the side panes and the result, after the move pills of the row | `move_pill::label_pill` |
| Gutter mark | `M` in the move tone | Only the diff window, outside split and absorb. The top-pane gutters of the merge window hold pick targets, and the gutter of the result names the input of each line | `merge_view::diff::MOVE_MARK` |
| Duplicate on the ruler | The tone of the copy in a 2 px outline in the conflict tone. Only the conflict tone, on a mark that is too short for both | The ruler of the merge window, over each copy that the result holds | `DUPLICATE_OUTLINE` in `ruler.rs` |

In a region that is different, a top-pane line number is a toggle that picks its line (spec §4.4). It keeps the width and muted colour of the line-number column. The number of a picked line is bold, in the mark tone of its pane. Where that tone is less than 4.5:1 on the band of the row, the number takes the nearest lightness that gives 4.5:1. The note and the `−` of deleted lines do the same. There is no box or background, because the bands already tint the row, and the pick targets keep the state of the region. When a selection keeps part of a change, `◐` shows in both panes, in the text colour. The conflict tone stays for an unresolved conflict.

- A press on a pill, and Go to Other End of Move (⇧⌘M), go to the other end with the blink of a jump. If a base line names the end, the base pane shows first.
- Initials: `L` left, `R` right, `B` base, as the marks of the result gutter.
- The pill names the input and line of the other end. The accessible name gives both in full: `Moved block: go to its other end, left line 40`.
- The status bar counts duplicates, never moves.

## Visible whitespace

The editor of Zed draws `→` for a tab and `•` at half the text size for a space, in `editor_invisible`. triad draws `·` at the text size. This looks the same and fits the top panes, where the symbols are part of the text. triad also adds `␍` for a carriage return at the end of a line, and `∅` after a last line without a newline. All symbols use the muted text colour, as the labels of the badges do. Thus they look like chrome on all bands. Unusual spaces keep their grey and get no symbol.

## Lookalike characters

VS Code frames an ambiguous character in `editorWarning.foreground`, 1 px, with no fill. Zed marks none in its editor. triad uses the frame of VS Code in `color-lookalike`, and adds a fill of the same colour at 50 % opacity inside it. A frame alone does not show on the changed-word tints. The default colour is the theme's `warning`, `#eab308` light and `#facc15` dark. This amber is apart from the side colours and the conflict orange. A top pane names a mark in the triad tooltip. An editor names it in the hover popover of the editor, as VS Code does. The status bar count takes the conflict tone, as the mixed-endings warning does, because amber text does not show on the status bar. The note `Punctuation not checked: Left, Result` stands after the count, in the same tone. It names the panes with the role names of their headings.

## Constants

A size that the helpers above do not cover is a named `Pixels` or `Rems` constant at the top of its module, such as `open_dialog::TAB_HEIGHT`. A test that checks a size takes its expected value from this file.
