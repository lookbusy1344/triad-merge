//! The lists of the tool windows (directory, stack, history, absorb), after Zed's
//! `ListItem` (`crates/ui/src/components/list/list_item.rs`), its git panel's entries and
//! `docs/STYLE.md`: rows across the list, a coloured status icon, a path's file name before
//! its muted directory, text that ends in an ellipsis, IDs and states muted, and a selection
//! that ↑ and ↓ move and Enter opens.

use crate::id_chip::{Named, ShortId, chip_id, copyable, id_chip};
use crate::scale::{self, at_base};
use crate::{button, strings};
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::base::{ObservedElement, Scrollbar, ScrollbarMode};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::{ActiveTheme as _, Colorize as _, Icon, Sizable as _, Theme};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FocusHandle, FontFeatures, FontWeight,
    Hsla, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Pixels, Role,
    ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _, Toggled, Window, actions, div, prelude::FluentBuilder as _, px,
};
use std::sync::{Arc, LazyLock};
use vcs::IdKind;

actions!(triad_pick_list, [SelectNext, SelectPrevious, Activate, Leave]);

/// The key context of a focused list.
pub(crate) const CONTEXT: &str = "TriadPickList";
/// A list row (`docs/STYLE.md`).
pub(crate) const ROW_HEIGHT: Rems = at_base(24.);

/// The height of a row that holds a text field: the 24 px field with 4 px over and under it.
const FIELD_ROW_HEIGHT: Rems = at_base(32.);
/// A row's side padding (`docs/STYLE.md`).
pub(crate) const ROW_PADDING: Rems = at_base(8.);
/// The scrollbar of a list, from the edge of the list to the text of its rows: the inset of
/// the list and the padding of a row.
const BAR_WIDTH: Rems = at_base(12.);
/// The space either side of a mark.
const MARK_PADDING: Rems = at_base(4.);
/// The band behind a mark: lime, as the owner chose for jj's `@`, Tailwind's lime-400
/// (`#a3e635`) at a strength that keeps the text readable in both themes. The theme has no
/// lime.
pub(crate) const MARKED_BAND: Hsla = Hsla { h: 83. / 360., s: 0.78, l: 0.55, a: 0.35 };
/// The strength of a selected row's fill, over the list's background (`docs/STYLE.md`).
const SELECTED_STRENGTH: f32 = 0.5;
/// The share of `muted_foreground` in muted text on that fill, over `foreground`.
const SELECTED_MUTED: f32 = 0.6;
/// The stripe at the left of a commit's card, in the colour of the commit.
const CARD_STRIPE: Rems = at_base(3.);
/// The outline of the chosen row.
const CHOSEN_OUTLINE: Pixels = px(1.);
/// The theme's share of that outline's colour; the rest is the text's, since the light
/// theme's blue alone falls short of a mark's 3:1.
const CHOSEN_BLUE: f32 = 0.75;
/// The group that names the box round a choice row, whose hover styles the row.
const CHOICE_GROUP: &str = "pick-list-choice";
/// The share of the text colour in a hovered choice's edge, over `border`: a darker grey.
const HOVER_EDGE_DARKNESS: f32 = 0.35;
/// The extra left padding of a row under a heading, as Zed's `ListItem` indents a level.
const INDENT: Rems = at_base(12.);
/// The space between the list's edge and its rows, so a selected row's corners show.
pub(crate) const LIST_INSET: Rems = at_base(4.);
/// The share of the muted colour in the file name of a quiet path, over the text colour. Thus
/// the name stands apart from its directory.
const QUIET_NAME_MUTED: f32 = 0.5;
/// The element ID of a row's status icon, unique within its row.
const STATUS_ID: &str = "status";
const TRAIL_STATUS_ID: &str = "row-trail-status";
/// The element ID of a row's main text, unique within its row.
const TEXT_ID: &str = "text";

/// The chip in a row that shows [`Row::count`].
pub const COUNT_ID: &str = "row-count";
/// Digits of one width, so the times of a list align.
static TABULAR_FIGURES: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)])));

/// Enter opens the selected row, except on a button of a row ([`crate::button::CONTEXT`]).
const ENTER_CONTEXT: &str = "TriadPickList && !TriadButtons";

/// Bind a focused list's keys: ↓ and ↑ move the selection, Enter opens it, Escape leaves.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", Activate, Some(ENTER_CONTEXT)),
        KeyBinding::new("escape", Leave, Some(CONTEXT)),
    ]);
}

/// The row after `selected`, held at the last; the first when none is selected. None in an
/// empty list.
pub(crate) fn next(selected: Option<usize>, len: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(selected.map_or(0, |ix| ix.saturating_add(1).min(last)))
}

/// The row before `selected`, held at the first; the last when none is selected. None in
/// an empty list.
pub(crate) fn previous(selected: Option<usize>, len: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(selected.map_or(last, |ix| ix.saturating_sub(1).min(last)))
}

pub(crate) type Step = fn(Option<usize>, usize) -> Option<usize>;

/// Selection and scroll position for a tool with one list.
pub(crate) struct Selection {
    focus: FocusHandle,
    scroll: ScrollHandle,
    selected: Option<usize>,
}

impl Selection {
    pub(crate) fn new(focus: FocusHandle) -> Self {
        Self { focus, scroll: ScrollHandle::new(), selected: None }
    }

    pub(crate) fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub(crate) fn is_selected(&self, ix: usize) -> bool {
        self.selected == Some(ix)
    }

    pub(crate) fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    pub(crate) fn clear(&mut self) {
        self.selected = None;
    }

    pub(crate) fn select(&mut self, ix: usize) {
        self.selected = Some(ix);
    }

    /// Move the selection to where `follow` puts its item in a new listing; none when the
    /// item has gone.
    pub(crate) fn follow(&mut self, follow: impl FnOnce(usize) -> Option<usize>) {
        self.selected = self.selected.and_then(follow);
    }

    /// Keep the selection in a new listing of `len` items by place, or drop it past the end.
    pub(crate) fn keep_within(&mut self, len: usize) {
        self.follow(|ix| (ix < len).then_some(ix));
    }

    pub(crate) fn step(
        &mut self,
        step: Step,
        len: usize,
        row: impl FnOnce(usize) -> Option<usize>,
    ) {
        self.selected = step(self.selected, len);
        if let Some(row) = self.selected.and_then(row) {
            self.scroll.scroll_to_item(row);
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    /// The list without an action of its own for Enter: `step` moves what is selected.
    pub(crate) fn render_in<V: 'static>(
        &self,
        id: &'static str,
        step: fn(&mut V, Step, &mut Window, &mut Context<V>),
        cx: &Context<V>,
    ) -> ObservedElement<Stateful<Div>> {
        list(id, &self.focus, &self.scroll)
            .flex_1()
            .on_action(cx.listener(move |view, _: &SelectNext, window, cx| {
                step(view, next, window, cx);
            }))
            .on_action(cx.listener(move |view, _: &SelectPrevious, window, cx| {
                step(view, previous, window, cx);
            }))
    }

    pub(crate) fn render<V: 'static>(
        &self,
        id: &'static str,
        step: fn(&mut V, Step, &mut Context<V>),
        activate: fn(&mut V, &mut Context<V>),
        cx: &Context<V>,
    ) -> ObservedElement<Stateful<Div>> {
        list(id, &self.focus, &self.scroll)
            .flex_1()
            .on_action(cx.listener(move |view, _: &SelectNext, _, cx| step(view, next, cx)))
            .on_action(cx.listener(move |view, _: &SelectPrevious, _, cx| step(view, previous, cx)))
            .on_action(cx.listener(move |view, _: &Activate, _, cx| activate(view, cx)))
    }
}

/// A file's state, shown as Zed's git panel shows it: a square icon in the theme's colour
/// for the state, with a tooltip that says what it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// An added file that resembles a modified one; it shows the added icon (spec §6.1).
    Copied,
    Conflict,
}

impl Status {
    const fn icon(self) -> IconName {
        match self {
            Self::Added | Self::Copied => IconName::SquarePlus,
            Self::Modified => IconName::SquareDot,
            Self::Deleted => IconName::SquareMinus,
            Self::Renamed => IconName::SquareArrowRight,
            Self::Conflict => IconName::TriangleAlert,
        }
    }

    /// Zed's version-control colours, from the theme's status colours.
    fn colour(self, theme: &Theme) -> Hsla {
        match self {
            Self::Added | Self::Copied => theme.success,
            Self::Modified => theme.warning,
            Self::Renamed => theme.info,
            Self::Deleted | Self::Conflict => theme.danger,
        }
    }
}

/// How a row draws its main text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    #[default]
    Text,
    /// A path: the file name, then its directory muted, as Zed's git panel shows one.
    Path,
    /// A deleted file's path: struck through and muted.
    Deleted,
}

/// A part of a row's lead or trail, drawn so the parts tell apart as in `jj log`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    /// A revision's ID, on its chip.
    Id(IdKind, ShortId),
    /// A jj operation's ID, on its chip.
    Operation(ShortId),
    /// Anything else, such as a time or a hunk's number: muted.
    Plain(SharedString),
    /// A value, in the text colour. It ends in an ellipsis.
    Text(SharedString),
}

impl Part {
    pub(crate) const fn text(&self) -> &SharedString {
        match self {
            Self::Id(_, ShortId { text, .. })
            | Self::Operation(ShortId { text, .. })
            | Self::Plain(text)
            | Self::Text(text) => text,
        }
    }

    /// The part at place `n` of its row, with plain text in `muted`: an ID on its chip, which
    /// takes `chip_id(n)`.
    pub(crate) fn element(&self, n: usize, muted: Hsla, cx: &App) -> AnyElement {
        let text = strings::visible(self.text());
        let chip = |id: &ShortId, named| {
            let shown = ShortId { text: text.clone(), unique: id.unique, full: None };
            let chip = id_chip(&shown, named, cx).id(chip_id(n)).test_support();
            copyable(format!("id-chip-{n}"), chip, id.full.as_ref())
        };
        match self {
            Self::Id(kind, id) => chip(id, Named::Revision(*kind)),
            Self::Operation(id) => chip(id, Named::Operation),
            Self::Text(_) => div().min_w_0().truncate().child(text).into_any_element(),
            Self::Plain(_) => div()
                .flex_none()
                .font_features(TABULAR_FIGURES.clone())
                .text_color(muted)
                .child(text)
                .into_any_element(),
        }
    }
}

/// `parts` as elements, numbered from `first` among the parts of their row, with plain text in
/// `muted`.
fn elements<'a>(
    parts: &'a [Part],
    first: usize,
    muted: Hsla,
    cx: &'a App,
) -> impl Iterator<Item = AnyElement> + 'a {
    parts.iter().enumerate().map(move |(ix, part)| part.element(first + ix, muted, cx))
}

/// A row's text: a status icon, a lead such as IDs and a time, the main text, which takes the
/// room left and ends in an ellipsis, and a muted trail such as a state or a count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub status: Option<Status>,
    pub lead: Vec<Part>,
    pub text: SharedString,
    pub shown: Shown,
    /// The icon before the trail, for a state that the trail counts, such as conflicts.
    pub trail_status: Option<Status>,
    pub trail: Option<SharedString>,
    /// The number that the trail counts, such as 2 for `· 2 hunks`. The row draws it on a grey
    /// chip in place of the trail, which is the tooltip.
    pub count: Option<usize>,
    /// After the trail, the commit an absorb hunk goes into.
    pub goes: Vec<Part>,
    /// The accessible name, where the parts do not read as one.
    pub label: Option<SharedString>,
    /// The tooltip of a heading, or of a row's main text.
    pub hover: Option<SharedString>,
    /// The text stands in for missing content, such as `(no description set)`: muted, and in
    /// a heading at normal weight.
    pub placeholder: bool,
    /// A mark before the lead, on [`MARKED_BAND`]: jj's `@`.
    pub mark: Option<SharedString>,
    /// Room before the lead for this mark of another row, so that the leads of the list align.
    pub mark_room: Option<SharedString>,
    /// The fill of a chip in the colour of a commit, behind the number that starts the lead.
    pub chip: Option<Hsla>,
    /// The row needs no action of its own, such as a conflict its parent's resolution
    /// resolves: its icon and text muted.
    pub quiet: bool,
}

/// `path`'s file name and the directory holding it; none at the top.
pub(crate) fn split_path(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once(std::path::is_separator) {
        Some((dir, name)) => (name, Some(dir)),
        None => (path, None),
    }
}

impl Row {
    /// The row with its trail, if any, as a chip that holds only `count`.
    pub(crate) fn counting(self, count: usize) -> Self {
        Self { count: self.trail.is_some().then_some(count), ..self }
    }

    /// The row's accessible name: its label, else its parts, space-separated.
    pub(crate) fn label(&self) -> SharedString {
        if let Some(label) = &self.label {
            return strings::visible(label);
        }
        let joined: SharedString = self
            .lead
            .iter()
            .map(Part::text)
            .chain([&self.text])
            .chain(&self.trail)
            .chain(self.goes.iter().map(Part::text))
            .filter(|part| !part.is_empty())
            .map(SharedString::as_ref)
            .collect::<Vec<&str>>()
            .join(" ")
            .into();
        strings::visible(&joined)
    }
}

/// How a row stands in its list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct State {
    pub selected: bool,
    pub disabled: bool,
    /// Under a heading.
    pub indented: bool,
}

impl State {
    /// Whether the row has the fill of a selected row.
    const fn is_filled(self) -> bool {
        self.selected && !self.disabled
    }
}

/// The fill of a list's selected row. The `list_active` of the themes hardly differs from the
/// background, and gpui-component caps its strength, so the row takes the blue of its border.
fn selected_fill(theme: &Theme) -> Hsla {
    theme.list_active_border.opacity(SELECTED_STRENGTH)
}

/// The colour of muted text in a row in `state`.
fn row_muted(state: State, theme: &Theme) -> Hsla {
    if state.is_filled() {
        theme.muted_foreground.mix_oklab(theme.foreground, SELECTED_MUTED)
    } else {
        theme.muted_foreground
    }
}

/// The colour of the chosen row's outline.
fn chosen_outline(theme: &Theme) -> Hsla {
    theme.list_active_border.mix_oklab(theme.foreground, CHOSEN_BLUE)
}

/// `row`, one of the choices for another list's selected row: outlined and read as checked
/// when it is the standing choice, whether or not the keys are on it. A click on it does
/// nothing, so it shows no hover.
pub(crate) fn choice(row: ListItem, chosen: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let colours = CardColours { stripe: theme.muted_foreground, outline: chosen_outline(theme) };
    choice_in(row, chosen, colours, None, cx)
}

/// The colours of a choice's card: the stripe at its left, and its outline while it is chosen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CardColours {
    stripe: Hsla,
    outline: Hsla,
}

impl From<Hsla> for CardColours {
    /// One colour of its own for the stripe and the outline.
    fn from(colour: Hsla) -> Self {
        Self { stripe: colour, outline: colour }
    }
}

/// [`choice`] on a card in `colours`, for a choice that has a colour of its own. The
/// outline goes round the row. With `focus`, a click on the row moves the focus there, and on hover the row takes a neutral
/// grey fill, and the box a darker grey edge unless it is chosen.
pub(crate) fn choice_in(
    row: ListItem,
    chosen: bool,
    colours: impl Into<CardColours>,
    focus: Option<FocusHandle>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let CardColours { stripe, outline: colour } = colours.into();
    let (fill, edge) = (theme.muted, theme.border.mix_oklab(theme.foreground, HOVER_EDGE_DARKNESS));
    let row = inert(row).aria_toggled(if chosen { Toggled::True } else { Toggled::False });
    let clickable = focus.is_some();
    let row = match focus {
        Some(focus) => row
            .on_click(move |_: &ClickEvent, window, cx| focus.focus(window, cx))
            .group_hover(CHOICE_GROUP, move |style| style.bg(fill)),
        None => row,
    };
    // The outline lies over the box, so it takes no room and the rows keep their place.
    let outline = div()
        .absolute()
        .inset_0()
        .rounded(theme.radius)
        .border(CHOSEN_OUTLINE)
        .border_color(if chosen { colour } else { theme.border })
        .when(clickable && !chosen, |outline| {
            outline.group_hover(CHOICE_GROUP, move |style| style.border_color(edge))
        });
    // A left border follows the corners of the card, which a bar narrower than their radius
    // cannot.
    let stripe =
        div().absolute().inset_0().rounded(theme.radius).border_l(CARD_STRIPE).border_color(stripe);
    div().group(CHOICE_GROUP).flex_none().relative().child(row).child(stripe).child(outline)
}

/// The part of a frame that a row of the list draws. The rows stay children of the list, so
/// that the list scrolls to each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framed {
    Top,
    Middle,
    Bottom,
}

/// `row` in the frame of the open item of a list, which has rows of its own: the outline of
/// a standing choice round all of them. It lies over the rows, so it takes no room.
pub(crate) fn framed(row: Div, part: Framed, cx: &App) -> Div {
    let theme = cx.theme();
    let outline = div()
        .absolute()
        .inset_0()
        .border_l(CHOSEN_OUTLINE)
        .border_r(CHOSEN_OUTLINE)
        .border_color(chosen_outline(theme))
        .when(part == Framed::Top, |edge| edge.border_t(CHOSEN_OUTLINE).rounded_t(theme.radius))
        .when(part == Framed::Bottom, |edge| edge.border_b(CHOSEN_OUTLINE).rounded_b(theme.radius));
    row.flex_none().relative().child(outline)
}

/// The share of `muted` in [`shade`] in a dark theme, over the background. The
/// whole of it is as strong as a button.
const DARK_SHADE: f32 = 0.6;

/// The fill of the chrome round the panes, a shade off the background (`docs/STYLE.md`
/// § Surfaces).
pub(crate) fn shade(theme: &Theme) -> Hsla {
    if theme.is_dark() { theme.muted.mix_oklab(theme.background, DARK_SHADE) } else { theme.muted }
}

/// The share of `muted_foreground` in muted text on [`shade`], over `foreground`.
const SHADED_MUTED: f32 = 0.85;

/// The colour of muted text on [`shade`].
pub(crate) fn shaded_muted(theme: &Theme) -> Hsla {
    theme.muted_foreground.mix_oklab(theme.foreground, SHADED_MUTED)
}

/// `row` with no hover fill, for a row that takes no click.
pub(crate) fn inert(row: ListItem) -> ListItem {
    // An active `ListItem` paints no hover fill. `confirmed` is active and paints nothing else.
    row.confirmed(true)
}

/// The mark of a row, a heading or an origin column, on its band.
pub(crate) fn marked(mark: &SharedString, theme: &Theme) -> Div {
    div().flex_none().px(MARK_PADDING).bg(MARKED_BAND).rounded(theme.radius).child(mark.clone())
}

/// The least width of a chip that holds a number, so that the chips of one digit are equal.
const NUMBER_WIDTH: Rems = at_base(20.);

/// The number of a commit on a chip filled with `fill`.
fn commit_chip(number: &SharedString, fill: Hsla, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .justify_center()
        .min_w(NUMBER_WIDTH)
        .px(MARK_PADDING)
        .bg(fill)
        .text_color(theme.foreground)
        .rounded(theme.radius)
        .child(number.clone())
}

/// The strength of the fill of a count, in the text colour of the theme: a grey that shows on
/// the background and on the hover fill.
const COUNT_FILL: f32 = 0.08;

/// `count` on a grey chip, with `name` as its tooltip and its accessible name.
fn count_chip(count: usize, name: SharedString, theme: &Theme) -> Stateful<Div> {
    div()
        .id(COUNT_ID)
        .flex()
        .flex_none()
        .justify_center()
        .min_w(NUMBER_WIDTH)
        .px(MARK_PADDING)
        .bg(theme.foreground.opacity(COUNT_FILL))
        .text_color(shaded_muted(theme))
        .rounded(theme.radius)
        .aria_label(name.clone())
        .child(count.to_string())
        .tooltip(crate::tooltip::build(name))
}

/// A row across the list, 24 px tall.
pub(crate) fn row(id: impl Into<ElementId>, content: &Row, state: State, cx: &App) -> ListItem {
    row_with(id, content, state, Controls::default(), cx)
}

/// The controls that a row holds.
#[derive(Default)]
pub(crate) struct Controls {
    /// A text field in place of the main text, which stays in the accessible name. The row is
    /// then [`FIELD_ROW_HEIGHT`] tall.
    pub field: Option<AnyElement>,
    /// A button after the parts. In a row with a field, it is before the count, and keeps its
    /// place while the row has no count.
    pub button: Option<AnyElement>,
}

/// [`row`] with `controls` of its own.
pub(crate) fn row_with(
    id: impl Into<ElementId>,
    content: &Row,
    state: State,
    Controls { field, button }: Controls,
    cx: &App,
) -> ListItem {
    let theme = cx.theme();
    let muted = row_muted(state, theme);
    let left = if state.indented { ROW_PADDING + INDENT } else { ROW_PADDING };
    let icon = content.status.map(|status| {
        let colour = if content.quiet { muted } else { status.colour(theme) };
        status_icon(STATUS_ID, status, colour)
    });
    let (chip, lead, first) = match (content.chip, content.lead.split_first()) {
        (Some(fill), Some((Part::Plain(number), rest))) => {
            (Some(commit_chip(number, fill, theme)), rest, 1)
        }
        _ => (None, content.lead.as_slice(), 0),
    };
    let end = trail(content, state, theme);
    let button = button.map(|button| {
        div().key_context(button::CONTEXT).flex_none().child(button).into_any_element()
    });
    let (height, before, after) =
        if field.is_some() { (FIELD_ROW_HEIGHT, button, end) } else { (ROW_HEIGHT, end, button) };
    let main = field.map_or_else(
        || {
            main_text(content, muted, theme.foreground)
                .when(content.quiet || content.placeholder, |text| text.text_color(muted))
                .id(TEXT_ID)
                .when_some(content.hover.as_ref().map(strings::visible), |text, hover| {
                    text.tooltip(crate::tooltip::build(hover))
                })
                .into_any_element()
        },
        |field| div().flex_1().min_w_0().child(field).into_any_element(),
    );
    ListItem::new(id)
        .role(Role::ListBoxOption)
        .aria_selected(state.selected)
        .accessibility_label(content.label())
        // `selected` would paint the theme's fill over this one. `confirmed` paints none and,
        // as `selected` does, keeps the hover fill off the row.
        .confirmed(state.selected)
        .when(state.is_filled(), |row| row.bg(selected_fill(theme)))
        .disabled(state.disabled)
        .flex_none()
        .h(height)
        .py_0()
        .pl(left)
        .pr(ROW_PADDING)
        .rounded(theme.radius)
        .text_xs()
        .child(
            div()
                .flex()
                .items_center()
                .w_full()
                .min_w_0()
                .gap_2()
                .children(icon)
                .children(content.mark.as_ref().map(|mark| marked(mark, theme)))
                .children(content.mark_room.as_ref().map(|mark| marked(mark, theme).invisible()))
                .children(chip)
                .children(elements(lead, first, muted, cx))
                .child(main)
                .children(before)
                .children(elements(&content.goes, content.lead.len(), muted, cx))
                .children(after),
        )
}

/// The icon of `status` in `colour`, with a tooltip that names the state.
fn status_icon(id: &'static str, status: Status, colour: Hsla) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .flex_none()
        .child(Icon::new(status.icon()).xsmall().text_color(colour))
        .tooltip(crate::tooltip::build(strings::status_tooltip(status)))
        .test_support()
}

/// The muted trail of a row in `state`, or of a heading, with its icon before it.
fn trail(content: &Row, state: State, theme: &Theme) -> Option<AnyElement> {
    let muted = row_muted(state, theme);
    let text = content.trail.as_ref()?;
    let shown = text
        .strip_prefix(strings::TRAIL_SEPARATOR)
        .map_or_else(|| text.clone(), |count| count.to_owned().into());
    if let Some(count) = content.count {
        let chip = count_chip(count, shown, theme);
        let chip = chip.when(state.is_filled(), |chip| chip.text_color(muted));
        return Some(chip.test_support().into_any_element());
    }
    let icon = content
        .trail_status
        .map(|status| status_icon(TRAIL_STATUS_ID, status, status.colour(theme)));
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .text_color(muted)
            .children(icon)
            .child(strings::visible(&shown))
            .into_any_element(),
    )
}

/// A row's main text, which takes the room left: a path's file name keeps its width and its
/// directory ends in an ellipsis, as in Zed's git panel.
fn main_text(content: &Row, muted: Hsla, foreground: Hsla) -> Div {
    let text = div().flex_1().min_w_0();
    match content.shown {
        Shown::Text => text.truncate().child(strings::visible(&content.text)),
        Shown::Path | Shown::Deleted => {
            let shown = strings::visible(&content.text);
            let (name, dir) = split_path(&shown);
            let deleted = content.shown == Shown::Deleted;
            let styled = |part: Div| {
                if deleted { part.line_through().text_color(muted) } else { part }
            };
            let name_colour = (content.quiet && !deleted && dir.is_some())
                .then(|| muted.mix_oklab(foreground, QUIET_NAME_MUTED));
            text.flex()
                .items_center()
                .gap_1()
                .overflow_hidden()
                .child(
                    styled(div().flex_none().child(SharedString::from(name.to_owned())))
                        .when_some(name_colour, Styled::text_color),
                )
                .children(dir.map(|dir| {
                    styled(div().min_w_0().truncate().text_color(muted))
                        .child(SharedString::from(dir.to_owned()))
                }))
        }
    }
}

/// A heading over a group of rows: a row's height, semibold (`docs/STYLE.md`).
pub(crate) fn heading(
    id: impl Into<ElementId>,
    content: &Row,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let hover = content.hover.as_ref().map(strings::visible);
    div()
        .id(id)
        .when_some(hover, |heading, text| heading.tooltip(crate::tooltip::build(text)))
        .test_support()
        .role(Role::Heading)
        .aria_label(content.label())
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .flex_none()
        .h(ROW_HEIGHT)
        .px(ROW_PADDING)
        .gap_2()
        .text_xs()
        .children(content.mark.as_ref().map(|mark| marked(mark, theme)))
        .children(elements(&content.lead, 0, muted, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .map(|text| {
                    if content.placeholder {
                        text.text_color(muted)
                    } else {
                        text.font_weight(FontWeight::SEMIBOLD)
                    }
                })
                .child(strings::visible(&content.text)),
        )
        .children(trail(content, State::default(), theme))
}

/// The list: it scrolls, takes the list keys while `focus` holds the focus, and scrolls
/// to a child by its index through `scroll`.
pub(crate) fn list(
    id: impl Into<ElementId>,
    focus: &FocusHandle,
    scroll: &ScrollHandle,
) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::ListBox)
        .key_context(CONTEXT)
        .track_focus(focus)
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .min_w_0()
        .p(LIST_INSET)
        .overflow_y_scroll()
}

/// `list`, which scrolls with `scroll`, under a vertical scrollbar. The bar shows only while
/// the rows are taller than the list. `id` is the ID of the list.
pub(crate) fn with_scrollbar(
    id: &'static str,
    list: impl IntoElement,
    scroll: &ScrollHandle,
    cx: &App,
) -> Div {
    let width = scale::pixels(BAR_WIDTH, cx);
    let bar = Scrollbar::vertical(scroll)
        .id(SharedString::from(format!("{id}-scrollbar")))
        .mode(ScrollbarMode::Always)
        .styles(|styles| styles.track(|track| track.width(width)));
    div().relative().flex().flex_1().min_w_0().min_h_0().child(list).child(bar)
}

/// A line in a list in `muted`, the theme's muted text colour, such as the empty list's note.
pub(crate) fn note(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    muted: Hsla,
) -> ObservedElement<Stateful<Div>> {
    let text = text.into();
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text.clone())
        .px(ROW_PADDING)
        .text_color(muted)
        .whitespace_normal()
        .child(text)
}

/// A line of the text of a description field.
const FIELD_LINE: Rems = at_base(16.);

/// A description `field` with the text of the lists round it: 12 px on 16 px lines.
/// gpui-component gives a small field 14 px text.
pub(crate) fn field_text<F: Styled>(field: F) -> F {
    field.text_xs().line_height(FIELD_LINE)
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::ThemeMode;
    use gpui_kit::{TestAppContext, hsla};

    use super::*;
    use crate::contrast::{contrast, over};

    #[gpui_kit::test]
    fn a_mark_reads_on_its_band_in_both_themes(cx: &mut TestAppContext) {
        /// WCAG's least contrast for text.
        const READABLE: f32 = 4.5;
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let band = over(MARKED_BAND, theme.background.into());
                let ratio = contrast(theme.foreground.into(), band);
                assert!(ratio >= READABLE, "{mode:?}: {ratio:.2}");
            });
        }
    }

    /// STYLE.md § Tool windows, Commit cards: the text colour of the theme on the fill.
    #[gpui_kit::test]
    fn a_commit_chip_has_the_text_colour_of_the_theme_on_its_fill(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let fill = hsla(25. / 360., 0.85, 0.48, 0.18);
        cx.update(|cx| {
            let mut chip = commit_chip(&"1".into(), fill, cx.theme());
            assert_eq!(chip.style().background, Some(fill.into()));
            assert_eq!(chip.style().text.color, Some(cx.theme().foreground));
            // A `1` is narrower than a `2`, and the fields after the chips align.
            assert_eq!(chip.style().min_size.width, Some(gpui_kit::rems(1.25).into()));
        });
    }

    /// STYLE.md § Tool windows, Commit cards. On hover, the row under the chip is `muted`.
    #[gpui_kit::test]
    fn a_count_reads_on_its_grey_chip_in_both_themes(cx: &mut TestAppContext) {
        /// WCAG's least contrast for text.
        const READABLE: f32 = 4.5;
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let mut chip = count_chip(2, "2 hunks".into(), theme);
                let style = chip.style();
                let ink = style.text.color.expect("a text colour");
                let fill = theme.foreground.opacity(COUNT_FILL);
                assert_eq!(style.background, Some(fill.into()));
                for under in [theme.background, theme.muted] {
                    let ratio = contrast(ink.into(), over(fill, under.into()));
                    assert!(ratio >= READABLE, "{mode:?}: {ratio:.2}");
                }
            });
        }
    }

    #[gpui_kit::test]
    fn a_form_is_a_shade_off_the_list_and_its_muted_text_reads(cx: &mut TestAppContext) {
        /// WCAG's least contrast for text.
        const READABLE: f32 = 4.5;
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let fill = shade(theme).into();
                let ratio = contrast(shaded_muted(theme).into(), fill);
                assert!(ratio >= READABLE, "{mode:?}: {ratio:.2}");
                // Less than the fill of a button, which stands out more.
                let step = contrast(fill, theme.background.into());
                assert!((1.05..1.2).contains(&step), "{mode:?}: {step:.2}");
            });
        }
    }

    #[gpui_kit::test]
    fn a_selected_row_stands_out_and_its_text_reads_in_both_themes(cx: &mut TestAppContext) {
        /// WCAG's least contrast for text.
        const READABLE: f32 = 4.5;
        /// The least contrast of the fill with the list behind it (`docs/STYLE.md`).
        const DISTINCT: f32 = 1.5;
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let background = theme.background.into();
                let selected = State { selected: true, ..State::default() };
                let fill = over(selected_fill(theme), background);
                let ratio = contrast(fill, background);
                assert!(ratio >= DISTINCT, "{mode:?}, the fill: {ratio:.2}");
                let muted = row_muted(selected, theme);
                let chip = over(theme.foreground.opacity(COUNT_FILL), fill);
                for (name, text, under) in [
                    ("text", theme.foreground, fill),
                    ("muted", muted, fill),
                    ("count", muted, chip),
                ] {
                    let ratio = contrast(text.into(), under);
                    assert!(ratio >= READABLE, "{mode:?}, {name}: {ratio:.2}");
                }
            });
        }
    }

    #[gpui_kit::test]
    fn the_chosen_row_s_outline_shows_in_both_themes(cx: &mut TestAppContext) {
        /// WCAG's least contrast for a mark.
        const MARK: f32 = 3.;
        cx.update(gpui_kit::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let background = theme.background.into();
                let ratio = contrast(over(chosen_outline(theme), background), background);
                assert!(ratio >= MARK, "{mode:?}: {ratio:.2}");
            });
        }
    }

    #[test]
    fn next_starts_at_the_first_and_holds_at_the_last() {
        assert_eq!(next(None, 3), Some(0));
        assert_eq!(next(Some(0), 3), Some(1));
        assert_eq!(next(Some(2), 3), Some(2));
        assert_eq!(next(None, 0), None);
        assert_eq!(next(Some(1), 0), None);
    }

    #[test]
    fn next_and_previous_bring_a_stale_selection_into_the_list() {
        // The list shrank under the selection after a refresh.
        assert_eq!(next(Some(7), 3), Some(2));
        assert_eq!(previous(Some(7), 3), Some(2));
    }

    #[test]
    fn previous_starts_at_the_last_and_holds_at_the_first() {
        assert_eq!(previous(None, 3), Some(2));
        assert_eq!(previous(Some(2), 3), Some(1));
        assert_eq!(previous(Some(0), 3), Some(0));
        assert_eq!(previous(None, 0), None);
    }

    #[test]
    fn a_path_splits_into_its_file_name_and_directory() {
        assert_eq!(split_path("a.rs"), ("a.rs", None));
        assert_eq!(split_path("src/a.rs"), ("a.rs", Some("src")));
        let native = ["src", "deep", "a.rs"].join(std::path::MAIN_SEPARATOR_STR);
        let dir = ["src", "deep"].join(std::path::MAIN_SEPARATOR_STR);
        assert_eq!(split_path(&native), ("a.rs", Some(dir.as_str())));
        assert_eq!(split_path("invoice/io/parser.py"), ("parser.py", Some("invoice/io")));
    }

    #[test]
    fn a_label_wins_over_the_parts() {
        let row = Row {
            text: "a.rs".into(),
            trail: Some("from b.rs".into()),
            label: Some("a.rs renamed from b.rs".into()),
            ..Row::default()
        };
        assert_eq!(row.label(), "a.rs renamed from b.rs");
    }

    #[test]
    fn hidden_characters_in_a_row_show_as_escapes() {
        let row = Row {
            lead: vec![Part::Id(IdKind::Commit, "a\u{1B}[31m".into())],
            text: "src/x\u{202E}y.rs".into(),
            trail: Some("\u{2066}t".into()),
            ..Row::default()
        };
        assert_eq!(row.label(), r"a\u001b[31m src/x\u202ey.rs \u2066t");
        let row = Row { text: "a".into(), label: Some("b\u{200B}".into()), ..Row::default() };
        assert_eq!(row.label(), r"b\u200b");
    }

    #[test]
    fn a_label_joins_the_parts_present() {
        let lead = vec![Part::Id(IdKind::Commit, "abc".into()), Part::Plain("09:00".into())];
        let row = Row { lead, text: "a.txt".into(), ..Row::default() };
        assert_eq!(row.label(), "abc 09:00 a.txt");
        let row = Row { text: "a.txt".into(), trail: Some("(inherited)".into()), ..Row::default() };
        assert_eq!(row.label(), "a.txt (inherited)");
        let row = Row {
            lead: vec![Part::Operation("op".into())],
            trail: Some("(absent)".into()),
            ..Row::default()
        };
        assert_eq!(row.label(), "op (absent)");
    }
}
