//! The converge window (spec §7.5.7): each divergent jj change, with the solution that
//! replaces its copies, over the files that differ between the selected copy and the solution.
//! The user chooses each value that jj does not find: the parents, the description and the
//! author. A dry run gives the files. Done writes the solutions of all the changes.
//! Closing the window ends the run: 0 when no divergent change is listed, else 1.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::scale::{self, at_base};
use camino::Utf8PathBuf;
use gpui_kit::Rems;
use gpui_kit::assets::IconName;
use gpui_kit::base::input::CharMarker;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, ClickEvent, Context, Div, ElementId, Entity,
    FocusHandle, Focusable as _, InteractiveElement as _, IntoElement, KeyBinding, KeyContext,
    ParentElement as _, Pixels, PromptLevel, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    actions, div, px, relative,
};
use merge_core::diff::DiffOptions;
use merge_core::document::MergeOptions;
use merge_session::invocation::{ConvergeChoices, ConvergeReview};
use merge_session::jj_native::{
    ChangeChoices, ConvergeAllRequest, ConvergeAuthor, ConvergeMode, ConvergeValue, ConvergedAll,
    ConvergedChange, DescriptionChoice, Divergences, DivergentChange, DivergentCopy, JjError,
    MergedFile, described,
};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;
use merge_session::{converge_json, converge_report};
use vcs::{CommitId, IdKind, VcsError};

use crate::closing::problem_of;
use crate::decorations::Fit;
use crate::menu_button::{Item as MenuItem, RightClickMenu, Run};
use crate::notice::{self, Notice};
use crate::pick_list::{self, Activate, Framed, Part, State};
use crate::route_host::{Closing, ask_close, write_button};
use crate::strings::Conflicts;
use crate::tool_window::{self, Note};
use crate::version_files::{self, FilesHost, Fix, Opens, VersionFiles};
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, Finish, button, ignore_closed_view, strings, tooltip};

actions!(
    triad_converge_window,
    [TakeParents, TakeDescription, TakeAuthor, FocusNext, FocusPrevious]
);

/// The key context of the window's lists and its description field.
const CONTEXT: &str = "TriadConvergeWindow";
/// The description field in [`CONTEXT`], whose own keys take Tab.
const FIELD_CONTEXT: &str = "TriadConvergeWindow > Input";
/// The key context of the copies, beside a list's own, while the field has no focus.
const COPIES_CONTEXT: &str = "TriadConvergeCopies";

/// The element ids tests look up.
pub const REFRESH_ID: &str = "converge-refresh";
pub const WRITE_ID: &str = "converge-write";
pub const NOTE_ID: &str = "converge-note";
pub const EMPTY_ID: &str = "converge-empty";
pub const SUMMARY_ID: &str = "converge-summary";
/// The description of the solution.
pub const FIELD_ID: &str = "converge-description";
/// What the write does, counted from the preview.
pub const FOOTER_ID: &str = "converge-footer";
pub const FILES_ID: &str = "converge-files";
pub const FILES_SUMMARY_ID: &str = "converge-files-summary";
pub const FILES_NOTE_ID: &str = "converge-files-note";
pub const LIST_ID: &str = "converge-list";

/// The files under the changes.
const FILES: version_files::Ids = version_files::Ids {
    list: FILES_ID,
    summary: FILES_SUMMARY_ID,
    note: FILES_NOTE_ID,
    file: file_id,
};

/// The id of change `change`, counted from 0: a heading while it is selected, else a row.
#[must_use]
pub fn change_id(change: usize) -> ElementId {
    ElementId::Name(format!("converge-change-{change}").into())
}

/// The id of the row of copy `copy` of the selected change, counted from 0.
#[must_use]
pub fn copy_id(copy: usize) -> ElementId {
    ElementId::Name(format!("converge-copy-{copy}").into())
}

/// The id of the row of the selected change's copy `outside` the revset, counted from 0.
#[must_use]
pub fn outside_id(outside: usize) -> ElementId {
    ElementId::Name(format!("converge-outside-{outside}").into())
}

/// The id of the button that takes `value` from copy `copy`, counted from 0.
#[must_use]
pub fn take_id(copy: usize, value: ConvergeValue) -> ElementId {
    let value = converge_report::value_name(value);
    ElementId::Name(format!("converge-take-{copy}-{value}").into())
}

/// The id of the row that shows `value` of the solution.
#[must_use]
pub fn value_id(value: ConvergeValue) -> ElementId {
    let value = converge_report::value_name(value);
    ElementId::Name(format!("converge-value-{value}").into())
}

/// The id of the reason that a proposal gives for the choice of `value`.
#[must_use]
pub fn reason_id(value: ConvergeValue) -> ElementId {
    let value = converge_report::value_name(value);
    ElementId::Name(format!("converge-reason-{value}").into())
}

/// The id of the row of file `file`, counted from 0 in the listed order.
#[must_use]
pub fn file_id(file: usize) -> ElementId {
    ElementId::Name(format!("converge-file-{file}").into())
}

/// The window's size, as the evolog window's (`docs/STYLE.md` § Window sizes).
const WINDOW_WIDTH: Rems = at_base(520.);
const WINDOW_HEIGHT: Rems = at_base(720.);
/// The space round the description field, and under the form.
const FORM_INSET: Rems = at_base(8.);
/// The space between the open change and the change on each side of it.
const FRAME_GAP: Rems = at_base(4.);
/// The space over and under the row of a value.
const VALUE_GAP: Rems = at_base(2.);
/// The space under the reason of a proposal.
const REASON_GAP: Rems = at_base(4.);
/// The column of the names of the values, with the space after them.
const VALUE_COLUMN: Rems = at_base(80.);
/// The most of the window's lists that the changes take. The files have the rest.
const CHANGES_SHARE: f32 = 0.65;
/// The lines of text that the description field shows before it scrolls. The copies under it
/// stay in view.
const FIELD_ROWS: usize = 6;
/// The room over and under that text, which makes a field of one line as tall as an input: 24 px
/// at the default base size.
const FIELD_ROOM: Rems = at_base(4.);
/// The part of that room that `gpui-component` takes at each base size: a border of 1 px and a
/// padding of 2 px.
const FIELD_FRAME: Pixels = px(3.);
/// The rows of the selected change before its first copy: its form and the heading of its
/// copies.
const ROWS_BEFORE_COPIES: usize = 2;
/// The order of the values in the form, which ends with the description over its field.
const FORM: [ConvergeValue; 3] =
    [ConvergeValue::Parents, ConvergeValue::Author, ConvergeValue::Description];

/// Bind the keys of the copies, and Tab between the lists and the description field.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("p", TakeParents, Some(COPIES_CONTEXT)),
        KeyBinding::new("d", TakeDescription, Some(COPIES_CONTEXT)),
        KeyBinding::new("a", TakeAuthor, Some(COPIES_CONTEXT)),
    ]);
    cx.bind_keys([CONTEXT, FIELD_CONTEXT].into_iter().flat_map(|context| {
        [
            KeyBinding::new("tab", FocusNext, Some(context)),
            KeyBinding::new("shift-tab", FocusPrevious, Some(context)),
        ]
    }));
}

/// What the converge window opens with.
pub struct ConvergeStart {
    pub cwd: PathBuf,
    /// The search space, joined; empty for jj's `revsets.converge`.
    pub revsets: Vec<String>,
    /// The merge options of each merge window that resolves a conflict.
    pub options: MergeOptions,
    /// The changes listed before the window opened, shown first; none to list them.
    pub listed: Option<Divergences>,
    /// The proposal of `--review` for the one change of `listed`, each copy by its full commit
    /// ID.
    pub review: Option<ConvergeReview>,
    /// The comparison options each diff window takes.
    pub diff: DiffOptions,
    pub settings: WindowSettings,
    pub discovery: Discovery,
    /// The diff windows watch their files on disk; tests turn it off.
    pub watch: bool,
}

/// What the user chose for one change, where it is not what the window showed at first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Choices {
    /// The copy that gives the parents.
    parents: Option<CommitId>,
    /// The copy that gives the author.
    author: Option<CommitId>,
    /// The text of the description field.
    text: Option<SharedString>,
}

/// The description field of the change `change_id`.
struct Field {
    change_id: String,
    /// The text that the field started from.
    initial: String,
    /// The text of [`ConvergeWindow::proposed`] for the change. A Refresh can change it.
    proposed: Option<SharedString>,
    state: Entity<TextareaState>,
    _changes: Subscription,
}

/// The dry run of all the changes.
enum Preview {
    Running,
    Ready(Box<ConvergedAll>),
    Failed(SharedString),
}

/// What runs off the UI thread and holds a close back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    List,
    Write,
}

/// A row that the selection stops at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    /// A copy of the selected change.
    Copy(usize),
    /// Another change.
    Change(usize),
}

pub struct ConvergeWindow {
    start: ConvergeStart,
    report: Box<dyn Fn(&str)>,
    close: tool_window::Close,
    fit: Fit,
    /// The divergent changes; none before the first list lands.
    listed: Option<Divergences>,
    job: Option<Job>,
    /// The last write left a conflict.
    conflicted: bool,
    /// The repository is no longer as listed, so a write must wait for Refresh.
    moved: bool,
    /// The question before a close is open.
    asking: bool,
    notice: Notice,
    /// The selected change, and the copy of it that the files compare.
    change: usize,
    copy: usize,
    /// The place in [`Self::items`].
    selection: pick_list::Selection,
    copies_focus: FocusHandle,
    /// The choices for each change, by its full change ID.
    choices: HashMap<String, Choices>,
    /// The choices that the window opened with, by full change ID. They are not the user's, so
    /// a close with them asks nothing.
    proposed: HashMap<String, Choices>,
    /// The changes whose description the user chose, by full change ID, each with the first
    /// text that the choice replaced. A copy can get the same text later, so a comparison of
    /// the texts does not show whose text it is.
    described: HashMap<String, Option<SharedString>>,
    /// The full ID of the change of the proposal, the only one that a review lists.
    reviewed: Option<String>,
    /// The reason for the choice of each value, escaped. Empty after the first list.
    reasons: Vec<(ConvergeValue, SharedString)>,
    /// The files of each change that the user fixed, by its full change ID, in the order of
    /// the saves. Done writes them.
    fixes: HashMap<String, Arc<Vec<Fix>>>,
    /// The conflicts that cannot open here, such as those of binary files, by full change ID
    /// and path. They do not stop Done.
    refused: HashSet<(String, Utf8PathBuf)>,
    field: Option<Field>,
    preview: Option<Preview>,
    /// Counts the dry runs, so that the result of an earlier one is dropped.
    run: usize,
    files: VersionFiles,
}

/// Open the converge window on `start` and list the changes. `report` prints what a write did,
/// and `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(
    start: ConvergeStart,
    report: impl Fn(&str) + 'static,
    finish: Finish,
    cx: &mut App,
) -> Opening<ConvergeWindow> {
    let opening = tool_window::open(
        tool_window::Look {
            theme: start.settings.theme,
            colours: start.settings.colours,
            text: start.settings.typography.size,
            size: gpui_kit::size(WINDOW_WIDTH.into(), WINDOW_HEIGHT.into()),
            title: Some(strings::converge_title()),
        },
        ConvergeWindow::close_requested,
        &finish.clone(),
        cx,
        move |focus, cx| ConvergeWindow {
            start,
            report: Box::new(report),
            notice: Notice::new(finish.clone(), focus.clone(), cx),
            close: tool_window::Close::new(finish),
            fit: Fit::default(),
            listed: None,
            job: None,
            conflicted: false,
            moved: false,
            asking: false,
            change: 0,
            copy: 0,
            selection: pick_list::Selection::new(focus.clone()),
            copies_focus: focus,
            choices: HashMap::new(),
            proposed: HashMap::new(),
            described: HashMap::new(),
            reviewed: None,
            reasons: Vec::new(),
            fixes: HashMap::new(),
            refused: HashSet::new(),
            field: None,
            preview: None,
            run: 0,
            files: VersionFiles::new(FILES, cx),
        },
    );
    crate::window::then_update(opening, cx, move |view, cx| {
        view.update(cx, |this, cx| match this.start.listed.take() {
            Some(listed) => {
                this.propose(&listed);
                this.listed(Ok(listed), cx);
            }
            None => this.refresh(cx),
        });
    })
}

/// `description` as the field shows it: without the line ends after the text.
fn field_text(description: &str) -> &str {
    description.trim_end_matches('\n')
}

/// The text that the field of `change` starts from: what jj finds, else none.
fn initial_text(change: &DivergentChange) -> &str {
    field_text(change.found.description.as_deref().unwrap_or_default())
}

/// The choices for a change that is listed again.
struct Carried {
    choices: Choices,
    /// A choice has no copy now.
    reverted: bool,
}

impl Choices {
    /// The choices of `proposed` for `change`. A value that jj finds is no choice.
    fn proposed(proposed: &ConvergeChoices, change: &DivergentChange) -> Self {
        let copy = |id: &Option<String>| {
            let id = id.as_deref()?;
            change.copies.iter().find(|copy| copy.id.as_str() == id)
        };
        let found = &change.found;
        let text = proposed
            .message
            .as_deref()
            .or_else(|| copy(&proposed.description_of).map(|copy| copy.description.as_str()))
            .map(field_text)
            .filter(|&text| found.description.as_deref().map(field_text) != Some(text));
        let parents = copy(&proposed.parents_of)
            .filter(|copy| !found.parents.as_ref().is_some_and(|ids| has_parents(copy, ids)));
        let author =
            copy(&proposed.author_of).filter(|copy| found.author.as_ref() != Some(&copy.author));
        Self {
            parents: parents.map(|copy| copy.id.clone()),
            author: author.map(|copy| copy.id.clone()),
            text: text.map(|text| SharedString::from(text.to_owned())),
        }
    }

    /// The values of the newest copy of `change` for those that jj does not find.
    fn newest(change: &DivergentChange) -> Self {
        // The first of the copies of one second, as `/0` is the first that jj lists.
        let newest = |allowed: fn(&DivergentCopy) -> bool| {
            let copies = change.copies.iter().filter(|copy| allowed(copy)).rev();
            copies.max_by_key(|copy| copy.time.seconds)
        };
        let found = &change.found;
        let open = |found: bool| newest(|_| true).filter(|_| !found);
        Self {
            parents: newest(|copy| copy.parents_allowed)
                .filter(|_| found.parents.is_none())
                .map(|copy| copy.id.clone()),
            author: open(found.author.is_some()).map(|copy| copy.id.clone()),
            text: open(found.description.is_some())
                .map(|copy| SharedString::from(field_text(&copy.description).to_owned())),
        }
    }

    /// These choices, made on `was`, for `now`. A rewrite, such as a snapshot of `@`, gives a
    /// copy another commit ID, so a choice goes to a copy that has the chosen value.
    fn carried(self, was: Option<&DivergentChange>, now: &DivergentChange) -> Carried {
        let held = |chosen: &CommitId, same: fn(&DivergentCopy, &DivergentCopy) -> bool| {
            if now.copies.iter().any(|copy| copy.id == *chosen) {
                return Some(chosen.clone());
            }
            let was = was?.copies.iter().find(|copy| copy.id == *chosen)?;
            now.copies.iter().find(|copy| same(was, copy)).map(|copy| copy.id.clone())
        };
        let parents = self.parents.as_ref().and_then(|chosen| held(chosen, same_parents));
        let author =
            self.author.as_ref().and_then(|chosen| held(chosen, |a, b| a.author == b.author));
        let reverted = (self.parents.is_some() && parents.is_none())
            || (self.author.is_some() && author.is_none());
        Carried { choices: Choices { parents, author, text: self.text }, reverted }
    }
}

fn change_of<'a>(listed: &'a Divergences, change_id: &str) -> Option<&'a DivergentChange> {
    listed.changes.iter().find(|change| change.change_id == change_id)
}

/// Whether `now` has the copies of `was`, over the same divergent changes.
fn same_place(was: &DivergentChange, now: &DivergentChange) -> bool {
    let copies = |change: &DivergentChange| {
        change.copies.iter().map(|copy| copy.id.clone()).collect::<Vec<_>>()
    };
    let over = |change: &DivergentChange| change.over.iter().cloned().collect::<HashSet<_>>();
    copies(was) == copies(now) && over(was) == over(now)
}

/// The IDs of the changes of `changes` that `id` is over, directly or through another one.
fn below<'a>(changes: &'a [DivergentChange], id: &str) -> HashSet<&'a str> {
    let over = |id: &str| {
        let change = changes.iter().find(|change| change.change_id == id);
        change.into_iter().flat_map(|change| &change.over).map(String::as_str)
    };
    let mut found = HashSet::new();
    let mut left: Vec<&str> = over(id).collect();
    while let Some(next) = left.pop() {
        if found.insert(next) {
            left.extend(over(next));
        }
    }
    found
}

/// Whether `now` can give the parents that `was` has.
fn same_parents(was: &DivergentCopy, now: &DivergentCopy) -> bool {
    let same = |(a, b): (&vcs::ChangeInfo, &vcs::ChangeInfo)| a.full.commit == b.full.commit;
    now.parents_allowed
        && was.parents.len() == now.parents.len()
        && was.parents.iter().zip(&now.parents).all(same)
}

/// Whether `copy` has the parents `ids`.
fn has_parents(copy: &DivergentCopy, ids: &[CommitId]) -> bool {
    copy.parents.iter().map(|p| p.full.commit.as_str()).eq(ids.iter().map(CommitId::as_str))
}

/// Whether two authors are one person. Their times can be different: jj then takes one itself.
fn same_person(a: &ConvergeAuthor, b: &ConvergeAuthor) -> bool {
    (&a.name, &a.email) == (&b.name, &b.email)
}

/// Whether two of the copies have a different `value`.
fn differs(change: &DivergentChange, value: ConvergeValue) -> bool {
    change.copies.windows(2).any(|pair| {
        let [a, b] = pair else { return false };
        match value {
            ConvergeValue::Parents => !a
                .parents
                .iter()
                .map(|p| &p.full.commit)
                .eq(b.parents.iter().map(|p| &p.full.commit)),
            ConvergeValue::Description => a.description != b.description,
            ConvergeValue::Author => !same_person(&a.author, &b.author),
        }
    })
}

/// One change to converge, with what the user chose for it.
struct Plan {
    change: String,
    parents: Option<CommitId>,
    description: Described,
    author: Option<CommitId>,
    fixes: Arc<Vec<Fix>>,
}

/// The description of a [`Plan`].
enum Described {
    /// That of a copy.
    Of(Option<CommitId>),
    Text(String),
}

/// Converge `plans` in one operation, in the jj repository holding `cwd`.
fn converge_plans(
    cwd: &Path,
    revsets: &[String],
    plans: &[Plan],
    mode: ConvergeMode<'_>,
    discovery: &Discovery,
) -> Result<Option<ConvergedAll>, ResolveError> {
    let files: Vec<_> = plans.iter().map(|plan| merged_files(&plan.fixes)).collect();
    let changes: Vec<_> = plans
        .iter()
        .zip(&files)
        .map(|(plan, files)| ChangeChoices {
            change: &plan.change,
            parents_of: plan.parents.as_ref().map(CommitId::as_str),
            description: match &plan.description {
                Described::Of(copy) => {
                    copy.as_ref().map(|copy| DescriptionChoice::Of(copy.as_str()))
                }
                Described::Text(text) => Some(DescriptionChoice::Text(text)),
            },
            author_of: plan.author.as_ref().map(CommitId::as_str),
            files,
        })
        .collect();
    let request = ConvergeAllRequest { revsets, changes: &changes, mode };
    merge_session::jj_native::converge_all(cwd, &request, discovery)
}

/// Whether `error` refuses a copy that another operation rewrote after the list.
fn names_hidden_copy(error: &ResolveError) -> bool {
    let ResolveError::Vcs(VcsError::Backend { source, .. }) = error else { return false };
    matches!(source.downcast_ref(), Some(JjError::HiddenSource(_)))
}

/// `fixes` as a converge takes them.
fn merged_files(fixes: &[Fix]) -> Vec<MergedFile<'_>> {
    fixes
        .iter()
        .map(|Fix { path, content, marker_length }| MergedFile {
            path,
            content,
            marker_length: *marker_length,
        })
        .collect()
}

impl ConvergeWindow {
    /// The divergent changes listed.
    #[must_use]
    pub fn changes(&self) -> &[DivergentChange] {
        self.listed.as_ref().map_or(&[], |listed| listed.changes.as_slice())
    }

    /// The text of the description field.
    #[must_use]
    pub fn description(&self, cx: &App) -> SharedString {
        self.field.as_ref().map_or_else(SharedString::default, |field| field.state.read(cx).value())
    }

    /// How the description field marks unusual characters; none without a field.
    #[must_use]
    pub fn description_marker(&self, cx: &App) -> Option<CharMarker> {
        self.field.as_ref().and_then(|field| field.state.read(cx).char_marker())
    }

    /// The window open on a file, if any.
    #[must_use]
    pub fn file_window(&self) -> Option<AnyWindowHandle> {
        self.files.open()
    }

    fn selected(&self) -> Option<&DivergentChange> {
        self.changes().get(self.change)
    }

    fn chosen(&self, change: &DivergentChange) -> Option<&Choices> {
        self.choices.get(&change.change_id)
    }

    /// The copy of `change` whose value `choice` takes.
    fn chosen_copy<'a>(
        &self,
        change: &'a DivergentChange,
        choice: fn(&Choices) -> Option<&CommitId>,
    ) -> Option<&'a DivergentCopy> {
        let id = self.chosen(change).and_then(choice)?;
        change.copies.iter().find(|copy| copy.id == *id)
    }

    fn parents_copy<'a>(&self, change: &'a DivergentChange) -> Option<&'a DivergentCopy> {
        self.chosen_copy(change, |choices| choices.parents.as_ref())
    }

    /// The author of the solution; none while it needs a choice.
    fn author<'a>(&self, change: &'a DivergentChange) -> Option<&'a ConvergeAuthor> {
        self.chosen_copy(change, |choices| choices.author.as_ref())
            .map(|copy| &copy.author)
            .or(change.found.author.as_ref())
    }

    /// The description of the solution, as the field shows it.
    fn text<'a>(&'a self, change: &'a DivergentChange) -> &'a str {
        self.chosen(change)
            .and_then(|choices| choices.text.as_ref())
            .map_or_else(|| initial_text(change), SharedString::as_ref)
    }

    /// Whether `value` of `change` needs a choice.
    fn open_value(&self, change: &DivergentChange, value: ConvergeValue) -> bool {
        match value {
            ConvergeValue::Parents => {
                change.found.parents.is_none() && self.parents_copy(change).is_none()
            }
            ConvergeValue::Description => {
                change.found.description.is_none()
                    && self.chosen(change).is_none_or(|choices| choices.text.is_none())
            }
            ConvergeValue::Author => self.author(change).is_none(),
        }
    }

    /// Whether the solution has the `value` of `copy`.
    fn takes(&self, change: &DivergentChange, copy: &DivergentCopy, value: ConvergeValue) -> bool {
        match value {
            ConvergeValue::Parents => match self.parents_copy(change) {
                Some(chosen) => chosen
                    .parents
                    .iter()
                    .map(|p| &p.full.commit)
                    .eq(copy.parents.iter().map(|p| &p.full.commit)),
                None => change.found.parents.as_ref().is_some_and(|ids| has_parents(copy, ids)),
            },
            ConvergeValue::Description => {
                !self.open_value(change, value)
                    && field_text(&copy.description) == self.text(change)
            }
            ConvergeValue::Author => {
                self.author(change).is_some_and(|author| same_person(author, &copy.author))
            }
        }
    }

    /// The values of `change` that need a choice.
    fn needs(&self, change: &DivergentChange) -> Vec<ConvergeValue> {
        ConvergeValue::ALL.into_iter().filter(|&value| self.open_value(change, value)).collect()
    }

    /// Whether the user made a choice for any change that is not written.
    fn has_choices(&self) -> bool {
        self.choices.keys().chain(self.fixes.keys()).any(|change_id| self.changed(change_id))
    }

    /// Whether the user fixed a file of the change `change_id`, or changed the choices for it
    /// from those that the window opened with: the proposal, else none.
    fn changed(&self, change_id: &str) -> bool {
        self.fixes.contains_key(change_id)
            || self.choices.get(change_id).is_some_and(|choices| {
                match self.proposed.get(change_id) {
                    Some(proposed) => choices != proposed,
                    None => *choices != Choices::default(),
                }
            })
    }

    /// Take the choices and the reasons of the proposal for the one change of `listed`.
    fn propose(&mut self, listed: &Divergences) {
        let (Some(review), [change]) = (&mut self.start.review, listed.changes.as_slice()) else {
            return;
        };
        let choices = Choices::proposed(&review.choices, change);
        self.reasons = std::mem::take(&mut review.notes)
            .into_iter()
            .map(|(value, text)| (value, merge_core::unusual::escaped_owned(text).into()))
            .collect();
        self.reviewed = Some(change.change_id.clone());
        self.proposed.insert(change.change_id.clone(), choices.clone());
        self.choices.insert(change.change_id.clone(), choices);
    }

    /// The rows that the selection stops at, in list order.
    fn items(&self) -> impl Iterator<Item = Item> + '_ {
        let copies = self.selected().map_or(0, |change| change.copies.len());
        (0..self.changes().len()).flat_map(move |change| {
            let (copies, other) = if change == self.change { (copies, 0) } else { (0, 1) };
            (0..copies).map(Item::Copy).chain((0..other).map(move |_| Item::Change(change)))
        })
    }

    fn item(&self) -> Option<Item> {
        self.selection.selected().and_then(|ix| self.items().nth(ix))
    }

    /// The place of the row of `item` among the rows of the list.
    fn row_of(&self, item: Item) -> usize {
        let selected =
            self.selected().map_or(0, |c| ROWS_BEFORE_COPIES + c.copies.len() + c.outside.len());
        match item {
            Item::Copy(copy) => self.change + ROWS_BEFORE_COPIES + copy,
            Item::Change(change) if change < self.change => change,
            Item::Change(change) => change - 1 + selected,
        }
    }

    /// Whether a file that the user can edit is open, which brings its window forward, or
    /// loads. A save there is of the merge as it is now, so the merge must not change.
    fn holds_merge(&self, cx: &mut App) -> bool {
        self.files.loading() || tool_window::raise(self.files.editing(), cx)
    }

    /// List the changes again, off the UI thread. The choices stay.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.job.is_some() || self.holds_merge(cx) {
            return;
        }
        self.job = Some(Job::List);
        let ConvergeStart { cwd, revsets, discovery, .. } = &self.start;
        let (cwd, revsets, discovery) = (cwd.clone(), revsets.clone(), discovery.clone());
        let Some(listed) = self.close.finish().read_repository(cx, move || {
            merge_session::jj_native::divergences(&cwd, &revsets, &discovery)
        }) else {
            return;
        };
        tool_window::receive(listed, Self::listed, cx);
        cx.notify();
    }

    fn listed(&mut self, listed: Result<Divergences, ResolveError>, cx: &mut Context<Self>) {
        self.job = None;
        if self.end_if_closing(cx) {
            if let Err(error) = &listed {
                tracing::warn!(%error, "listing failed as the window closed; the run ends anyway");
            }
            return;
        }
        match listed {
            Ok(mut listed) => {
                if let Some(reviewed) = &self.reviewed {
                    listed.changes.retain(|change| change.change_id == *reviewed);
                }
                if self.moved {
                    self.notice.set(None);
                }
                self.moved = false;
                self.show(listed);
                self.start_preview(cx);
            }
            Err(error) => {
                self.notice.set(Note::failed(&error));
            }
        }
        cx.notify();
    }

    /// Show `listed` on the selected change and copy, where it still lists them, and drop
    /// each choice whose copy is gone.
    fn show(&mut self, listed: Divergences) {
        let change_id = self.selected().map(|change| change.change_id.clone());
        let copy = self.shown_copy().map(|copy| copy.id.clone());
        let before = self.listed.take();
        if before.is_some() {
            // The reasons are for the copies of the first list.
            self.reasons.clear();
        }
        let carry = |choices: &mut HashMap<String, Choices>| {
            let mut reverted = false;
            *choices = std::mem::take(choices)
                .into_iter()
                .filter_map(|(id, choices)| {
                    let now = change_of(&listed, &id)?;
                    let was = before.as_ref().and_then(|before| change_of(before, &id));
                    let carried = choices.carried(was, now);
                    reverted |= carried.reverted;
                    Some((id, carried.choices))
                })
                .collect();
            reverted
        };
        // The user has no news of a copy that they did not choose.
        let chosen = self.choices.keys().any(|id| self.changed(id));
        carry(&mut self.proposed);
        let reverted = carry(&mut self.choices);
        self.described.retain(|id, _| change_of(&listed, id).is_some());
        // A proposal leaves a value open for the user to choose.
        if self.start.review.is_none() {
            for change in &listed.changes {
                let newest = Choices::newest(change);
                let first = self.proposed.entry(change.change_id.clone()).or_default();
                let kept = self.choices.entry(change.change_id.clone()).or_default();
                // A text that the user did not choose follows the copies.
                if !self.described.contains_key(&change.change_id) {
                    kept.text.clone_from(&newest.text);
                }
                first.text = newest.text;
                for choices in [first, kept] {
                    choices.parents = choices.parents.take().or_else(|| newest.parents.clone());
                    choices.author = choices.author.take().or_else(|| newest.author.clone());
                }
            }
        }
        if chosen && reverted {
            self.notice.set(Note::warning(strings::converge_choice_gone()));
        }
        // A fix is of the merge of the copies it was made on, and of those below them.
        let same: HashSet<&str> = listed
            .changes
            .iter()
            .filter(|now| {
                let was = before.as_ref().and_then(|before| change_of(before, &now.change_id));
                was.is_some_and(|was| same_place(was, now))
            })
            .map(|now| now.change_id.as_str())
            .collect();
        let kept: HashSet<&str> = same
            .iter()
            .copied()
            .filter(|id| below(&listed.changes, id).iter().all(|id| same.contains(id)))
            .collect();
        let fixed = self.fixes.len();
        self.fixes.retain(|id, _| kept.contains(id.as_str()));
        self.refused.retain(|(id, _)| kept.contains(id.as_str()));
        if self.fixes.len() < fixed {
            self.notice.set(Note::warning(strings::converge_fixes_gone()));
        }
        self.listed = Some(listed);
        let still_listed =
            self.changes().iter().position(|change| Some(&change.change_id) == change_id.as_ref());
        // The lowest change, as a fix there takes back the fixes of those over it.
        self.change = still_listed.unwrap_or(self.changes().len().saturating_sub(1));
        self.copy = self
            .selected()
            .and_then(|change| change.copies.iter().position(|c| Some(&c.id) == copy.as_ref()))
            .unwrap_or(0);
        self.select_copy_row();
        if still_listed.is_none() {
            // Its form and all its copies, where they fit.
            self.selection.scroll().scroll_to_top_of_item(self.change);
        }
        self.files.clear();
    }

    /// Put the selection on the row of the copy that the files compare.
    fn select_copy_row(&mut self) {
        let row = self.items().position(|item| item == Item::Copy(self.copy));
        match row {
            Some(row) => {
                self.selection.select(row);
                self.selection.scroll().scroll_to_item(self.row_of(Item::Copy(self.copy)));
            }
            None => self.selection.clear(),
        }
    }

    fn shown_copy(&self) -> Option<&DivergentCopy> {
        self.selected()?.copies.get(self.copy)
    }

    /// Select change `change` on its first copy.
    fn select_change(&mut self, change: usize, cx: &mut Context<Self>) {
        self.change = change;
        self.copy = 0;
        self.select_copy_row();
        self.files.clear();
        version_files::list(self, cx);
        cx.notify();
    }

    fn select_copy(&mut self, copy: usize, cx: &mut Context<Self>) {
        if self.copy != copy {
            self.copy = copy;
            self.files.deselect();
        }
        self.select_copy_row();
        version_files::list(self, cx);
        cx.notify();
    }

    fn step(&mut self, step: pick_list::Step, cx: &mut Context<Self>) {
        let len = self.items().count();
        let at = step(self.selection.selected(), len).and_then(|ix| self.items().nth(ix));
        let row = at.map(|item| self.row_of(item));
        self.selection.step(step, len, |_| row);
        if let Some(Item::Copy(copy)) = at {
            self.select_copy(copy, cx);
        }
        cx.notify();
    }

    /// Enter: select another change, or converge them all.
    fn activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        match self.item() {
            Some(Item::Change(change)) => self.select_change(change, cx),
            Some(Item::Copy(_)) => self.converge(window, cx),
            None => {}
        }
    }

    /// Run the converge of all the changes without a write, off the UI thread. A change whose
    /// parents are open is left out. The files need no other choice, so the first copy stands
    /// in for a description or an author that is open.
    fn start_preview(&mut self, cx: &mut Context<Self>) {
        self.run += 1;
        self.preview = None;
        self.files.clear();
        let plans = self
            .changes()
            .iter()
            .filter(|change| !self.open_value(change, ConvergeValue::Parents))
            .map(|change| self.plan(change))
            .collect::<Vec<_>>();
        if plans.is_empty() {
            return;
        }
        let ConvergeStart { cwd, revsets, discovery, .. } = &self.start;
        let (cwd, revsets, discovery) = (cwd.clone(), revsets.clone(), discovery.clone());
        let run = self.run;
        self.preview = Some(Preview::Running);
        let Some(previewed) = self.close.finish().read_repository(cx, move || {
            (run, converge_plans(&cwd, &revsets, &plans, ConvergeMode::DryRun, &discovery))
        }) else {
            return;
        };
        tool_window::receive(previewed, Self::previewed, cx);
    }

    fn previewed(
        &mut self,
        (run, outcome): (usize, Result<Option<ConvergedAll>, ResolveError>),
        cx: &mut Context<Self>,
    ) {
        if self.run != run {
            return;
        }
        self.preview = None;
        match outcome {
            Ok(Some(converged)) if self.lists_copies_of(&converged) => {
                self.preview = Some(Preview::Ready(Box::new(converged)));
                version_files::list(self, cx);
            }
            // The copies are not those of the list.
            Ok(_) => self.moved = true,
            Err(error) if names_hidden_copy(&error) => self.moved = true,
            Err(error) => {
                self.preview = Some(Preview::Failed(crate::error_text::describe(&error).into()));
            }
        }
        cx.notify();
    }

    fn lists_copies_of(&self, converged: &ConvergedAll) -> bool {
        converged.changes.iter().all(|ConvergedChange { change, .. }| {
            self.changes().iter().find(|one| one.change_id == change.change_id).is_some_and(|one| {
                let listed = one.copies.iter().map(|copy| &copy.id);
                listed.eq(change.copies.iter().map(|copy| &copy.id))
            })
        })
    }

    /// `change` with the parents and the files chosen for it. Its first copy gives the
    /// description and the author, which the files do not need.
    fn plan(&self, change: &DivergentChange) -> Plan {
        let first = change.copies.first().map(|copy| copy.id.clone());
        Plan {
            change: change.change_id.clone(),
            parents: self.parents_copy(change).map(|copy| copy.id.clone()),
            description: Described::Of(first.clone()),
            author: first,
            fixes: self.fixes.get(&change.change_id).cloned().unwrap_or_default(),
        }
    }

    /// The solution of `change` in the preview.
    fn solved_of(&self, change: &DivergentChange) -> Option<&ConvergedChange> {
        self.solved_all()?.changes.iter().find(|one| one.change.change_id == change.change_id)
    }

    /// The conflicted files of the solution of `change`.
    fn conflicts_of(&self, change: &DivergentChange) -> Conflicts {
        self.solved_of(change).map_or_else(Conflicts::default, |one| Conflicts {
            own: one.own_conflicts().count(),
            inherited: one.inherited.len(),
        })
    }

    /// The conflicted files of all the solutions, each in the change where a fix belongs.
    fn conflicts_left(&self) -> usize {
        self.solved_all()
            .map_or(0, |all| all.changes.iter().map(|one| one.own_conflicts().count()).sum())
    }

    /// Whether the solution of `change` has the description that the window took from the newest
    /// copy, where the copies have different ones.
    fn drops_description(&self, change: &DivergentChange) -> bool {
        change.found.description.is_none()
            && differs(change, ConvergeValue::Description)
            && !self.described.contains_key(&change.change_id)
    }

    /// The changes over `change`, whose files merge again when its solution changes.
    fn over(&self, change: &str) -> HashSet<String> {
        let changes = self.changes();
        changes
            .iter()
            .map(|one| one.change_id.as_str())
            .filter(|id| below(changes, id).contains(change))
            .map(str::to_owned)
            .collect()
    }

    /// Drop the fixes of `changes`, whose files merge again, and what is known of their
    /// conflicts. True when there was a fix.
    fn forget_files(&mut self, changes: &HashSet<String>) -> bool {
        let fixed = self.fixes.len();
        self.fixes.retain(|id, _| !changes.contains(id));
        self.refused.retain(|(id, _)| !changes.contains(id));
        self.fixes.len() < fixed
    }

    /// The solutions of the preview, once it has landed.
    fn solved_all(&self) -> Option<&ConvergedAll> {
        match &self.preview {
            Some(Preview::Ready(converged)) => Some(converged),
            Some(Preview::Running | Preview::Failed(_)) | None => None,
        }
    }

    /// The solution of the selected change in the preview.
    fn solved(&self) -> Option<&ConvergedChange> {
        self.solved_of(self.selected()?)
    }

    /// Take `value` from copy `copy` of the selected change.
    fn take(
        &mut self,
        value: ConvergeValue,
        copy: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(change) =
            self.selected().filter(|change| !self.writing() && differs(change, value))
        else {
            return;
        };
        let Some(from) = change.copies.get(copy) else { return };
        // A copy that has the value that jj finds takes the choice back.
        let taken = |found: bool| (!found).then(|| from.id.clone());
        let id = change.change_id.clone();
        match value {
            ConvergeValue::Parents => {
                if !from.parents_allowed || self.takes(change, from, value) {
                    return;
                }
                if self.holds_merge(cx) {
                    return;
                }
                let found = change.found.parents.as_ref().is_some_and(|ids| has_parents(from, ids));
                let taken = taken(found);
                let over = self.over(&id);
                if self.fixes.keys().any(|fixed| *fixed == id || over.contains(fixed)) {
                    return self.ask_to_drop_fixes(id, taken, window, cx);
                }
                self.take_parents(id, taken, cx);
            }
            ConvergeValue::Author => {
                let found = change.found.author.as_ref();
                let taken = taken(found.is_some_and(|author| same_person(author, &from.author)));
                self.choices.entry(id).or_default().author = taken;
            }
            ConvergeValue::Description => {
                let text = SharedString::from(field_text(&from.description).to_owned());
                // The choice of an empty text, which leaves an empty field as it is.
                if text.is_empty() && change.found.description.is_none() {
                    self.choices.entry(id).or_default().text = Some(text.clone());
                }
                if let Some(field) = &self.field {
                    // The change event of the field keeps the text as a choice.
                    field.state.update(cx, |state, cx| state.replace_all(text, window, cx));
                }
            }
        }
        self.notice.set(None);
        cx.notify();
    }

    /// Take the parents of the copy `taken` for the change `id`, or those that jj finds. The
    /// files merge again, so the fixes of the last merge go, with those of the changes over it.
    fn take_parents(&mut self, id: String, taken: Option<CommitId>, cx: &mut Context<Self>) {
        let mut again = self.over(&id);
        again.insert(id.clone());
        self.forget_files(&again);
        self.choices.entry(id).or_default().parents = taken;
        self.start_preview(cx);
        cx.notify();
    }

    fn ask_to_drop_fixes(
        &mut self,
        id: String,
        taken: Option<CommitId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.asking {
            return;
        }
        self.asking = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            &strings::prompt::drop_fixes(),
            Some(&strings::prompt::drop_fixes_detail()),
            &[strings::prompt::discard(), strings::prompt::keep_editing()]
                .map(strings::prompt::button),
            cx,
        );
        cx.spawn(async move |this, cx| {
            const DISCARD: usize = 0;
            let discard = answer.await.ok() == Some(DISCARD);
            ignore_closed_view(this.update(cx, |this, cx| {
                this.asking = false;
                let selected = this.selected().is_some_and(|change| change.change_id == id);
                if discard && selected && !this.holds_merge(cx) {
                    this.take_parents(id, taken, cx);
                }
            }));
        })
        .detach();
    }

    /// Take `value` from the copy under the selection.
    fn take_selected(&mut self, value: ConvergeValue, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Item::Copy(copy)) = self.item() {
            self.take(value, copy, window, cx);
        }
    }

    /// Give the selected change its description field, which needs the window. A change of the
    /// text is a choice.
    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(change) = self.selected() else {
            if self.field_focused(window, cx) {
                self.copies_focus.focus(window, cx);
            }
            self.field = None;
            return;
        };
        let initial = initial_text(change);
        let proposed = self.proposed.get(&change.change_id).and_then(|first| first.text.as_ref());
        if self.field.as_ref().is_some_and(|field| {
            field.change_id == change.change_id
                && field.initial == initial
                && field.proposed.as_ref() == proposed
        }) {
            return;
        }
        let (change_id, initial) = (change.change_id.clone(), initial.to_owned());
        let proposed = proposed.cloned();
        let text = SharedString::from(self.text(change).to_owned());
        let prompt = change.found.description.is_none().then(strings::converge_field_prompt);
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, FIELD_ROWS)
                .char_marks(crate::window::char_mark)
                .placeholder(prompt.unwrap_or_default())
                .default_value(text)
        });
        let changes = cx.subscribe(&state, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.typed(state.read(cx).value());
            }
            cx.notify();
        });
        let had_focus = self.field_focused(window, cx);
        if had_focus {
            state.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.field = Some(Field { change_id, initial, proposed, state, _changes: changes });
    }

    /// Keep `text` of the field as the choice for its change, unless it is the first text. An
    /// empty text that a copy gave stays a choice. An edit back to the first text that the user
    /// replaced is no choice, but only while that is still the first text.
    fn typed(&mut self, text: SharedString) {
        if let Some(Field { change_id, initial, proposed, .. }) = &self.field {
            let choice = &mut self.choices.entry(change_id.clone()).or_default().text;
            if choice.as_ref() != Some(&text) {
                let chosen = text.as_ref() != initial || proposed.as_ref() == Some(&text);
                *choice = chosen.then_some(text);
            }
            if choice != proposed {
                self.described.entry(change_id.clone()).or_insert_with(|| proposed.clone());
            } else if self.described.get(change_id) == Some(proposed) {
                self.described.remove(change_id);
            }
        }
    }

    fn field_focused(&self, window: &Window, cx: &App) -> bool {
        self.field
            .as_ref()
            .is_some_and(|field| field.state.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Move the focus between the copies, the description and the files, the files only while
    /// one opens.
    fn move_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let in_field = self.field_focused(window, cx);
        let to_files =
            if forward { in_field } else { !in_field && !self.files.focus().is_focused(window) };
        if to_files && version_files::enter(self, window, cx) {
            return;
        }
        // Back from the copies, past files that do not open, is the description.
        let to_field = !in_field && (!forward || self.copies_focus.is_focused(window));
        match &self.field {
            Some(field) if to_field => {
                field.state.read(cx).focus_handle(cx).focus(window, cx);
            }
            _ => self.copies_focus.focus(window, cx),
        }
        cx.notify();
    }

    /// Why Done is off; none while it can write.
    fn blocked(&self) -> Option<SharedString> {
        self.selected()?;
        if self.moved {
            return Some(strings::converge_moved());
        }
        if let Some(ask) = self.ask() {
            return Some(ask);
        }
        match &self.preview {
            Some(Preview::Ready(_)) => None,
            Some(Preview::Failed(reason)) => Some(reason.clone()),
            Some(Preview::Running) | None => Some(strings::converge_previewing()),
        }
    }

    /// What the user must do first: choose a value, or fix the conflicts.
    fn ask(&self) -> Option<SharedString> {
        self.ask_value().or_else(|| self.ask_fix())
    }

    /// The values that the user must choose in the first change that needs a choice.
    fn ask_value(&self) -> Option<SharedString> {
        self.changes().iter().enumerate().find_map(|(ix, change)| {
            Some(self.named(ix, change, strings::converge_choose_values(&self.needs(change))?))
        })
    }

    /// The conflicts that the user must fix first. The lowest change comes first, as a fix
    /// there takes back the fixes of those over it.
    fn ask_fix(&self) -> Option<SharedString> {
        self.changes().iter().enumerate().rev().find_map(|(ix, change)| {
            let conflicts = self.to_fix(change);
            (conflicts > 0).then(|| self.named(ix, change, strings::converge_fix(conflicts)))
        })
    }

    /// `ask` about `change` at place `ix`, after its ID when it is not the selected one.
    fn named(&self, ix: usize, change: &DivergentChange, ask: SharedString) -> SharedString {
        match change.copies.first().filter(|_| ix != self.change) {
            Some(copy) => format!("{}: {ask}", copy.change.id(IdKind::Change)).into(),
            None => ask,
        }
    }

    /// The conflicted files of the solution of `change` that the user can fix here.
    fn to_fix(&self, change: &DivergentChange) -> usize {
        self.solved_of(change)
            .into_iter()
            .flat_map(ConvergedChange::own_conflicts)
            .filter(|&path| !self.refused.contains(&(change.change_id.clone(), path.clone())))
            .count()
    }

    /// The tooltip of Done: why it is off, else what it writes. None without a change.
    #[must_use]
    pub fn write_tip(&self) -> Option<SharedString> {
        self.selected()?;
        Some(self.blocked().unwrap_or_else(|| strings::converge_write_tip(self.changes().len())))
    }

    fn writing(&self) -> bool {
        self.job == Some(Job::Write)
    }

    fn can_write(&self) -> bool {
        !self.busy() && self.selected().is_some() && self.blocked().is_none()
    }

    /// The description to write: that of jj while the field shows it, else the text of the
    /// field with one line end.
    fn written_description<'a>(&'a self, change: &'a DivergentChange) -> Cow<'a, str> {
        let text = field_text(self.text(change));
        match &change.found.description {
            Some(found) if field_text(found) == text => Cow::Borrowed(found),
            _ => described(text),
        }
    }

    /// Write as the button and Enter do. Ask first when a solution keeps a conflict that
    /// cannot open here.
    fn converge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The fix in an open merge is not saved yet.
        if tool_window::raise(self.files.unfinished(cx), cx) || self.asking || !self.can_write() {
            return;
        }
        let conflicts = self.conflicts_left();
        if conflicts == 0 {
            return self.write(window, cx);
        }
        self.asking = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            &strings::converge_keep_conflicts(conflicts),
            Some(&strings::prompt::converge_conflicts_detail()),
            &[strings::converge_write(), strings::prompt::keep_editing()]
                .map(strings::prompt::button),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            const CONVERGE: usize = 0;
            let agreed = answer.await.ok() == Some(CONVERGE);
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.asking = false;
                if agreed {
                    this.write(window, cx);
                }
            }));
        })
        .detach();
    }

    /// Write the solution of each change in one operation, off the UI thread, while the
    /// repository is as the preview read it.
    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_write() {
            return;
        }
        let Some(all) = self.solved_all() else { return };
        let operation = all.rewrite.operation.clone();
        let plans = self
            .changes()
            .iter()
            .map(|change| Plan {
                description: Described::Text(self.written_description(change).into_owned()),
                author: self
                    .chosen_copy(change, |choices| choices.author.as_ref())
                    .map(|copy| copy.id.clone()),
                ..self.plan(change)
            })
            .collect::<Vec<_>>();
        let ConvergeStart { cwd, revsets, discovery, .. } = &self.start;
        let (cwd, revsets, discovery) = (cwd.clone(), revsets.clone(), discovery.clone());
        self.job = Some(Job::Write);
        self.notice.set(None);
        let write = move || {
            let mode = ConvergeMode::WriteAt(&operation);
            converge_plans(&cwd, &revsets, &plans, mode, &discovery)
        };
        let Some(written) = self.close.finish().write_repository(cx, write, problem_of) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let outcome = written.await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                outcome.show(|outcome| this.wrote(outcome, window, cx));
            }));
        })
        .detach();
        cx.notify();
    }

    /// Print what a write did: the report, or its JSON line under `--review --json`.
    fn tell(&self, converged: ConvergedAll) {
        let json = self.start.review.as_ref().is_some_and(|review| review.json);
        // A review is of one change.
        let one = match converged.one() {
            Ok(one) => one,
            Err(all) => return (self.report)(converge_report::converged_all(&all).trim_end()),
        };
        if !json {
            return (self.report)(converge_report::converged(&one, false).trim_end());
        }
        match converge_json::write_line(&one) {
            Ok(line) => (self.report)(&line),
            // The write is in the repository: only its report is lost.
            Err(error) => tracing::warn!(%error, "the JSON report could not be written"),
        }
    }

    fn wrote(
        &mut self,
        outcome: Result<Option<ConvergedAll>, ResolveError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.job = None;
        // A close that waits for the write must not lose the choices of a write that fails.
        let _ = self.close.withdraw();
        let converged = match outcome {
            Ok(Some(converged)) => converged,
            Ok(None) => {
                self.moved = true;
                return cx.notify();
            }
            Err(error) => {
                // The choices stay. Refresh gives a preview that a write can hold to.
                self.moved = true;
                self.notice.set(Note::failed(&error));
                return cx.notify();
            }
        };
        let stale = converged.rewrite.stale;
        self.conflicted = converged.changes.iter().any(|one| !one.solution.conflicts.is_empty())
            || converged.rewrite.rewritten.iter().any(|effect| !effect.gained().is_empty());
        self.tell(converged);
        self.empty();
        if stale {
            // jj lists nothing until the user updates the working copy.
            self.notice.set(Note::warning(strings::working_copy_stale()));
            self.moved = true;
            return cx.notify();
        }
        if self.close.request(None, false, self.code(), cx) {
            window.remove_window();
        }
    }

    /// Remove all the changes after their write, with the choices for them.
    fn empty(&mut self) {
        self.choices.clear();
        self.described.clear();
        self.proposed.clear();
        self.fixes.clear();
        self.run += 1;
        self.preview = None;
        self.files.clear();
        if let Some(listed) = &mut self.listed {
            listed.changes.clear();
        }
        (self.change, self.copy) = (0, 0);
        self.select_copy_row();
    }

    /// Whether the window may close. A choice that is not written asks first.
    fn close_requested(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.asking {
            return false;
        }
        if self.files.open().is_none() && !self.writing() && self.has_choices() {
            self.asking = true;
            ask_close(self.can_write(), &strings::converge_write(), Self::answered, window, cx);
            return false;
        }
        self.close.request(self.files.open(), self.busy(), self.code(), cx)
    }

    fn answered(&mut self, answer: Closing, window: &mut Window, cx: &mut Context<Self>) {
        self.asking = false;
        match answer {
            Closing::Done => self.converge(window, cx),
            Closing::Discard => {
                if self.close.request(self.files.open(), self.busy(), self.code(), cx) {
                    window.remove_window();
                }
            }
            Closing::KeepEditing => {}
        }
    }

    /// End the run when a close waits and no job runs.
    fn end_if_closing(&self, cx: &mut App) -> bool {
        self.close.finish_if_ready(self.busy(), self.code(), cx)
    }

    /// Changes to a list's own key context while the copies have the focus, so that a letter
    /// typed in the description is text.
    fn list_context(&self, window: &Window, cx: &App) -> KeyContext {
        let mut context = KeyContext::default();
        context.add(pick_list::CONTEXT);
        if !self.field_focused(window, cx) {
            context.add(COPIES_CONTEXT);
        }
        context
    }

    fn render_changes(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let selected = self.item();
        let mut rows = Vec::new();
        for (ix, change) in self.changes().iter().enumerate() {
            if ix == self.change {
                rows.extend(self.render_open(ix, change, cx));
                continue;
            }
            let state = State { selected: selected == Some(Item::Change(ix)), ..State::default() };
            let content = strings::divergent_row(
                change,
                self.conflicts_of(change),
                self.drops_description(change),
            );
            let row = pick_list::row(change_id(ix), &content, state, cx);
            rows.push(
                row.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.copies_focus.focus(window, cx);
                    this.select_change(ix, cx);
                }))
                .into_any_element(),
            );
        }
        rows
    }

    /// The rows of the selected change, `change` at place `ix`, in one frame: its form, then
    /// its copies.
    fn render_open(
        &self,
        ix: usize,
        change: &DivergentChange,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let heading = div()
            .flex()
            .items_center()
            .h(pick_list::ROW_HEIGHT)
            .px(pick_list::ROW_PADDING)
            .text_color(muted)
            .child(strings::converge_copies_heading());
        let copies =
            change.copies.iter().enumerate().map(|copy| self.render_copy(change, copy, cx));
        let outside = change.outside.iter().enumerate().map(|(n, outside)| {
            let row = strings::divergent_outside(outside);
            let row = pick_list::row(outside_id(n), &row, State::default(), cx);
            pick_list::inert(row).into_any_element()
        });
        let mut rows: Vec<_> = copies.chain(outside).map(|row| div().child(row)).collect();
        let last = rows.pop().map(|row| {
            let row = pick_list::framed(row.pb(pick_list::LIST_INSET), Framed::Bottom, cx);
            if ix + 1 < self.changes().len() { row.mb(FRAME_GAP) } else { row }
        });
        let form = pick_list::framed(self.render_form(ix, change, cx), Framed::Top, cx);
        [if ix > 0 { form.mt(FRAME_GAP) } else { form }]
            .into_iter()
            .chain(
                [heading]
                    .into_iter()
                    .chain(rows)
                    .map(|row| pick_list::framed(row, Framed::Middle, cx)),
            )
            .chain(last)
            .map(IntoElement::into_any_element)
            .collect()
    }

    /// The solution of `change`: its heading, then each value with the reason of a proposal
    /// for it, and the description field.
    fn render_form(&self, ix: usize, change: &DivergentChange, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let open = self.open_value(change, ConvergeValue::Description);
        let title = strings::divergent_heading(
            change,
            (!open).then(|| self.text(change)),
            self.conflicts_of(change),
        );
        let reason = |value| {
            let (_, reason) = self.reasons.iter().rfind(|(of, _)| *of == value)?;
            Some(
                pick_list::note(reason_id(value), strings::converge_reason(reason), muted)
                    .pb(REASON_GAP)
                    .into_any_element(),
            )
        };
        let values = FORM.into_iter().flat_map(|value| {
            let reason = reason(value);
            // Parents or an author that all the copies have give nothing to decide or to edit.
            let shows =
                value == ConvergeValue::Description || differs(change, value) || reason.is_some();
            let row = shows.then(|| self.render_value(change, value, cx));
            [row, reason].into_iter().flatten()
        });
        let field = self.field.as_ref().map(|field| {
            div().id(FIELD_ID).test_support().bg(theme.background).rounded(theme.radius).child(
                pick_list::field_text(Textarea::new(&field.state).small())
                    .aria_label(strings::converge_field())
                    .readonly(self.writing())
                    .py((scale::pixels(FIELD_ROOM, cx) - FIELD_FRAME).max(Pixels::ZERO)),
            )
        });
        div()
            .pb(FORM_INSET)
            .child(pick_list::heading(change_id(ix), &title, cx))
            .children(values)
            .child(div().px(FORM_INSET).children(field))
    }

    /// The row of `value`: its name, one button for each copy where the copies differ, and
    /// what the solution takes.
    fn render_value(
        &self,
        change: &DivergentChange,
        value: ConvergeValue,
        cx: &Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let differs = differs(change, value);
        let mut parts = match value {
            ConvergeValue::Parents => {
                self.parents(change).iter().map(strings::commit_part).collect()
            }
            ConvergeValue::Author => self
                .author(change)
                .map(|author| Part::Text(author.name.clone().into()))
                .into_iter()
                .collect(),
            ConvergeValue::Description => Vec::new(),
        };
        let shared =
            !differs && change.copies.first().is_some_and(|copy| self.takes(change, copy, value));
        if shared {
            parts.push(strings::converge_same(change.copies.len()));
        }
        let control = differs.then(|| {
            let copies = change.copies.iter().enumerate();
            button::segments(copies.map(|copy| self.take_button(change, copy, value, cx)))
        });
        div()
            .id(value_id(value))
            .test_support()
            .role(Role::Group)
            .aria_label(strings::converge_value(value, &parts))
            .flex()
            .mx(pick_list::ROW_PADDING)
            .py(VALUE_GAP)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(VALUE_COLUMN)
                    .h(button::HEIGHT)
                    .text_color(muted)
                    .child(strings::value_name(value)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_wrap()
                    .items_center()
                    .min_w_0()
                    .min_h(button::HEIGHT)
                    .gap_x_2()
                    .children(control)
                    .children(parts.iter().enumerate().map(|(n, part)| part.element(n, muted, cx))),
            )
            .into_any_element()
    }

    /// The parents of the solution, as far as they are known.
    fn parents<'a>(&'a self, change: &'a DivergentChange) -> &'a [vcs::ChangeInfo] {
        let chosen = self.parents_copy(change).or_else(|| {
            let ids = change.found.parents.as_ref()?;
            change.copies.iter().find(|copy| has_parents(copy, ids))
        });
        let previewed = || self.solved().map(|solved| solved.solution.parents.as_slice());
        chosen.map(|copy| copy.parents.as_slice()).or_else(previewed).unwrap_or_default()
    }

    /// The row of a copy. Its menu takes each value that is different between the copies.
    fn render_copy(
        &self,
        change: &DivergentChange,
        (n, copy): (usize, &DivergentCopy),
        cx: &Context<Self>,
    ) -> AnyElement {
        let state = State { selected: self.item() == Some(Item::Copy(n)), ..State::default() };
        let content = strings::divergent_copy(copy, SystemTime::now());
        let row = pick_list::row(copy_id(n), &content, state, cx).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                this.copies_focus.focus(window, cx);
                this.select_copy(n, cx);
            },
        ));
        let allowed = |value| value != ConvergeValue::Parents || copy.parents_allowed;
        let items: Vec<_> = ConvergeValue::ALL
            .into_iter()
            .filter(|&value| differs(change, value) && allowed(value))
            .map(|value| {
                let this = cx.entity().downgrade();
                MenuItem {
                    icon: IconName::Check,
                    label: strings::converge_use(value),
                    run: Run::Call(std::rc::Rc::new(move |window, cx| {
                        ignore_closed_view(
                            this.update(cx, |this, cx| this.take(value, n, window, cx)),
                        );
                    })),
                    checked: None,
                }
            })
            .collect();
        if items.is_empty() {
            return row.into_any_element();
        }
        RightClickMenu::new(format!("converge-copy-menu-{n}"), row, content.label(), items)
            .into_any_element()
    }

    /// The button that takes `value` from `copy`, selected while the solution has it.
    fn take_button(
        &self,
        change: &DivergentChange,
        (n, copy): (usize, &DivergentCopy),
        value: ConvergeValue,
        cx: &Context<Self>,
    ) -> AnyElement {
        let taken = self.takes(change, copy, value);
        let off = value == ConvergeValue::Parents && !copy.parents_allowed;
        let shown = strings::copy_value(copy, value);
        let tip = if off {
            strings::converge_parents_descend()
        } else {
            strings::take_tip(copy.offset, value, &shown).into()
        };
        let id = take_id(n, value);
        let button = button::segment(id.clone(), strings::take_label(copy.offset), taken, cx)
            .accessibility_label(strings::take_name(copy.offset, value, &shown))
            .disabled(off || self.writing())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.take(value, n, window, cx);
            }));
        tooltip::wrap(id, button, tooltip::build(tip)).into_any_element()
    }

    /// What the write does, once the preview has landed. Its tooltip gives each descendant.
    fn render_footer(&self, cx: &App) -> Option<AnyElement> {
        let preview = match &self.preview {
            Some(preview) => preview,
            None if self.selected().is_some() => {
                let text = strings::converge_no_result();
                return Some(tool_window::footer(FOOTER_ID, text, cx).into_any_element());
            }
            None => return None,
        };
        let (text, effects) = match preview {
            Preview::Running => (strings::converge_previewing(), None),
            Preview::Ready(converged) => {
                let effects = strings::descendant_effects(&converged.rewrite.rewritten);
                (strings::converge_effects(converged), (!effects.is_empty()).then_some(effects))
            }
            Preview::Failed(_) => return None,
        };
        let line = tool_window::footer(FOOTER_ID, text, cx);
        Some(match effects {
            Some(effects) => div()
                .id("converge-effects")
                .flex_none()
                .child(line)
                .tooltip(tooltip::build(effects))
                .into_any_element(),
            None => line.into_any_element(),
        })
    }

    /// The status line: the note, or why Done is off. A value to choose is a warning, as
    /// the user must act. The rows of the changes count the conflicts, and the footer tells of
    /// a preview that runs, so the lists stay in place.
    fn status(&self) -> Option<Note> {
        if !self.moved
            && matches!(self.notice.line(), None | Some(Note::Outcome(_)))
            && let Some(ask) = self.ask_value()
        {
            return Some(Note::warning(ask));
        }
        let failed = match &self.preview {
            Some(Preview::Failed(reason)) if !self.moved => Some(Note::Error(reason.clone())),
            _ => None,
        };
        let shown_elsewhere =
            matches!(self.preview, Some(Preview::Running)) || self.ask_fix().is_some();
        let blocked = self.blocked().filter(|_| self.moved || !shown_elsewhere);
        tool_window::note_or_blocked(self.notice.line().or(failed.as_ref()), blocked)
    }
}

impl FilesHost for ConvergeWindow {
    fn files(&self) -> &VersionFiles {
        &self.files
    }

    fn files_mut(&mut self) -> &mut VersionFiles {
        &mut self.files
    }

    fn opens(&self) -> Opens<'_> {
        let ConvergeStart { cwd, discovery, diff, settings, watch, .. } = &self.start;
        Opens { cwd, discovery, diff, settings, watch: *watch }
    }

    /// The solution of the preview.
    fn compared(&self) -> Option<(&CommitId, &CommitId)> {
        let solution = &self.solved()?.solution.id;
        Some((solution, solution))
    }

    fn against_parents(&self) -> bool {
        true
    }

    fn conflicts(&self) -> &[Utf8PathBuf] {
        self.solved().map_or(&[], |solved| solved.solution.conflicts.as_slice())
    }

    fn inherits(&self, path: &Path) -> Option<&str> {
        let inherited = &self.solved()?.inherited;
        let from = &inherited.iter().find(|one| one.path.as_std_path() == path)?.from;
        let origin = self.changes().iter().find(|change| change.change_id == *from)?;
        Some(origin.copies.first()?.change.id(IdKind::Change))
    }

    fn divergent(&self) -> Option<&DivergentChange> {
        self.selected()
    }

    fn heading(&self, files: usize) -> Option<String> {
        self.solved().map(|_| strings::converge_files(files))
    }

    fn has_heading(&self) -> bool {
        true
    }

    fn set_note(&mut self, note: Option<Note>) {
        self.notice.set(note);
    }

    fn close(&self) -> &tool_window::Close {
        &self.close
    }

    /// A close waits for a listing, a write or a file's load. A dry run writes nothing.
    fn busy(&self) -> bool {
        self.job.is_some() || self.files.loading()
    }

    /// 0 when no divergent change is listed and no write left a conflict, else 1.
    fn code(&self) -> ExitCode {
        let resolved = self.listed.as_ref().is_some_and(|listed| listed.changes.is_empty());
        if resolved && !self.conflicted { ExitCode::Resolved } else { ExitCode::Conflicts }
    }

    /// The window closes after a write, and then no view owns the window of a file. A list
    /// can change the merge that the files are of.
    fn opens_files(&self) -> bool {
        self.job.is_none()
    }

    fn resolves(&self) -> Option<(MergeOptions, String)> {
        Some((self.start.options.clone(), self.selected()?.change_id.clone()))
    }

    fn refused(&mut self, owner: String, path: Utf8PathBuf) {
        self.refused.insert((owner, path));
    }

    fn fixed(&mut self, owner: String, fix: Fix, cx: &mut Context<Self>) {
        // The user fixed the files of the changes over this one as they were before the save.
        let gone = self.forget_files(&self.over(&owner));
        Arc::make_mut(self.fixes.entry(owner).or_default()).push(fix);
        self.notice.set(None);
        if gone {
            self.notice.set(Note::warning(strings::converge_fixes_gone()));
        }
        self.start_preview(cx);
    }

    fn leave_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copies_focus.focus(window, cx);
    }
}

impl Render for ConvergeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare(window, cx);
        let muted = cx.theme().muted_foreground;
        let listed = self.listed.is_some();
        let summary = listed.then(|| strings::converge_summary(self.changes().len()).into());
        let empty = (listed && self.changes().is_empty())
            .then(|| pick_list::note(EMPTY_ID, strings::converge_empty(), muted));
        let refresh = tool_window::refresh_button(
            REFRESH_ID,
            self.busy(),
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.notice.set(None);
                this.refresh(cx);
            }),
        )
        .into_any_element();
        let write = write_button(
            WRITE_ID,
            strings::converge_write(),
            (!self.can_write(), self.write_tip()),
            |this: &mut Self, window, cx| this.converge(window, cx),
            cx,
        );
        let absent = match &self.preview {
            None if self.selected().is_some() => strings::converge_parents_first(),
            _ => SharedString::default(),
        };
        let files = version_files::render(self, absent, strings::converge_no_difference(), cx);
        let changes = self
            .selection
            .render_in(LIST_ID, |this: &mut Self, step, _, cx| this.step(step, cx), cx)
            .key_context(self.list_context(window, cx))
            .on_action(cx.listener(Self::activate))
            .on_action(cx.listener(|this, _: &TakeParents, window, cx| {
                this.take_selected(ConvergeValue::Parents, window, cx);
            }))
            .on_action(cx.listener(|this, _: &TakeDescription, window, cx| {
                this.take_selected(ConvergeValue::Description, window, cx);
            }))
            .on_action(cx.listener(|this, _: &TakeAuthor, window, cx| {
                this.take_selected(ConvergeValue::Author, window, cx);
            }))
            .children(self.render_changes(cx))
            .children(empty);
        let changes = pick_list::with_scrollbar(LIST_ID, changes, self.selection.scroll(), cx);
        let this = cx.entity().downgrade();
        let bar = tool_window::Bar {
            title: strings::converge_title(),
            summary: Some((SUMMARY_ID, summary)),
            note: None,
            buttons: [refresh, write],
        };
        let frame = tool_window::frame(&self.fit, bar, window, cx, move |window, cx| {
            this.update(cx, |this, cx| this.close_requested(window, cx)).unwrap_or(true)
        })
        .children(tool_window::status(NOTE_ID, self.status().as_ref(), cx))
        .child(
            tool_window::body()
                .key_context(CONTEXT)
                .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                    this.move_focus(true, window, cx);
                }))
                .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                    this.move_focus(false, window, cx);
                }))
                .flex_col()
                .child(div().flex().min_h_0().max_h(relative(CHANGES_SHARE)).child(changes))
                .child(files),
        )
        .children(self.render_footer(cx));
        notice::over(
            frame,
            |this: &mut Self| &mut this.notice.cards,
            &self.notice.cards,
            window,
            cx,
        )
    }
}
