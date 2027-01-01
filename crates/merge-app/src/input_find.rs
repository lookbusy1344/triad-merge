//! Search in the input panes (spec §6.3): the result's search drives every input pane, and
//! each pane steps through its own matches from the controls in its heading.

use std::ops::Range;

use crate::scale::{self, at_base};
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, Div, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use merge_core::merge3::Source;
use merge_view::runs::Matched;
use merge_view::search::{self, Case, Matches, Stop};

use crate::strings;

/// The square side of a heading button: a compact inline button, whose icon takes three quarters.
pub(crate) const HEADING_BUTTON: Rems = at_base(18.);

/// Pane `pane`'s previous-match button, also used by tests.
#[must_use]
pub fn input_match_previous_id(pane: usize) -> ElementId {
    ElementId::Name(format!("input-match-previous-{pane}").into())
}

/// Pane `pane`'s next-match button, also used by tests.
#[must_use]
pub fn input_match_next_id(pane: usize) -> ElementId {
    ElementId::Name(format!("input-match-next-{pane}").into())
}

/// Pane `pane`'s match count, also used by tests.
#[must_use]
pub fn input_match_count_id(pane: usize) -> ElementId {
    ElementId::Name(format!("input-match-count-{pane}").into())
}

/// A step through one pane's matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Next,
    Previous,
}

/// Where a match starts: its input and its first byte there. It names a pane's current match
/// across a search, whose matches renumber.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Start {
    source: Source,
    byte: usize,
}

/// One pane's matches, in byte order, which is row order, and its current one.
#[derive(Debug)]
struct PaneHits {
    matches: Matches,
    current: Option<usize>,
}

/// What following the result's search asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Follow {
    /// The query and case stand; nothing to do.
    Unchanged,
    /// A new query or case: search the panes.
    Search,
    /// The search closed or emptied: the matches are gone.
    Cleared,
}

/// The input panes' matches of the result search's query.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// The query and case the panes are searched for; none while the result's search is
    /// closed or empty.
    query: Option<(String, Case)>,
    /// One entry per visible input pane, in pane order, once a search has landed; none for a
    /// pane whose input that search did not cover.
    panes: Vec<Option<PaneHits>>,
    /// Counts the searches started; a result from an older one is dropped.
    searches: u64,
    /// Stops the search running, once a later one starts or the search closes.
    running: Stop,
    /// Why the last search did not run.
    failed: Option<SharedString>,
}

impl Found {
    /// Follow the result's search to `wanted`, its query and case while it is open and not
    /// empty.
    pub(crate) fn follow(&mut self, wanted: Option<(String, Case)>) -> Follow {
        if wanted == self.query {
            return Follow::Unchanged;
        }
        self.query = wanted;
        if self.query.is_some() {
            Follow::Search
        } else {
            self.clear();
            Follow::Cleared
        }
    }

    /// The query and case the panes are searched for.
    pub(crate) fn query(&self) -> Option<&(String, Case)> {
        self.query.as_ref()
    }

    /// Start a search and stop the one running. The search's result lands with the number
    /// returned; the search checks the [`Stop`] returned.
    pub(crate) fn begin(&mut self) -> (u64, Stop) {
        self.drop_running();
        (self.searches, self.running.clone())
    }

    /// Drop the matches, and stop any search still running.
    fn clear(&mut self) {
        self.panes = Vec::new();
        self.drop_running();
    }

    fn drop_running(&mut self) {
        self.searches += 1;
        self.failed = None;
        std::mem::take(&mut self.running).stop();
    }

    /// Take the matches of search `search`, one entry per visible input pane in pane order,
    /// unless a later search started. Each pane keeps its current match when `keep` names one
    /// still found; otherwise its first match from byte `from(source)` of its input is
    /// current. Returns whether the matches were taken.
    pub(crate) fn land(
        &mut self,
        search: u64,
        matches: Vec<Matches>,
        keep: &[Start],
        from: impl Fn(Source) -> usize,
    ) -> bool {
        if search != self.searches {
            return false;
        }
        self.panes = matches
            .into_iter()
            .map(|matches| {
                let current = keep
                    .iter()
                    .filter(|at| at.source == matches.source)
                    .find_map(|at| matches.starting_at(at.byte))
                    .or_else(|| matches.first_from(from(matches.source)));
                Some(PaneHits { matches, current })
            })
            .collect();
        true
    }

    /// Search `search` did not run. Each pane shows `reason` in place of its count, unless a
    /// later search started.
    pub(crate) fn fail(&mut self, search: u64, reason: SharedString) {
        if search == self.searches {
            self.panes = Vec::new();
            self.failed = Some(reason);
        }
    }

    /// Lay the matches out for the panes now showing `sources`, in pane order: each pane keeps
    /// its input's matches, and a pane newly shown has none until the next search lands.
    pub(crate) fn show(&mut self, sources: &[Source]) {
        if self.panes.is_empty() {
            return;
        }
        let mut old = std::mem::take(&mut self.panes);
        self.panes = sources
            .iter()
            .map(|&source| {
                old.iter_mut()
                    .find(|pane| pane.as_ref().is_some_and(|hits| hits.matches.source == source))
                    .and_then(Option::take)
            })
            .collect();
    }

    fn pane(&self, pane: usize) -> Option<&PaneHits> {
        self.panes.get(pane)?.as_ref()
    }

    /// Where each pane's current match starts.
    pub(crate) fn starts(&self) -> Vec<Start> {
        self.panes
            .iter()
            .flatten()
            .filter_map(|pane| {
                let byte = pane.matches.bytes(pane.current?)?.start;
                Some(Start { source: pane.matches.source, byte })
            })
            .collect()
    }

    /// Pane `pane`'s matches and the index of its current one.
    pub(crate) fn current(&self, pane: usize) -> Option<(&Matches, usize)> {
        let pane = self.pane(pane)?;
        Some((&pane.matches, pane.current?))
    }

    /// Move pane `pane` to its next or previous match, wrapping. Returns whether it moved.
    pub(crate) fn step(&mut self, pane: usize, step: Step) -> bool {
        let Some(hits) = self.panes.get_mut(pane).and_then(Option::as_mut) else {
            return false;
        };
        let Some(current) = hits.current else {
            return false;
        };
        let len = hits.matches.count();
        hits.current = Some(match step {
            Step::Next => search::next(len, current),
            Step::Previous => search::previous(len, current),
        });
        true
    }

    /// Pane `pane`'s count: `n of m`, `No matches` or why the search did not run; `None` before
    /// a search lands.
    pub(crate) fn count(&self, pane: usize) -> Option<String> {
        if let Some(reason) = &self.failed {
            return Some(reason.to_string());
        }
        let hits = self.pane(pane)?;
        Some(hits.current.map_or_else(
            || strings::no_matches().to_string(),
            |current| strings::match_count(current + 1, hits.matches.count()),
        ))
    }

    /// The matches of top pane `pane` that start in its input's line at `line` bytes and touch
    /// `part` of that line, in bytes of the line, each marked as the pane's current match or
    /// not.
    pub(crate) fn in_line(
        &self,
        pane: usize,
        line: Range<usize>,
        part: &Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, Matched)> + '_ {
        let shown = line.start + part.start..line.start + part.end;
        self.pane(pane).into_iter().flat_map(move |hits| {
            let (of_line, touching) =
                (hits.matches.starting_in(&line), hits.matches.touching(&shown));
            let indices = of_line.start.max(touching.start)..of_line.end.min(touching.end);
            indices.filter_map(move |index| {
                let kind =
                    if hits.current == Some(index) { Matched::Current } else { Matched::Other };
                let bytes = hits.matches.bytes(index)?;
                Some((bytes.start - line.start..bytes.end - line.start, kind))
            })
        })
    }

    /// Whether `pane` has a match to step to.
    fn has_hits(&self, pane: usize) -> bool {
        self.pane(pane).is_some_and(|p| !p.matches.is_empty())
    }
}

/// Pane `pane`'s controls in its heading, for the pane titled `title`: previous, the count,
/// next. `None` before a search lands. The reason of a search that did not run is in `danger`.
pub(crate) fn controls<P, N>(
    found: &Found,
    pane: usize,
    title: &str,
    danger: Hsla,
    previous: P,
    next: N,
    cx: &App,
) -> Option<impl IntoElement + use<P, N>>
where
    P: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    N: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let count = SharedString::from(found.count(pane)?);
    let stepping = found.has_hits(pane);
    let failed = found.failed.is_some();
    let role = if failed { Role::Alert } else { Role::Status };
    Some(
        h_flex()
            .flex_none()
            .ml_auto()
            .child(step_button(
                input_match_previous_id(pane),
                IconName::ChevronUp,
                strings::previous_match(title),
                stepping,
                previous,
                cx,
            ))
            .child(
                div()
                    .id(input_match_count_id(pane))
                    .test_support()
                    .role(role)
                    .aria_label(count.clone())
                    .px_1()
                    .min_w_0()
                    .truncate()
                    .when(failed, |text| {
                        text.text_color(danger).tooltip(crate::tooltip::build(count.clone()))
                    })
                    .font_weight(gpui_kit::FontWeight::NORMAL)
                    .child(count),
            )
            .child(step_button(
                input_match_next_id(pane),
                IconName::ChevronDown,
                strings::next_match(title),
                stepping,
                next,
                cx,
            )),
    )
}

/// An icon button in the heading of a pane, named and tooltipped `label`, enabled while
/// `enabled`.
fn step_button(
    id: ElementId,
    icon: IconName,
    label: String,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let button = Button::new(id.clone())
        .ghost()
        .with_size(scale::pixels(HEADING_BUTTON, cx))
        .icon(icon)
        .disabled(!enabled)
        .accessibility_label(label.clone())
        .on_click(on_click);
    crate::tooltip::wrap(id, button, crate::tooltip::build(label))
}

#[cfg(test)]
mod tests {
    use merge_core::testing::text;

    use super::*;

    const SOURCES: [Source; 2] = [LEFT, RIGHT];
    const LEFT: Source = Source::Side(0);
    const RIGHT: Source = Source::Side(1);

    /// Left's `b`s start at bytes 0 and 3, right's at 2 and 3.
    fn matches(sources: &[Source]) -> Vec<Matches> {
        let (left, right) = (text("b\nxb\n"), text("xxbb\n"));
        let texts =
            sources.iter().map(|&source| (source, if source == LEFT { &left } else { &right }));
        search::matches(texts, "b", Case::Sensitive, &Stop::default())
            .expect("a short query builds")
            .expect("not stopped")
    }

    fn landed(from: usize) -> Found {
        let mut found = Found::default();
        let (search, _) = found.begin();
        assert!(found.land(search, matches(&SOURCES), &[], |_| from));
        found
    }

    /// Pane `pane`'s current match, in bytes of its input.
    fn at(found: &Found, pane: usize) -> Option<Range<usize>> {
        found.current(pane).and_then(|(matches, index)| matches.bytes(index))
    }

    fn query(text: &str) -> (String, Case) {
        (text.to_owned(), Case::Insensitive)
    }

    #[test]
    fn a_new_query_searches_and_the_same_one_does_not() {
        let mut found = Found::default();
        assert_eq!(found.follow(None), Follow::Unchanged, "no search, none wanted");
        assert_eq!(found.follow(Some(query("a"))), Follow::Search);
        assert_eq!(found.query(), Some(&query("a")));
        assert_eq!(found.follow(Some(query("a"))), Follow::Unchanged);
        assert_eq!(found.follow(Some(("a".to_owned(), Case::Sensitive))), Follow::Search);
        assert_eq!(found.follow(Some(query("ab"))), Follow::Search);
    }

    #[test]
    fn closing_the_search_drops_the_matches_and_any_search_running() {
        let mut found = landed(0);
        assert_eq!(found.follow(Some(query("a"))), Follow::Search);
        let (running, _) = found.begin();
        assert_eq!(found.follow(None), Follow::Cleared);
        assert_eq!((found.query(), found.count(0)), (None, None));
        assert!(!found.land(running, matches(&SOURCES), &[], |_| 0), "dropped");
    }

    #[test]
    fn each_pane_takes_its_own_matches_and_its_first_from_the_byte() {
        let found = landed(1);
        assert_eq!(at(&found, 0), Some(3..4));
        assert_eq!(found.count(0).as_deref(), Some("2 of 2"));
        assert_eq!(at(&found, 1), Some(2..3));
        assert_eq!(found.count(1).as_deref(), Some("1 of 2"));
    }

    #[test]
    fn a_pane_without_matches_says_so() {
        let mut found = Found::default();
        let (search, _) = found.begin();
        let (left, right) = (text("b\n"), text("x\n"));
        let none = search::matches(
            [(LEFT, &left), (RIGHT, &right)],
            "b",
            Case::Sensitive,
            &Stop::default(),
        )
        .expect("a short query builds")
        .expect("not stopped");
        found.land(search, none, &[], |_| 0);
        assert_eq!(found.count(1).as_deref(), Some("No matches"));
        assert!(!found.step(1, Step::Next));
        assert_eq!(at(&found, 1), None);
        assert_eq!(found.count(2), None, "no third pane");
    }

    #[test]
    fn nothing_counts_before_a_search_lands() {
        let found = Found::default();
        assert_eq!(found.count(0), None);
        assert_eq!(at(&found, 0), None);
    }

    #[test]
    fn an_older_search_is_dropped() {
        let mut found = Found::default();
        let (older, _) = found.begin();
        let (newer, _) = found.begin();
        assert!(!found.land(older, matches(&SOURCES), &[], |_| 0));
        assert_eq!(found.count(0), None);
        assert!(found.land(newer, matches(&SOURCES), &[], |_| 0));
        assert_eq!(found.count(0).as_deref(), Some("1 of 2"));
    }

    #[test]
    fn a_new_search_stops_the_one_running() {
        let mut found = Found::default();
        let (_, older) = found.begin();
        let (_, newer) = found.begin();
        assert!(older.stopped());
        assert!(!newer.stopped());
    }

    #[test]
    fn closing_the_search_stops_the_one_running() {
        let mut found = Found::default();
        found.follow(Some(query("a")));
        let (_, running) = found.begin();
        assert_eq!(found.follow(None), Follow::Cleared);
        assert!(running.stopped());
    }

    #[test]
    fn a_search_running_when_cleared_is_dropped() {
        let mut found = Found::default();
        let (search, _) = found.begin();
        found.clear();
        assert!(!found.land(search, matches(&SOURCES), &[], |_| 0));
        assert_eq!(found.count(0), None);
    }

    #[test]
    fn steps_move_one_pane_and_wrap() {
        let mut found = landed(0);
        assert!(found.step(0, Step::Next));
        assert_eq!(at(&found, 0), Some(3..4));
        assert_eq!(at(&found, 1), Some(2..3), "right stays");
        assert!(found.step(0, Step::Next));
        assert_eq!(at(&found, 0), Some(0..1));
        assert!(found.step(0, Step::Previous));
        assert_eq!(at(&found, 0), Some(3..4));
    }

    #[test]
    fn each_panes_current_match_stays_when_found_again() {
        let mut found = landed(1);
        let keep = found.starts();
        let (search, _) = found.begin();
        // The panes are now right then left, and each starts its search from byte 0. Right
        // also matches at left's kept byte 3, which is no match of its own to keep.
        found.land(search, matches(&[RIGHT, LEFT]), &keep, |_| 0);
        assert_eq!(at(&found, 0), Some(2..3));
        assert_eq!(at(&found, 1), Some(3..4));
        assert_eq!(found.count(1).as_deref(), Some("2 of 2"));
    }

    #[test]
    fn a_line_marks_only_its_panes_current_match() {
        let mut found = landed(0);
        let line = |found: &Found, pane, bytes| {
            found.in_line(pane, bytes, &(0..usize::MAX / 2)).collect::<Vec<_>>()
        };
        assert_eq!(line(&found, 0, 0..2), [(0..1, Matched::Current)]);
        assert_eq!(line(&found, 0, 2..5), [(1..2, Matched::Other)]);
        assert_eq!(line(&found, 1, 0..5), [(2..3, Matched::Current), (3..4, Matched::Other)]);
        found.step(0, Step::Next);
        assert_eq!(line(&found, 0, 0..2), [(0..1, Matched::Other)]);
        assert_eq!(line(&found, 0, 2..5), [(1..2, Matched::Current)]);
        assert_eq!(line(&found, 2, 0..5), [], "no third pane");
    }

    #[test]
    fn a_search_that_does_not_run_says_why_until_the_next_one() {
        let mut found = landed(0);
        let (older, _) = found.begin();
        let (search, _) = found.begin();
        found.fail(older, "too late".into());
        assert_eq!(found.count(0).as_deref(), Some("1 of 2"));
        found.fail(search, "Cannot search: too large".into());
        assert_eq!(found.count(0).as_deref(), Some("Cannot search: too large"));
        assert!(!found.step(0, Step::Next));
        let (next, _) = found.begin();
        assert!(found.land(next, matches(&SOURCES), &[], |_| 0));
        assert_eq!(found.count(0).as_deref(), Some("1 of 2"));
    }
}
