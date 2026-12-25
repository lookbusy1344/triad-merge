//! The new commits of a routing host: the commits of the split window and the new commits
//! of the absorb window. Each new commit is a target after the host's other targets, with a
//! row over a description field on a band of its colour. The add button over the list adds a
//! commit while a digit key can reach it. The remove button on each commit removes it while
//! more than the fewest commits stay. The later commits then move up one place.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, Focusable as _,
    IntoElement as _, SharedString, Window,
};

use crate::pick_list::{self, Row, State};
use crate::route_view::{self, FIRST_TARGET, KEYED_TARGETS};
use crate::strings::{self, SplitBlock};
use crate::tool_window;

/// The element ids tests look up.
pub const ADD_ID: &str = "new-commit-add";

/// The id of the row of new commit `commit`, counted from 1 as the command line counts it.
#[must_use]
pub fn row_id(commit: usize) -> ElementId {
    ElementId::Name(format!("new-commit-{commit}").into())
}

/// The id of the remove button of new commit `commit`, counted from 1.
#[must_use]
pub fn remove_id(commit: usize) -> ElementId {
    ElementId::Name(format!("new-commit-remove-{commit}").into())
}

/// The id of the description field of new commit `commit`, counted from 1.
#[must_use]
pub fn description_id(commit: usize) -> ElementId {
    ElementId::Name(format!("new-commit-description-{commit}").into())
}

/// The text a host shows for its new commits.
pub(crate) struct Labels {
    /// The row of new commit `commit`, which is target `target`, with the number of changes
    /// that go into it.
    pub row: fn(target: usize, commit: usize, changes: usize) -> pick_list::Row,
    /// The placeholder and accessible name of new commit `commit`'s description field.
    pub description: fn(commit: usize) -> SharedString,
    /// Why the write is off: new commit `commit` lacks what the reason names.
    pub blocked: fn(commit: usize, reason: SplitBlock) -> SharedString,
    /// The question before new commit `commit`, which takes changes, goes.
    pub remove_title: fn(commit: usize) -> SharedString,
}

/// What a remove button does: remove new commit `commit` of the host, from 1.
pub(crate) type Remove<T> = fn(&mut T, usize, &mut Window, &mut Context<T>);

/// Where the current change goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// No change is current.
    Nothing,
    /// It stays in the source.
    Source,
    Target(usize),
}

impl Chosen {
    /// Whether the current change goes to `to`, or stays in the source for none.
    pub(crate) fn is(self, to: Option<usize>) -> bool {
        self == to.map_or(Self::Source, Self::Target)
    }
}

/// What the rows of the commits show.
pub(crate) struct RowState {
    pub chosen: Chosen,
    pub state: State,
    /// The opacity of the fill of each commit's chip.
    pub band_opacity: f32,
}

pub(crate) struct NewCommits {
    /// The target of new commit 1.
    first: usize,
    /// The fewest new commits. The remove button stops there.
    least: usize,
    count: usize,
    /// The description field of each new commit, commit 1 first. [`Self::prepare`] adds the
    /// field of a new commit, because a field needs the window.
    descriptions: Vec<Entity<InputState>>,
    /// The text of each description field that [`Self::prepare`] has yet to add, commit 1
    /// first after the fields that exist.
    preset: Vec<String>,
    /// A read of the descriptions runs: the fields take no text.
    locked: bool,
    labels: Labels,
}

impl NewCommits {
    /// `least` new commits from target 1, the fewest a host keeps.
    pub(crate) fn new(least: usize, labels: Labels) -> Self {
        Self {
            first: FIRST_TARGET,
            least,
            count: least,
            descriptions: Vec::new(),
            preset: Vec::new(),
            locked: false,
            labels,
        }
    }

    /// Start with one new commit for each of `descriptions`, the fewest kept, each field
    /// holding its description.
    pub(crate) fn preset(&mut self, descriptions: Vec<String>) {
        self.count = self.least.max(descriptions.len());
        self.descriptions.clear();
        self.preset = descriptions;
    }

    pub(crate) fn count(&self) -> usize {
        self.count
    }

    /// The target of new commit `commit`, from 1.
    pub(crate) fn target(&self, commit: usize) -> usize {
        self.first + commit - 1
    }

    /// Put new commit 1 at target `first`, after the host's other targets.
    pub(crate) fn set_first(&mut self, first: usize) {
        self.first = first;
    }

    /// Whether a new commit past the last is out of reach of the digit keys.
    pub(crate) fn is_full(&self) -> bool {
        self.target(self.count + 1) > KEYED_TARGETS
    }

    /// Add a new commit unless [`Self::is_full`]. Tells whether it added one.
    pub(crate) fn add(&mut self) -> bool {
        let added = !self.is_full();
        if added {
            self.count += 1;
        }
        added
    }

    /// Whether a new commit can go: more than the fewest stay.
    fn removable(&self) -> bool {
        self.count > self.least
    }

    /// Remove new commit `commit`, from 1, while [`Self::removable`]. The later commits and
    /// their descriptions move up one place. Tells whether it removed one.
    pub(crate) fn remove(&mut self, commit: usize) -> bool {
        let removed = self.removable() && (1..=self.count).contains(&commit);
        if removed {
            self.count -= 1;
            if commit <= self.descriptions.len() {
                self.descriptions.remove(commit - 1);
            }
        }
        removed
    }

    /// The question before new commit `commit` goes with its changes.
    pub(crate) fn remove_title(&self, commit: usize) -> SharedString {
        (self.labels.remove_title)(commit)
    }

    /// Make the description fields read-only while a read of them runs, or editable again.
    pub(crate) fn set_locked(&mut self, locked: bool, cx: &mut App) {
        // The field element sets the mode again at each layout, from `locked`.
        self.locked = locked;
        for field in &self.descriptions {
            field.update(cx, |field, cx| field.set_readonly(locked, cx));
        }
    }

    /// Start again from the fewest new commits, with empty descriptions.
    pub(crate) fn reset(&mut self) {
        self.count = self.least;
        self.descriptions.clear();
        self.preset.clear();
    }

    /// Whether the new commits differ from the start: a commit added, or a description typed.
    pub(crate) fn changed(&self, cx: &App) -> bool {
        self.count != self.least
            || self
                .descriptions
                .iter()
                .take(self.count)
                .any(|field| !field.read(cx).value().trim().is_empty())
    }

    /// The descriptions typed, new commit 1 first, without the space at their ends.
    pub(crate) fn typed(&self, cx: &App) -> Vec<String> {
        self.descriptions
            .iter()
            .take(self.count)
            .map(|field| field.read(cx).value().trim().to_owned())
            .collect()
    }

    /// Why the write is off: the first new commit that takes no change, as `changes` counts
    /// by target, or that has no description.
    pub(crate) fn blocked(
        &self,
        changes: &dyn Fn(usize) -> usize,
        cx: &App,
    ) -> Option<SharedString> {
        let typed = self.typed(cx);
        (1..=self.count).find_map(|commit| {
            let reason = if changes(self.target(commit)) == 0 {
                SplitBlock::NoChange
            } else if typed.get(commit - 1).is_none_or(String::is_empty) {
                SplitBlock::NoDescription
            } else {
                return None;
            };
            Some((self.labels.blocked)(commit, reason))
        })
    }

    /// Give each new commit its description field. A change in a field renders the host
    /// again.
    pub(crate) fn prepare<T: 'static>(&mut self, window: &mut Window, cx: &mut Context<T>) {
        let mut preset = std::mem::take(&mut self.preset).into_iter();
        while self.descriptions.len() < self.count {
            let placeholder = (self.labels.description)(self.descriptions.len() + 1);
            let text = preset.next().unwrap_or_default();
            let field = cx.new(|cx| description_state(placeholder, text, window, cx));
            cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            self.descriptions.push(field);
        }
    }

    /// The button over the list that adds a new commit with `add`; off with `disabled` or
    /// while [`Self::is_full`].
    pub(crate) fn add_button<T: 'static>(
        &self,
        disabled: bool,
        add: fn(&mut T, &mut Context<T>),
        cx: &Context<T>,
    ) -> AnyElement {
        let label = strings::split_add();
        tool_window::icon_button(
            ADD_ID,
            IconName::Plus,
            (label.clone(), label),
            disabled || self.is_full(),
            cx.listener(move |this, _: &ClickEvent, _, cx| add(this, cx)),
        )
        .into_any_element()
    }

    /// The button on new commit `commit` that removes it with `remove`, while it is
    /// [`Self::removable`].
    fn remove_button<T: 'static>(
        &self,
        commit: usize,
        remove: Remove<T>,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        self.removable().then(|| {
            let label = strings::split_remove();
            let click = cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                remove(this, commit, window, cx);
            });
            tool_window::icon_button(
                remove_id(commit),
                IconName::Close,
                (label.clone(), label),
                false,
                click,
            )
            .into_any_element()
        })
    }

    /// The row of each new commit, on a card with a stripe of its colour: its number, its
    /// description field, its count and the button that removes it with `remove`. A click on
    /// the row puts the caret in the field.
    pub(crate) fn rows<T: 'static>(
        &self,
        shown: &RowState,
        changes: &dyn Fn(usize) -> usize,
        remove: Remove<T>,
        cx: &Context<T>,
    ) -> Vec<AnyElement> {
        self.descriptions
            .iter()
            .take(self.count)
            .enumerate()
            .map(|(ix, field)| {
                let commit = ix + 1;
                let target = self.target(commit);
                let colour = route_view::target_colour(target);
                let content = Row {
                    chip: Some(route_view::chip_colour(target, shown.band_opacity)),
                    ..(self.labels.row)(target, commit, changes(target)).counting(changes(target))
                };
                let input = route_view::description_input(field)
                    .id(description_id(commit))
                    .aria_label((self.labels.description)(commit))
                    .readonly(self.locked);
                let controls = pick_list::Controls {
                    field: Some(input.into_any_element()),
                    button: self.remove_button(commit, remove, cx),
                };
                let row = pick_list::row_with(row_id(commit), &content, shown.state, controls, cx);
                let chosen = shown.chosen.is(Some(target));
                let focus = field.read(cx).focus_handle(cx);
                pick_list::choice_in(row, chosen, colour, Some(focus), cx).into_any_element()
            })
            .collect()
    }
}

/// The description field of a new commit, with its unusual characters marked (spec §5).
fn description_state(
    placeholder: SharedString,
    text: String,
    window: &mut Window,
    cx: &mut Context<InputState>,
) -> InputState {
    InputState::new(window, cx)
        .char_marks(crate::window::char_mark)
        .placeholder(placeholder)
        .default_value(text)
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::input::CharMark;
    use gpui_kit::{AppContext as _, SharedString, TestAppContext};

    use super::description_state;

    /// An agent can propose the description.
    #[gpui_kit::test]
    fn the_description_of_a_new_commit_marks_unusual_characters(cx: &mut TestAppContext) {
        cx.update(gpui_kit::component::init);
        cx.add_empty_window().update(|window, cx| {
            let field =
                cx.new(|cx| description_state(SharedString::default(), String::new(), window, cx));
            let marker = field.read(cx).char_marker().expect("a marker");
            assert_eq!(
                ['\u{202E}', '\u{00A0}', 'a'].map(marker),
                [Some(CharMark::Badge), Some(CharMark::Shade), None]
            );
        });
    }
}
