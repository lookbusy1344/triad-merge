//! The toolbar (spec §5, §6.3): a button for each window action, in groups.

use std::borrow::Cow;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ObservedElement;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, Theme, h_flex};
use gpui_kit::{
    Action, AnyElement, App, ClickEvent, Div, ElementId, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use merge_core::merge3::{LEFT, RIGHT, Source};
use merge_view::nav::Sides;

use crate::i18n::{self, Locale};
use crate::menu_button::{Item, MenuButton, Run};
use crate::scale;
use crate::window::TOOLBAR_ID;
use crate::{
    ClearChoice, Find, GoToLine, NextConflict, NextDifference, PreviousConflict,
    PreviousDifference, Redo, Save, SaveAndExit, TakeLeftThenRight, TakeRightThenLeft, ToggleBase,
    ToggleBasePane, ToggleExecutable, ToggleLeft, ToggleRight, ToggleSoftWrap, ToggleSyntax,
    ToggleWhitespace, Undo,
};
use crate::{ViewTicks, logo, menu_bar, strings, tooltip};

/// A toolbar button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    PreviousDifference,
    NextDifference,
    PreviousConflict,
    NextConflict,
    Left,
    Base,
    Right,
    LeftThenRight,
    RightThenLeft,
    Clear,
    Undo,
    Redo,
    BasePane,
    Find,
    GoToLine,
    Syntax,
    SoftWrap,
    Whitespace,
    /// The change to a selection's executable bit, which only a selection with one shows.
    Executable,
}

/// The mark that opens the About window, also used by tests.
pub const MARK_ID: &str = "mark";

/// The menu button of the picks beyond Left and Right, and its label; also used by tests.
pub const MORE_ID: &str = "tool-more";
pub const MORE_LABEL_ID: &str = "tool-label-more";
pub use crate::menu_button::POPUP_MENU_ID;
/// The buttons that write the output, at the right end of the toolbar; also used by tests.
pub const SAVE_ID: &str = "tool-save";
pub const SAVE_AND_EXIT_ID: &str = "tool-save-and-exit";

/// The icon of Save, here and in the split window.
pub(crate) const SAVE_ICON: IconName = IconName::Save;
/// The icon of Undo, in the toolbar and in the split and absorb windows.
pub(crate) const UNDO_ICON: IconName = IconName::Undo2;

/// The More button's icon.
pub(crate) const MORE_ICON: IconName = IconName::SquareMenu;
/// The picks the More menu offers, at their positions in the menu.
fn more_menu() -> [(Tool, SharedString); 4] {
    [
        (Tool::Base, strings::base()),
        (Tool::LeftThenRight, strings::left_then_right()),
        (Tool::RightThenLeft, strings::right_then_left()),
        (Tool::Clear, strings::none()),
    ]
}
pub const MORE_MENU_BASE: usize = 0;
pub const MORE_MENU_LEFT_THEN_RIGHT: usize = 1;
pub const MORE_MENU_RIGHT_THEN_LEFT: usize = 2;
pub const MORE_MENU_NONE: usize = 3;

/// The narrowest window whose merge toolbar shows its English labels at the default text
/// size; a narrower one shows icons alone. It fits the short English reference badge.
pub const LABELS_MIN_WIDTH: Pixels = px(1008.);
/// The same for the toolbar of a selection, which has no conflict controls and no badge.
pub const SELECTION_LABELS_MIN_WIDTH: Pixels = px(710.);
/// The same for the toolbar of a selection that changes the file's executable bit.
pub const EXECUTABLE_LABELS_MIN_WIDTH: Pixels = px(738.);
/// The same for the toolbar of a read-only merge, which has no picks and no write buttons.
pub const READ_ONLY_LABELS_MIN_WIDTH: Pixels = px(636.);
/// The narrowest window whose merge toolbar fits without its labels and with the short badge,
/// at the default text size.
pub const COMPACT_MIN_WIDTH: Pixels = px(818.);

/// The toolbars of the merge window. Each has its own controls, so each shows its labels from
/// its own width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolbar {
    /// A merge, with its conflict badge.
    Merge(Badge),
    /// A selection of the changes in a file.
    Selection,
    /// A selection with the change to the file's executable bit.
    Executable,
    /// A read-only merge, with its conflict badge.
    ReadOnly(Badge),
}

impl Toolbar {
    /// The controls, in groups, from left to right.
    pub(crate) const fn groups(self) -> &'static [&'static [Control]] {
        match self {
            Self::Merge(_) => &GROUPS,
            Self::Selection => &SELECTION_GROUPS,
            Self::Executable => &EXECUTABLE_GROUPS,
            Self::ReadOnly(_) => &READ_ONLY_GROUPS,
        }
    }

    /// What the conflict badge can show, when the toolbar has one.
    const fn badge(self) -> Option<Badge> {
        match self {
            Self::Merge(badge) | Self::ReadOnly(badge) => Some(badge),
            Self::Selection | Self::Executable => None,
        }
    }

    /// Whether the toolbar ends with Save and Save & Exit.
    pub(crate) const fn writes(self) -> bool {
        !matches!(self, Self::ReadOnly(_))
    }

    /// The narrowest window that shows the English labels at the default text size.
    const fn english_labels_min_width(self) -> Pixels {
        match self {
            Self::Merge(_) => LABELS_MIN_WIDTH,
            Self::Selection => SELECTION_LABELS_MIN_WIDTH,
            Self::Executable => EXECUTABLE_LABELS_MIN_WIDTH,
            Self::ReadOnly(_) => READ_ONLY_LABELS_MIN_WIDTH,
        }
    }
}
/// The longest conflict badge at two-digit counts, which the label threshold makes room for:
/// conflict 10 of 12 with 12 unresolved, and in a merge of more than two sides, 3 of 3 sides.
const REFERENCE_CONFLICT: usize = 10;
const REFERENCE_CONFLICTS: usize = 12;
const REFERENCE_SIDES: Sides = Sides { kept: 3, of: 3 };

/// How much the conflict badge says about the current conflict. A window too narrow for the
/// full badge drops its unresolved count, which the status bar also gives, before any label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeForm {
    /// The conflict, its sides, and the unresolved count.
    Full,
    /// The conflict and its sides.
    Short,
}

impl BadgeForm {
    /// The form a window of `width` shows, when the full badge needs `full_min_width`.
    #[must_use]
    pub(crate) fn for_width(width: Pixels, full_min_width: Pixels) -> Self {
        if width >= full_min_width { Self::Full } else { Self::Short }
    }
}

/// What the conflict badge shows, which sets the room the toolbar keeps for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    /// The counts of a three-way merge.
    Counts,
    /// The counts and, in a conflict, the sides it keeps: a merge of more than two sides.
    Sides,
}

impl Badge {
    /// The reference badge in `locale`, in `form`.
    fn reference(self, locale: Locale, form: BadgeForm) -> Cow<'static, str> {
        let sides = (self == Self::Sides).then_some(REFERENCE_SIDES);
        let unresolved = (form == BadgeForm::Full).then_some(REFERENCE_CONFLICTS);
        strings::current_conflict_badge(
            locale,
            REFERENCE_CONFLICT,
            REFERENCE_CONFLICTS,
            sides,
            unresolved,
        )
        .into()
    }
}

/// A toolbar control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    /// One button, with a label when the tool has one.
    Button(Tool),
    /// Previous and next as icons, with the label between them.
    Pair(Tool, Tool),
    /// A menu of the picks beyond Left and Right.
    More,
}

impl Control {
    /// The label the control shows in `locale`, when labels show.
    fn label_in(self, locale: Locale) -> Option<Cow<'static, str>> {
        match self {
            Self::Button(tool) | Self::Pair(tool, _) => strings::tool_label_in(locale, tool),
            Self::More => Some(strings::more_in(locale)),
        }
    }

    /// The first step of [`Labels`] that drops the control's label.
    const fn label_dropped_at(self) -> Labels {
        match self {
            Self::More => Labels::NoMore,
            Self::Button(_) => Labels::Navigation,
            Self::Pair(..) => Labels::None,
        }
    }

    /// Whether the control shows its label at step `labels`.
    fn shows_label(self, labels: Labels) -> bool {
        labels < self.label_dropped_at()
    }

    /// The number of buttons of the control.
    const fn buttons(self) -> f32 {
        match self {
            Self::Button(_) | Self::More => 1.,
            Self::Pair(..) => 2.,
        }
    }

    /// The width the control's label adds to it, besides the label's text. A pair's label stands
    /// between its buttons and adds its text alone.
    const fn label_extra(self) -> Pixels {
        match self {
            Self::Button(_) | Self::More => LABELLED_BUTTON_EXTRA,
            Self::Pair(..) => Pixels::ZERO,
        }
    }

    /// The tools the control runs.
    #[cfg(test)]
    fn tools(self) -> Vec<Tool> {
        match self {
            Self::Button(tool) => vec![tool],
            Self::Pair(previous, next) => vec![previous, next],
            Self::More => more_menu().map(|(tool, _)| tool).to_vec(),
        }
    }
}

/// Which text labels the toolbar shows. A narrower window drops them in steps, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Labels {
    /// Every label.
    All,
    /// Every label but More's.
    NoMore,
    /// The labels of the navigation pairs, which tell the chevrons of a difference from those
    /// of a conflict.
    Navigation,
    /// No label.
    None,
}

impl Labels {
    /// The labels a merge window of `width` shows.
    #[must_use]
    pub(crate) fn for_width(width: Pixels, steps: LabelSteps) -> Self {
        if width >= steps.all {
            Self::All
        } else if width >= steps.no_more {
            Self::NoMore
        } else if width >= steps.navigation {
            Self::Navigation
        } else {
            Self::None
        }
    }
}

/// The narrowest window for each step of [`Labels`] that shows a label.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelSteps {
    pub all: Pixels,
    pub no_more: Pixels,
    pub navigation: Pixels,
    /// The narrowest window that shows each button, without labels.
    pub none: Pixels,
}

/// gpui-component's small `Button` with a label: 8 px padding at each side, a 14 px icon and a
/// 4 px gap. Without one it is a 24 px square.
const SMALL_BUTTON_PADDING: f32 = 8.;
const SMALL_BUTTON_ICON: f32 = 14.;
const SMALL_BUTTON_GAP: f32 = 4.;
const ICON_BUTTON_SIZE: f32 = 24.;
/// The gaps between the controls of a group and between the groups (`gap_1`, `gap_4`).
const CONTROL_GAP: f32 = 4.;
const GROUP_GAP: f32 = 16.;
/// The room that the traffic lights of macOS take, in each window width here. Its size does not
/// follow the base size.
const TRAFFIC_LIGHTS_ROOM: Pixels = px(80.);
/// The width a label adds to a small button at the default base size, besides its text: 10 px.
const LABELLED_BUTTON_EXTRA: Pixels =
    px(2. * SMALL_BUTTON_PADDING + SMALL_BUTTON_ICON + SMALL_BUTTON_GAP - ICON_BUTTON_SIZE);

/// The tools that toggle a source in the current region's pick.
pub(crate) const PICKS: [Tool; 3] = [Tool::Left, Tool::Base, Tool::Right];

/// The toggles that `ticks` turns on, as the menus tick them.
pub(crate) fn views_on(ticks: ViewTicks) -> impl Iterator<Item = Tool> {
    [
        (Tool::BasePane, ticks.base_pane),
        (Tool::Syntax, ticks.syntax),
        (Tool::SoftWrap, ticks.soft_wrap),
        (Tool::Whitespace, ticks.whitespace),
        (Tool::Executable, ticks.executable == Some(true)),
    ]
    .into_iter()
    .filter_map(|(tool, on)| on.then_some(tool))
}

/// The merge window's controls, in groups, from left to right.
pub(crate) const GROUPS: [&[Control]; 4] = [
    &[
        Control::Pair(Tool::PreviousDifference, Tool::NextDifference),
        Control::Pair(Tool::PreviousConflict, Tool::NextConflict),
    ],
    &[Control::Button(Tool::Left), Control::Button(Tool::Right), Control::More],
    &[Control::Button(Tool::Undo), Control::Button(Tool::Redo)],
    &[
        Control::Button(Tool::BasePane),
        Control::Button(Tool::Find),
        Control::Button(Tool::GoToLine),
        Control::Button(Tool::Syntax),
        Control::Button(Tool::SoftWrap),
        Control::Button(Tool::Whitespace),
    ],
];

/// The merge window's controls in a selection: its changes have two versions and no conflict,
/// and its base is the left pane.
pub(crate) const SELECTION_GROUPS: [&[Control]; 4] = [
    &[Control::Pair(Tool::PreviousDifference, Tool::NextDifference)],
    &[Control::Button(Tool::Left), Control::Button(Tool::Right)],
    &[Control::Button(Tool::Undo), Control::Button(Tool::Redo)],
    &[
        Control::Button(Tool::Find),
        Control::Button(Tool::GoToLine),
        Control::Button(Tool::Syntax),
        Control::Button(Tool::SoftWrap),
        Control::Button(Tool::Whitespace),
    ],
];

/// [`SELECTION_GROUPS`], with the change to the file's executable bit beside the picks of its
/// lines.
pub(crate) const EXECUTABLE_GROUPS: [&[Control]; 4] = [
    SELECTION_GROUPS[0],
    &[Control::Button(Tool::Left), Control::Button(Tool::Right), Control::Button(Tool::Executable)],
    SELECTION_GROUPS[2],
    SELECTION_GROUPS[3],
];

/// The read-only merge window's controls (spec §7.5.4): navigation and views, no picks or
/// undo.
pub(crate) const READ_ONLY_GROUPS: [&[Control]; 2] = [GROUPS[0], GROUPS[3]];

/// The diff window's controls, in groups, from left to right. It has no merge regions.
pub(crate) const DIFF_GROUPS: [&[Control]; 4] = [
    &[Control::Pair(Tool::PreviousDifference, Tool::NextDifference)],
    &[Control::Button(Tool::Undo), Control::Button(Tool::Redo)],
    &[Control::Button(Tool::Find)],
    &[
        Control::Button(Tool::Syntax),
        Control::Button(Tool::SoftWrap),
        Control::Button(Tool::Whitespace),
    ],
];

/// The narrowest window whose `toolbar` shows its labels in text of `text_size`, with the
/// short badge: its English threshold, less the text of its English labels, its Save & Exit
/// and its short reference badge at the default size, plus the same text in the run's
/// language at `text_size`. Each text is rounded up to a whole pixel, as the layout sizes a
/// text element. The buttons, gaps and padding follow the base size.
#[must_use]
pub fn labels_min_width(toolbar: Toolbar, text_size: Pixels, window: &Window) -> Pixels {
    min_width(toolbar, BadgeForm::Short, text_size, window)
}

/// The narrowest window whose `toolbar` shows its labels and its full badge in text of
/// `text_size`: [`labels_min_width`] with the full reference badge in place of the short one.
/// A toolbar without a badge shows its labels and nothing more from the same width.
#[must_use]
pub fn full_badge_min_width(toolbar: Toolbar, text_size: Pixels, window: &Window) -> Pixels {
    min_width(toolbar, BadgeForm::Full, text_size, window)
}

/// The narrowest window for each step of the labels of `toolbar` in text of `text_size`. Each
/// step below [`labels_min_width`] takes away the width of the labels it drops.
#[must_use]
pub fn label_steps(toolbar: Toolbar, text_size: Pixels, window: &Window) -> LabelSteps {
    let locale = i18n::current();
    let factor = scale::factor_in(window);
    let dropped_at = |step: Labels| {
        controls(toolbar)
            .filter(|control| control.label_dropped_at() == step)
            .filter_map(|control| {
                let text = control.label_in(locale)?;
                Some(text_width(text, text_size, window) + control.label_extra() * factor)
            })
            .fold(Pixels::ZERO, |total, width| total + width)
    };
    let all = labels_min_width(toolbar, text_size, window);
    let no_more = all - dropped_at(Labels::NoMore);
    let navigation = no_more - dropped_at(Labels::Navigation);
    LabelSteps { all, no_more, navigation, none: navigation - dropped_at(Labels::None) }
}

fn controls(toolbar: Toolbar) -> impl Iterator<Item = Control> {
    toolbar.groups().iter().flat_map(|group| group.iter().copied())
}

/// The width of `text` in text of `size`, rounded up to a whole pixel, as the layout sizes a
/// text element.
fn text_width(text: Cow<'static, str>, size: Pixels, window: &Window) -> Pixels {
    let run = window.text_style().to_run(text.len());
    window.text_system().shape_line(i18n::shared(text), size, &[run], None).width.ceil()
}

fn min_width(toolbar: Toolbar, form: BadgeForm, text_size: Pixels, window: &Window) -> Pixels {
    let width = |locale: Locale, badge: Option<Badge>, form, size| {
        controls(toolbar)
            .filter_map(|control| control.label_in(locale))
            .chain(toolbar.writes().then(|| strings::save_and_exit_in(locale)))
            .chain(badge.map(|badge| badge.reference(locale, form)))
            .map(|text| text_width(text, size, window))
            .fold(Pixels::ZERO, |total, width| total + width)
    };
    // The English threshold makes room for the short badge of a three-way merge.
    let english_badge = toolbar.badge().map(|_| Badge::Counts);
    let controls = toolbar.english_labels_min_width()
        - width(Locale::En, english_badge, BadgeForm::Short, crate::TOOLBAR_FONT_SIZE);
    TRAFFIC_LIGHTS_ROOM
        + (controls - TRAFFIC_LIGHTS_ROOM) * scale::factor_in(window)
        + width(i18n::current(), toolbar.badge(), form, text_size)
}

/// The groups of `toolbar` that fit in a window of `width` with text of `text_size`. Without a
/// label to drop, a narrower window drops the groups at the right, whose actions are in the
/// menus too. The first group stays.
pub(crate) fn fitting_groups(
    toolbar: Toolbar,
    width: Pixels,
    text_size: Pixels,
    window: &Window,
) -> &'static [&'static [Control]] {
    let factor = scale::factor_in(window);
    let mut groups = toolbar.groups();
    let mut least = label_steps(toolbar, text_size, window).none;
    while width < least
        && let [kept @ .., last] = groups
        && !kept.is_empty()
    {
        least -= group_width(last) * factor;
        groups = kept;
    }
    groups
}

/// The width of `group` without labels at the default base size, with the gap before it.
fn group_width(group: &[Control]) -> Pixels {
    let buttons: Pixels =
        group.iter().map(|control| px(control.buttons() * ICON_BUTTON_SIZE)).sum();
    let gaps = group.iter().skip(1).map(|_| px(CONTROL_GAP)).sum::<Pixels>();
    buttons + gaps + px(GROUP_GAP)
}

/// Save, an icon button as the tools are, and Save & Exit, the window's default action
/// (`docs/STYLE.md` § Controls) with its label in the toolbar's text of `text_size`. Their
/// tooltips show the keys bound in `context`. A click leaves the focus where it was, as the
/// tools' clicks do.
pub(crate) fn write_buttons(
    context: &'static str,
    text_size: Pixels,
    cx: &App,
) -> impl IntoElement {
    let write = |id: &'static str, button: Button, label: SharedString, action: Box<dyn Action>| {
        let tip = tooltip::build_with_action(label.clone(), action.boxed_clone(), context);
        let button =
            button.accessibility_label(label).on_click(move |_: &ClickEvent, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx);
            });
        tooltip::wrap(id, button, tip)
    };
    let save_and_exit = i18n::shared(strings::save_and_exit_in(i18n::current()));
    h_flex()
        .flex_none()
        .gap_1()
        .child(write(
            SAVE_ID,
            Button::new(SAVE_ID).ghost().small().icon(SAVE_ICON),
            strings::menu::save(),
            Box::new(Save),
        ))
        .child(write(
            SAVE_AND_EXIT_ID,
            crate::button::default_fill(SAVE_AND_EXIT_ID, cx)
                .child(div().text_size(text_size).child(save_and_exit.clone())),
            save_and_exit,
            Box::new(SaveAndExit),
        ))
}

/// Every tool `groups` runs, in order.
#[cfg(test)]
pub(crate) fn tools(groups: &[&[Control]]) -> impl Iterator<Item = Tool> {
    groups.iter().flat_map(|group| group.iter()).flat_map(|&control| control.tools())
}

/// The mark, as the button that opens the About window.
pub(crate) fn mark(dark: bool) -> Stateful<Div> {
    mark_button(MARK_ID, logo::mark(dark), strings::about_title(), crate::about::show)
}

/// The mark of an application, as a button that runs `open`, with `name` as its tooltip. It
/// claims the press: in the title bar of Windows, a press nothing claims starts the system's
/// window move, which swallows the release and with it the click.
#[must_use]
pub fn mark_button(
    id: &'static str,
    mark: impl IntoElement,
    name: SharedString,
    open: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    let button = Button::new(id)
        .ghost()
        .small()
        .child(mark)
        .accessibility_label(name.clone())
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_: &ClickEvent, _, cx| open(cx));
    tooltip::wrap(id, button, tooltip::build(name))
}

/// A button of a toolbar.
#[derive(Debug)]
pub struct ToolButton {
    pub id: ElementId,
    pub icon: IconName,
    /// The accessible name and the tooltip, which also shows the keys of the action.
    pub name: SharedString,
    /// The ID and the text of the label beside the icon.
    pub label: Option<(ElementId, SharedString)>,
    pub action: Box<dyn Action>,
    pub is_disabled: bool,
    /// Whether a toggle is on; none for a button that is not a toggle.
    pub is_on: Option<bool>,
}

impl ToolButton {
    /// The button without its tooltip, with a label of `text_size`. A click leaves the focus
    /// where it was.
    fn button(self, text_size: Pixels) -> Button {
        let Self { id, icon, name, label, action, is_disabled, is_on } = self;
        Button::new(id)
            .ghost()
            .small()
            .icon(icon)
            // A label takes the button's own text size, so the text goes in as a child.
            .children(
                label
                    .map(|(id, text)| div().id(id).test_support().text_size(text_size).child(text)),
            )
            .accessibility_label(name)
            .disabled(is_disabled)
            .when_some(is_on, |button, is_on| button.selected(is_on).toggled(is_on))
            .on_click(move |_: &ClickEvent, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx);
            })
    }

    /// The button with its tooltip, which shows the keys that are bound in `context`.
    #[must_use]
    pub fn render(self, context: &'static str, text_size: Pixels) -> Stateful<Div> {
        let tip = tooltip::build_with_action(self.name.clone(), self.action.boxed_clone(), context);
        tooltip::wrap(self.id.clone(), self.button(text_size), tip)
    }
}

/// A toolbar with the accessible name `label`: `mark`, then `groups` of controls.
#[must_use]
pub fn frame(
    label: SharedString,
    mark: Option<Stateful<Div>>,
    groups: Vec<Vec<AnyElement>>,
    theme: &Theme,
) -> ObservedElement<Stateful<Div>> {
    h_flex()
        .id(TOOLBAR_ID)
        .test_support()
        .role(Role::Toolbar)
        .aria_label(label)
        .w_full()
        .px_2()
        .gap_4()
        .font_family(theme.font_family.clone())
        .children(mark)
        .children(groups.into_iter().map(|group| h_flex().gap_1().children(group)))
}

/// A toolbar of `groups`, labelled `label`, whose tooltips show the keys in `context`, with
/// text of `text_size`. The toggles in `pressed` show pressed.
pub(crate) fn bar(
    label: SharedString,
    groups: &[&[Control]],
    context: &'static str,
    theme: &Theme,
    labels: Labels,
    text_size: Pixels,
    pressed: &[Tool],
) -> impl IntoElement + ParentElement + Styled + use<> {
    // Linux and Windows show the mark in the title bar.
    let mark = (!menu_bar::IN_WINDOW).then(|| mark(theme.is_dark()));
    let controls = |group: &&[Control]| {
        group
            .iter()
            .map(|&control| {
                render(control, context, control.shows_label(labels), text_size, pressed)
            })
            .collect()
    };
    frame(label, mark, groups.iter().map(controls).collect(), theme)
}

fn render(
    control: Control,
    context: &'static str,
    labelled: bool,
    text_size: Pixels,
    pressed: &[Tool],
) -> AnyElement {
    match control {
        Control::Button(tool) => {
            let button = tool.button(labelled, text_size).when(tool.toggles(), |button| {
                let on = pressed.contains(&tool);
                button.selected(on).toggled(on)
            });
            tool.with_tooltip(button, context).into_any_element()
        }
        Control::Pair(previous, next) => h_flex()
            .child(previous.with_tooltip(previous.button(false, text_size), context))
            .children(
                strings::tool_label(previous)
                    .filter(|_| labelled)
                    .map(|text| label(previous, text, text_size)),
            )
            .child(next.with_tooltip(next.button(false, text_size), context))
            .into_any_element(),
        // The menu's text matches the toolbar's labels. Base ticks while the region takes it.
        Control::More => MenuButton::new(
            MORE_ID,
            more_trigger(labelled, text_size),
            strings::more_menu(),
            context,
            text_size,
            more_menu().into_iter().map(|(tool, label)| Item {
                icon: tool.icon(),
                label,
                run: Run::Action(tool.action()),
                checked: tool.toggles().then(|| pressed.contains(&tool)),
            }),
        )
        .tooltip(Rc::new(tooltip::build(strings::more_menu())))
        .into_any_element(),
    }
}

/// The button that opens the More menu, with its label when `labelled`.
fn more_trigger(labelled: bool, text_size: Pixels) -> Button {
    Button::new(MORE_ID)
        .ghost()
        .small()
        .icon(MORE_ICON)
        .children(labelled.then(|| {
            div().id(MORE_LABEL_ID).test_support().text_size(text_size).child(strings::more())
        }))
        .accessibility_label(strings::more_menu())
}

/// A tool's text label, in the toolbar's text.
fn label(tool: Tool, text: SharedString, text_size: Pixels) -> impl IntoElement {
    div().id(tool.label_id()).test_support().text_size(text_size).child(text)
}

impl Tool {
    /// The button's element id, also used by tests.
    #[must_use]
    pub fn id(self) -> ElementId {
        ElementId::Name(format!("tool-{self:?}").into())
    }

    /// The id of the button's text label, also used by tests.
    #[must_use]
    pub fn label_id(self) -> ElementId {
        ElementId::Name(format!("tool-label-{self:?}").into())
    }

    /// `button` with the tool's tooltip, which shows the keys bound in `context`.
    fn with_tooltip(self, button: Button, context: &'static str) -> Stateful<Div> {
        let build = tooltip::build_with_action(strings::tool_name(self), self.action(), context);
        tooltip::wrap(self.id(), button, build)
    }

    /// The button: its icon, and its label when it has one and is `labelled`. A click leaves
    /// the focus where it was.
    fn button(self, labelled: bool, text_size: Pixels) -> Button {
        ToolButton {
            id: self.id(),
            icon: self.icon(),
            name: strings::tool_name(self),
            label: strings::tool_label(self)
                .filter(|_| labelled)
                .map(|text| (self.label_id(), text)),
            action: self.action(),
            is_disabled: false,
            is_on: None,
        }
        .button(text_size)
    }

    /// Whether the button is a toggle, shown pressed while its state is on: a source in the
    /// current region's pick, or a view.
    #[must_use]
    pub const fn toggles(self) -> bool {
        matches!(
            self,
            Self::Left
                | Self::Base
                | Self::Right
                | Self::BasePane
                | Self::Syntax
                | Self::SoftWrap
                | Self::Whitespace
                | Self::Executable
        )
    }

    /// The source a pick button toggles in the current region.
    #[must_use]
    pub const fn source(self) -> Option<Source> {
        match self {
            Self::Left => Some(Source::Side(LEFT)),
            Self::Base => Some(Source::Base(0)),
            Self::Right => Some(Source::Side(RIGHT)),
            _ => None,
        }
    }

    /// The action the button runs, the same one as its key.
    pub(crate) fn action(self) -> Box<dyn Action> {
        match self {
            Self::PreviousDifference => Box::new(PreviousDifference),
            Self::NextDifference => Box::new(NextDifference),
            Self::PreviousConflict => Box::new(PreviousConflict),
            Self::NextConflict => Box::new(NextConflict),
            Self::Left => Box::new(ToggleLeft),
            Self::Base => Box::new(ToggleBase),
            Self::Right => Box::new(ToggleRight),
            Self::LeftThenRight => Box::new(TakeLeftThenRight),
            Self::RightThenLeft => Box::new(TakeRightThenLeft),
            Self::Clear => Box::new(ClearChoice),
            Self::Undo => Box::new(Undo),
            Self::Redo => Box::new(Redo),
            Self::BasePane => Box::new(ToggleBasePane),
            Self::Find => Box::new(Find),
            Self::GoToLine => Box::new(GoToLine),
            Self::Syntax => Box::new(ToggleSyntax),
            Self::SoftWrap => Box::new(ToggleSoftWrap),
            Self::Whitespace => Box::new(ToggleWhitespace),
            Self::Executable => Box::new(ToggleExecutable),
        }
    }

    /// The button's icon. Every tool has its own.
    pub(crate) fn icon(self) -> IconName {
        match self {
            Self::PreviousDifference => IconName::ChevronUp,
            Self::NextDifference => IconName::ChevronDown,
            Self::PreviousConflict => IconName::ChevronsUp,
            Self::NextConflict => IconName::ChevronsDown,
            Self::Left => IconName::SquareArrowLeft,
            Self::Base => IconName::SquareDot,
            Self::Right => IconName::SquareArrowRight,
            Self::LeftThenRight => IconName::ArrowLeftRight,
            Self::RightThenLeft => IconName::ArrowRightLeft,
            Self::Clear => IconName::Eraser,
            Self::Undo => UNDO_ICON,
            Self::Redo => IconName::Redo2,
            Self::BasePane => IconName::Columns3,
            Self::Find => IconName::Search,
            Self::GoToLine => IconName::Hash,
            Self::Syntax => IconName::Highlighter,
            Self::SoftWrap => IconName::TextWrap,
            Self::Whitespace => IconName::Pilcrow,
            Self::Executable => IconName::Terminal,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// The number of `Tool` variants.
    const TOOL_COUNT: usize = 18;

    #[test]
    fn the_toolbar_takes_the_ui_font() {
        let mut theme = Theme::default();
        theme.font_family = "UI".into();
        theme.mono_font_family = "Mono".into();
        let mut bar =
            bar("Toolbar".into(), &DIFF_GROUPS, "Diff", &theme, Labels::All, px(8.4), &[]);
        assert_eq!(bar.style().text.font_family, Some("UI".into()));
    }

    #[test]
    fn every_tool_has_its_own_icon() {
        let icons: HashSet<_> = tools(&GROUPS).map(Tool::icon).collect();
        assert_eq!(icons.len(), TOOL_COUNT);
    }

    #[test]
    fn the_merge_toolbar_runs_every_tool_once() {
        let all: Vec<_> = tools(&GROUPS).collect();
        let distinct: HashSet<_> = all.iter().copied().collect();
        assert_eq!((all.len(), distinct.len()), (TOOL_COUNT, TOOL_COUNT));
    }

    #[test]
    fn both_windows_toggle_soft_wrap_from_the_toolbar() {
        assert!(tools(&GROUPS).any(|tool| tool == Tool::SoftWrap));
        assert!(tools(&DIFF_GROUPS).any(|tool| tool == Tool::SoftWrap));
        assert_eq!(Tool::SoftWrap.icon(), IconName::TextWrap);
    }

    #[test]
    fn both_windows_toggle_whitespace_from_the_toolbar_after_soft_wrap() {
        let last = |groups: &[&[Control]]| tools(groups).last();
        assert_eq!(last(&GROUPS), Some(Tool::Whitespace));
        assert_eq!(last(&DIFF_GROUPS), Some(Tool::Whitespace));
        assert_eq!(Tool::Whitespace.icon(), IconName::Pilcrow);
        assert!(Tool::Whitespace.toggles());
    }

    #[test]
    fn each_step_of_the_labels_shows_from_its_minimum_width() {
        let steps =
            LabelSteps { all: px(300.), no_more: px(200.), navigation: px(100.), none: px(50.) };
        let one = px(1.);
        assert_eq!(Labels::for_width(steps.all, steps), Labels::All);
        assert_eq!(Labels::for_width(steps.all - one, steps), Labels::NoMore);
        assert_eq!(Labels::for_width(steps.no_more, steps), Labels::NoMore);
        assert_eq!(Labels::for_width(steps.no_more - one, steps), Labels::Navigation);
        assert_eq!(Labels::for_width(steps.navigation, steps), Labels::Navigation);
        assert_eq!(Labels::for_width(steps.navigation - one, steps), Labels::None);
    }

    #[test]
    fn more_drops_its_label_first_and_the_navigation_last() {
        let shown = |control: Control| {
            [Labels::All, Labels::NoMore, Labels::Navigation, Labels::None]
                .map(|labels| control.shows_label(labels))
        };
        assert_eq!(shown(Control::More), [true, false, false, false]);
        assert_eq!(shown(Control::Button(Tool::Left)), [true, true, false, false]);
        let navigation = Control::Pair(Tool::PreviousDifference, Tool::NextDifference);
        assert_eq!(shown(navigation), [true, true, true, false]);
    }

    #[test]
    fn the_navigation_icons_point_the_way_they_go() {
        assert_eq!(Tool::PreviousDifference.icon(), IconName::ChevronUp);
        assert_eq!(Tool::NextDifference.icon(), IconName::ChevronDown);
        assert_eq!(Tool::PreviousConflict.icon(), IconName::ChevronsUp);
        assert_eq!(Tool::NextConflict.icon(), IconName::ChevronsDown);
    }
}
