//! The window of `edit LEFT_DIR RIGHT_DIR OUTPUT_DIR` (spec §6.1): the changed files in a list
//! beside the merge window's panes on one of them, as jj runs a diff editor once for a whole
//! change. Each file shown is a page, a merge window without a save of its own. A page the
//! user has changed stays, with its undo steps; the others are built again when shown.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, PromptLevel, Render, SharedString, Styled as _, Subscription, Task, Window,
    WindowOptions, div,
};
use merge_core::document::{Command, CommandError, Kept, MergeDocument, OutputEnding, PickScope};
use merge_core::journal::{InputHashes, Journal as JournalFile, RestoreError};
use merge_core::merge3::{LEFT, RIGHT, Source};
use merge_core::unusual::escaped;
use merge_session::SessionError;
use merge_session::commit_select::CommitSelection;
use merge_session::dir_diff;
use merge_session::edit::{self, Chosen};
use merge_session::edit_tree::{self, Step, Tree, TreeError};
use merge_session::ending::{self, After, Closing, Journal, Next};
use merge_session::git_select::{self, Action, Selection};
use merge_session::recovery::{FoundJournal, Off, Recovery, prune};
use merge_session::replay::PathReplay;
use merge_session::repository::RunRepository;
use merge_session::session::PendingOutput;
use merge_view::rows::PaneError;
use vcs::{IdKind, RepoKind};

use crate::closing::{WriteTask, problem_of};
use crate::decorations::Fit;
use crate::file_list::{FileEvent, FileList};
use crate::recovery::{JournalTasks, Journaled};
use crate::strings::{self, prompt};
use crate::window::{
    Arrive, GO_AHEAD, OpenError, Opening, PageContent, PageFrame, WindowSettings, alert,
    closing_label, open_window,
};
use crate::{
    Cancel, ExitCode, Finish, GoToFileList, MergeWindow, NextDifference, PreviousDifference, Save,
    SaveAndExit, ignore_closed_view,
};

pub use crate::file_list::{COUNT_ID, INSTRUCTIONS_ID, KEEP_ALL_ID, LIST_ID, file_id, keep_id};
pub use crate::window::page_version_id;

/// The key context around a page's own.
const CONTEXT: &str = "TriadTreeWindow";

/// What the window opens with.
pub struct TreeStart {
    /// The trees, which differ in at least one path.
    pub tree: Tree,
    /// The repository the run is in, which the status bar names.
    pub repo: Option<RepoKind>,
    /// The settings each page opens with, and where the recovery journal goes.
    pub settings: WindowSettings,
    /// The config file's bad lines, for the first page's banner.
    pub errors: Vec<String>,
    /// Each file that `--commands` names, after its commands, by the index of its entry. Each
    /// command is one step of Undo and of the journal.
    pub proposed: BTreeMap<usize, PathReplay>,
}

/// Why a file cannot show.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PageError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error(transparent)]
    Panes(#[from] PaneError),
    #[error(transparent)]
    Restore(#[from] RestoreError),
}

impl From<PageError> for OpenError {
    fn from(error: PageError) -> Self {
        match error {
            PageError::Panes(error) => Self::Panes(error),
            error => Self::Window(error.into()),
        }
    }
}

/// What the window holds of one file.
#[derive(Default)]
struct Opened {
    /// The sides taken whole while the file had no page, in order. A page starts with them as
    /// its undo steps.
    taken: Vec<usize>,
    /// The file's page, while it shows and after a change.
    page: Option<Entity<MergeWindow>>,
}

impl Opened {
    /// How much of the file is kept while it has no page.
    fn kept(&self) -> Kept {
        if self.taken.last() == Some(&LEFT) { Kept::Nothing } else { Kept::All }
    }
}

/// What the commands of a journal or of a proposal left of one file.
enum Restored {
    /// The sides taken whole: the file needs no page.
    Taken(Vec<usize>),
    Edited(Box<PageContent>),
}

/// The last save that wrote OUTPUT whole.
#[derive(Debug, Clone, Copy)]
struct LastSaved {
    changes: u64,
}

pub struct TreeWindow {
    tree: Arc<Tree>,
    settings: WindowSettings,
    /// Where the end of the window goes.
    finish: Finish,
    fit: Fit,
    files: Entity<FileList>,
    /// One per entry of the tree.
    opened: Vec<Opened>,
    /// The file the panes show, and its page.
    shown: usize,
    page: Entity<MergeWindow>,
    /// The file being read for the panes; replacing it drops the one before.
    loading: Option<Task<()>>,
    /// OUTPUT is being written.
    saving: Option<WriteTask>,
    ended: bool,
    last_saved: Option<LastSaved>,
    /// The changes of the proposal that the window opened with. A close loses no choice of the
    /// user while [`Self::changes`] gives this number.
    proposed: Option<u64>,
    /// The steps on every file; none without a journal directory, or while a save carries it.
    recovery: Option<Recovery<Step>>,
    journal: JournalTasks,
    /// The restore that came during a save, for when the save ends.
    restore_due: Option<(JournalFile<Step>, InputHashes)>,
    /// The search for a crashed session's journal that ended during a save, for when the save
    /// ends.
    found_due: Option<FoundJournal<Step>>,
    watched: Subscription,
    _files: Subscription,
}

/// The selection of entry `ix` after `taken`, ready to show.
fn content(
    tree: &Tree,
    ix: usize,
    taken: &[usize],
    settings: &WindowSettings,
) -> Result<PageContent, PageError> {
    let mut document = tree.document(ix, settings.limit)?;
    for &side in taken {
        document.apply(take(side))?;
    }
    Ok(PageContent::new(document)?)
}

/// The selection of entry `ix` after the `commands` that a journal holds for it.
fn restored(
    tree: &Tree,
    ix: usize,
    commands: Vec<Command>,
    settings: &WindowSettings,
) -> Result<Restored, PageError> {
    if let Some(taken) = sides_taken(&commands) {
        return Ok(Restored::Taken(taken));
    }
    let mut document = tree.document(ix, settings.limit)?;
    let count = commands.len() as u64;
    for (index, command) in commands.into_iter().enumerate() {
        document.apply(command).map_err(|source| RestoreError::Command { index, source })?;
    }
    Ok(Restored::Edited(Box::new(PageContent::new(document)?.restored(count))))
}

/// The sides that `commands` take whole, when they do nothing else.
fn sides_taken(commands: &[Command]) -> Option<Vec<usize>> {
    commands
        .iter()
        .map(|command| [LEFT, RIGHT].into_iter().find(|&side| *command == take(side)))
        .collect()
}

/// The selection of a file of the proposal, and its commands.
fn proposed_file(replayed: PathReplay) -> Result<(Restored, Vec<Command>), PageError> {
    let PathReplay { document, commands } = replayed;
    let restored = if let Some(taken) = sides_taken(&commands) {
        Restored::Taken(taken)
    } else {
        let count = commands.len() as u64;
        Restored::Edited(Box::new(PageContent::new(document)?.restored(count)))
    };
    Ok((restored, commands))
}

/// The command that takes the whole file from `side`.
fn take(side: usize) -> Command {
    Command::PickAll { scope: PickScope::All, sources: vec![Source::Side(side)] }
}

/// The settings of entry `ix`'s page.
fn page_settings(
    tree: &Tree,
    ix: usize,
    document: &MergeDocument,
    base: &WindowSettings,
) -> WindowSettings {
    WindowSettings {
        // The host keeps one journal for every page.
        journal_dir: None,
        title: Some(
            strings::shown_path(&dir_diff::display(tree.entries()[ix].path())).into_owned(),
        ),
        // Only a diff editor of jj reads the markers of a selection back.
        notice: (base.repo != Some(RepoKind::Git)
            && !tree.goes_to_commits()
            && edit::holds_markers(document))
        .then(strings::selection_markers),
        ..base.clone()
    }
}

/// What the window of git's `stage`, `unstage` or `discard` opens with, in the repository
/// `repo`. The note over the list says what the command does, and which paths are left out.
#[must_use]
pub fn git_start(
    action: Action,
    selection: Selection,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> TreeStart {
    let Selection { tree, left, proposed } = selection;
    let note: Vec<String> = std::iter::once(strings::selection_note(action).to_string())
        .chain(left.iter().map(strings::left_out))
        .collect();
    let [before, after] = strings::selection_sides(action);
    let tree = tree.described(note.join("\n"), [&before, &after]);
    let command = git_select::command(action);
    let settings = WindowSettings {
        title: Some(strings::selection_title(action).to_string()),
        // One journal for each command in a repository: its hash says which changes it is of.
        journal_name: repo.found().map(|repo| repo.root.join(command)),
        ..base
    };
    TreeStart { tree, repo: repo.kind(), settings, errors, proposed }
}

/// What the window on the changes of a jj commit opens with, in the repository `repo`. A save
/// ends the window, because it gives the commits new content.
#[must_use]
pub fn parts_start(
    selection: CommitSelection,
    repo: &RunRepository,
    base: WindowSettings,
    errors: Vec<String>,
) -> TreeStart {
    let CommitSelection { selection, source, destination } = selection;
    let Selection { tree, left, proposed } = selection;
    let source = source.id(IdKind::Change);
    let to = destination.as_ref().map(|to| to.id(IdKind::Change));
    let note: Vec<String> = std::iter::once(strings::parts_note(source, to))
        .chain(left.iter().map(strings::left_out))
        .collect();
    let tree = tree.described(note.join("\n"), [&strings::parent_side(), source]);
    let settings = WindowSettings {
        title: Some(strings::parts_title(to.is_some()).to_string()),
        journal_name: repo.found().map(|repo| {
            let commit = repo.root.join(source);
            to.map_or_else(|| commit.clone(), |to| commit.join(to))
        }),
        ..base
    };
    TreeStart { tree, repo: repo.kind(), settings, errors, proposed }
}

/// Open the window on `start`, every change kept but those its proposal drops. The end of the
/// window goes to `finish`.
///
/// The task fails when the first file or one of the proposal cannot be read, or the platform refuses the window.
pub fn start(start: TreeStart, finish: Finish, cx: &mut App) -> Opening<TreeWindow> {
    let TreeStart { tree, repo, settings, errors, proposed } = start;
    let first = match content(&tree, 0, &[], &settings) {
        Ok(first) => first,
        Err(error) => return Task::ready(Err(error.into())),
    };
    let proposed = proposed
        .into_iter()
        .map(|(ix, replayed)| Ok((ix, proposed_file(replayed)?)))
        .collect::<Result<Vec<_>, PageError>>();
    let proposed = match proposed {
        Ok(proposed) => proposed,
        Err(error) => return Task::ready(Err(error.into())),
    };
    let text = settings.typography.size;
    if let Err(over) =
        crate::window::apply_look(settings.theme, &settings.colours, text, &finish, cx)
    {
        return Task::ready(Err(over));
    }
    let title: SharedString = settings
        .title
        .as_deref()
        .map_or_else(strings::select_changes_title, |title| escaped(title).into_owned().into());
    let settings = WindowSettings {
        repo,
        measure: None,
        destination: None,
        // A change kept or dropped gives back its file's bytes.
        line_ending: OutputEnding::Keep,
        ..settings
    };
    let options = WindowOptions {
        window_bounds: Some(crate::window_bounds(settings.window_size, cx)),
        ..crate::menu_bar::window_options(cx)
    };
    open_window(options, &finish.clone(), cx, move |window, cx| {
        window.set_window_title(&title);
        let view = cx
            .new(|cx| TreeWindow::new(Arc::new(tree), settings, first, title, finish, window, cx));
        view.update(cx, |this, cx| {
            if !proposed.is_empty() {
                this.propose(proposed, window, cx);
            }
            this.page.update(cx, |page, cx| page.set_settings_errors(&errors, cx));
            this.files.focus_handle(cx).focus(window, cx);
        });
        let this = view.downgrade();
        crate::closing::on_close(window, cx, move |window, cx| {
            ignore_closed_view(this.update(cx, |this, cx| this.cancel(&Cancel, window, cx)));
            false
        });
        view
    })
}

impl TreeWindow {
    fn new(
        tree: Arc<Tree>,
        settings: WindowSettings,
        first: PageContent,
        title: SharedString,
        finish: Finish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let files = cx.new(|cx| FileList::new(Arc::clone(&tree), title, cx));
        let fit = Fit::default();
        let page = build_page(&tree, 0, first, &settings, &files, &fit, &finish, window, cx);
        let mut opened: Vec<Opened> = tree.entries().iter().map(|_| Opened::default()).collect();
        opened[0].page = Some(page.clone());
        page.update(cx, |page, cx| page.arrive(Arrive::First, window, cx));
        let recovery = settings.journal_dir.clone().map(|dir| {
            Recovery::hashing(dir, settings.journal_name.clone())
                .with_limit(settings.limit.for_own_files())
        });
        let this = Self {
            recovery,
            journal: JournalTasks::default(),
            restore_due: None,
            found_due: None,
            watched: cx.observe(&page, |this, page, cx| this.page_changed(&page, cx)),
            _files: cx.subscribe_in(&files, window, Self::asked),
            tree,
            settings,
            finish,
            fit,
            files,
            opened,
            shown: 0,
            page,
            loading: None,
            saving: None,
            ended: false,
            last_saved: None,
            proposed: None,
        };
        this.find_journal(window, cx);
        this
    }

    /// The page of the file the panes show.
    #[must_use]
    pub fn page(&self) -> &Entity<MergeWindow> {
        &self.page
    }

    /// The index of the file the panes show.
    #[must_use]
    pub fn shown(&self) -> usize {
        self.shown
    }

    fn busy(&self) -> bool {
        self.saving.is_some() || self.ended
    }

    /// The shown page ran a command: its file's row follows.
    fn page_changed(&mut self, page: &Entity<MergeWindow>, cx: &mut Context<Self>) {
        let ix = self.shown;
        self.record(ix, page, cx);
        let kept = page.read(cx).kept_whole();
        self.files.update(cx, |files, cx| files.set_kept(ix, kept, cx));
    }

    fn asked(
        &mut self,
        _: &Entity<FileList>,
        event: &FileEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *event {
            FileEvent::Show(ix) => self.show(ix, Arrive::Resume, window, cx),
            FileEvent::Enter => self.page.update(cx, |page, cx| page.focus(window, cx)),
            FileEvent::Toggle(ix) => {
                let side = other(self.files.read(cx).kept(ix));
                self.take_side(ix, side, window, cx);
            }
            FileEvent::ToggleAll => {
                let side = other(self.files.read(cx).kept_of_all());
                for ix in 0..self.opened.len() {
                    self.take_side(ix, side, window, cx);
                }
            }
            // A tree's list shows no dots.
            FileEvent::Route { .. } | FileEvent::RouteFile { .. } | FileEvent::NextOf { .. } => {}
        }
    }

    /// Take the whole of file `ix` from `side`. A file without a page is not read for it.
    fn take_side(&mut self, ix: usize, side: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let kept = if let Some(page) = self.opened[ix].page.clone() {
            page.update(cx, |page, cx| page.take_side(side, window, cx));
            self.record(ix, &page, cx);
            page.read(cx).kept_whole()
        } else {
            let opened = &mut self.opened[ix];
            if other(opened.kept()) == side {
                opened.taken.push(side);
                let kept = opened.kept();
                self.record_steps(ix, [take(side)], cx);
                kept
            } else {
                opened.kept()
            }
        };
        self.files.update(cx, |files, cx| files.set_kept(ix, kept, cx));
    }

    /// Show file `ix`, read off the UI thread unless its page stands. The page shown before
    /// stays until then.
    fn show(&mut self, ix: usize, at: Arrive, window: &mut Window, cx: &mut Context<Self>) {
        if self.ended {
            return;
        }
        self.loading = None;
        self.files.update(cx, |files, cx| files.select(ix, cx));
        if let Some(page) = self.opened[ix].page.clone() {
            return self.present(ix, page, at, window, cx);
        }
        let (tree, settings) = (Arc::clone(&self.tree), self.settings.clone());
        let taken = self.opened[ix].taken.clone();
        self.loading = Some(cx.spawn_in(window, async move |this, cx| {
            let (built, taken) = cx
                .background_spawn(async move { (content(&tree, ix, &taken, &settings), taken) })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                if this.opened[ix].taken != taken {
                    // The file was kept or dropped meanwhile.
                    return this.show(ix, at, window, cx);
                }
                match built {
                    Ok(built) => this.present_new(ix, built, at, window, cx),
                    Err(error) => {
                        let shown = this.shown;
                        this.files.update(cx, |files, cx| files.select(shown, cx));
                        alert(&prompt::cannot_open(), &describe(&error), window, cx);
                    }
                }
            }));
        }));
    }

    fn present_new(
        &mut self,
        ix: usize,
        built: PageContent,
        at: Arrive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tree, files) = (&self.tree, &self.files);
        let page =
            build_page(tree, ix, built, &self.settings, files, &self.fit, &self.finish, window, cx);
        // A save that began while the file was read holds every page.
        if self.saving.is_some() {
            page.update(cx, |page, cx| page.set_held(true, cx));
        }
        // A new page opens on its first change.
        let at = if at == Arrive::Last { at } else { Arrive::First };
        self.present(ix, page, at, window, cx);
    }

    fn present(
        &mut self,
        ix: usize,
        page: Entity<MergeWindow>,
        at: Arrive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_list = self.files.focus_handle(cx).is_focused(window);
        if self.page != page {
            // After a restore the page shown is one of the session before, and none of these.
            if let Some(left) = self.opened[self.shown].page.clone()
                && left == self.page
            {
                let changes = left.update(cx, |left, cx| left.changes(window, cx));
                self.record(self.shown, &left, cx);
                if changes == 0 {
                    self.opened[self.shown].page = None;
                }
            }
            self.opened[ix].page = Some(page.clone());
            self.watched = cx.observe(&page, |this, page, cx| this.page_changed(&page, cx));
            self.shown = ix;
            self.page = page;
            self.show_journal_off(cx);
        }
        self.page.update(cx, |page, cx| {
            page.arrive(at, window, cx);
            page.focus(window, cx);
        });
        // Going to a change takes the keyboard to the result.
        if in_list {
            self.files.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// The change after the last of a file is the first of the next file.
    fn next_file(&mut self, _: &NextDifference, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.shown + 1;
        if next < self.opened.len() {
            self.show(next, Arrive::First, window, cx);
        }
    }

    fn previous_file(
        &mut self,
        _: &PreviousDifference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(previous) = self.shown.checked_sub(1) {
            self.show(previous, Arrive::Last, window, cx);
        }
    }

    /// Go to the file list, or from it back to the panes.
    fn go_to_file_list(&mut self, _: &GoToFileList, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.files.focus_handle(cx);
        if list.is_focused(window) {
            self.page.update(cx, |page, cx| page.focus(window, cx));
        } else {
            list.focus(window, cx);
        }
    }

    /// Every page that stands, with the index of its file.
    fn pages(&self) -> impl Iterator<Item = (usize, &Entity<MergeWindow>)> {
        self.opened.iter().enumerate().filter_map(|(ix, opened)| Some((ix, opened.page.as_ref()?)))
    }

    /// How many changes the window has taken. It only grows: a page goes only without any.
    fn changes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        let pages: Vec<_> = self.pages().map(|(ix, page)| (ix, page.clone())).collect();
        let mut in_pages = 0;
        for (ix, page) in &pages {
            in_pages += page.update(cx, |page, cx| page.changes(window, cx));
            self.record(*ix, page, cx);
        }
        in_pages + self.opened.iter().map(|opened| opened.taken.len() as u64).sum::<u64>()
    }

    /// Whether closing would lose a choice.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let changes = self.changes(window, cx);
        match self.last_saved {
            Some(last) => last.changes != changes,
            None if self.proposed.is_some() => self.proposed != Some(changes),
            None => {
                self.pages().any(|(_, page)| page.read(cx).kept_whole() != Kept::All)
                    || self.opened.iter().any(|o| o.page.is_none() && o.kept() != Kept::All)
            }
        }
    }

    fn save_in_place(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        let after = if self.tree.goes_to_commits() { After::Exit } else { After::Stay };
        self.save(after, window, cx);
    }

    fn save_and_exit(&mut self, _: &SaveAndExit, window: &mut Window, cx: &mut Context<Self>) {
        self.save(After::Exit, window, cx);
    }

    /// Write the selection of every file, off the UI thread with the pages held, then go on as
    /// `after` says.
    fn save(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let changes = self.changes(window, cx);
        let mut pending = Vec::new();
        let mut dropped = Vec::new();
        for (ix, opened) in self.opened.iter().enumerate() {
            let edited = opened.page.as_ref().and_then(|page| {
                page.update(cx, |page, cx| {
                    page.set_held(true, cx);
                    page.edited(window, cx)
                })
            });
            match edited {
                Some(output) => pending.push((ix, output)),
                None if opened.kept() == Kept::Nothing => dropped.push(ix),
                None => {}
            }
        }
        let tree = Arc::clone(&self.tree);
        self.journal.cancel();
        let mut recovery = self.recovery.take();
        let writing = self.finish.begin_write();
        let task = cx.spawn_in(window, async move |this, cx| {
            let (written, recovery) = cx
                .background_spawn(async move {
                    // First, so a crash during the write loses nothing.
                    if let Some(recovery) = &mut recovery {
                        flush(recovery, &tree);
                    }
                    (writing.run(|| write(&tree, &pending, &dropped), problem_of), recovery)
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.recovery = recovery;
                this.journal_returned(cx);
                written.show(|written| this.saved(written, changes, after, window, cx));
                this.journal_after_save(window, cx);
            }));
        });
        self.saving = Some(WriteTask::new(task, cx));
    }

    fn saved(
        &mut self,
        written: Result<(), TreeError>,
        changes: u64,
        after: After,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.saving = None;
        for (_, page) in self.pages().map(|(ix, page)| (ix, page.clone())).collect::<Vec<_>>() {
            page.update(cx, |page, cx| page.set_held(false, cx));
        }
        match (written, after) {
            (Ok(()), After::Exit) => self.end(ExitCode::Resolved, Journal::Remove, cx),
            (Ok(()), After::Stay) => {
                self.last_saved = Some(LastSaved { changes });
                self.page.update(cx, |page, cx| page.show_note(strings::saved_selection(), cx));
            }
            (Err(error), _) => {
                // OUTPUT may hold a part of this selection, so no exit may claim an earlier one.
                if error.partly_written() {
                    self.last_saved = None;
                }
                alert(&prompt::cannot_write(), &crate::error_text::describe(&error), window, cx);
            }
        }
    }

    /// End the run with `code`, once the journal is written or removed and the copies of git's
    /// versions are gone, off the UI thread.
    fn end(&mut self, code: ExitCode, journal: Journal, cx: &mut Context<Self>) {
        self.ended = true;
        self.journal.cancel();
        let mut recovery = self.recovery.take();
        if recovery.is_none() && self.tree.copies().is_none() {
            return self.finish.call(code, cx);
        }
        let (tree, finish) = (Arc::clone(&self.tree), self.finish.clone());
        cx.spawn(async move |_, cx| {
            cx.background_spawn(async move {
                if let Some(recovery) = &mut recovery {
                    match journal {
                        Journal::Remove => recovery.remove(),
                        Journal::Flush => flush(recovery, &tree),
                        Journal::Keep => {}
                    }
                }
                tree.remove_copies();
            })
            .await;
            cx.update(|cx| finish.call(code, cx));
        })
        .detach();
    }

    /// The code a close without a save ends with: none before a save that stands.
    fn saved_code(&self) -> Option<ExitCode> {
        self.last_saved.map(|_| ExitCode::Resolved)
    }

    /// Close the window, asking first when a choice would be lost (spec §6.2).
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.changed(window, cx);
        self.step(ending::close_requested(self.busy(), changed, self.saved_code()), window, cx);
    }

    fn step(&mut self, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        match next {
            Next::ConfirmClose => Self::confirm_close(window, cx),
            Next::SaveAndExit => self.save(After::Exit, window, cx),
            Next::Finish { code, journal } if !self.ended => self.end(code, journal, cx),
            Next::Finish { .. } | Next::Stay => {}
            next => tracing::error!(?next, "a close of the file list window has no such step"),
        }
    }

    fn confirm_close(window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(
            PromptLevel::Warning,
            &prompt::save_changes(),
            Some(&prompt::discard_detail()),
            &Closing::ALL.map(|answer| prompt::button(closing_label(answer))),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.ok().and_then(|answer| Closing::ALL.get(answer).copied());
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                if !this.busy() {
                    this.step(ending::close_answered(choice, this.saved_code()), window, cx);
                }
            }));
        })
        .detach();
    }
}

impl Journaled for TreeWindow {
    type Line = Step;

    fn tasks(&mut self) -> &mut JournalTasks {
        &mut self.journal
    }

    fn journal(&mut self) -> Option<(&mut Recovery<Step>, &mut JournalTasks)> {
        Some((self.recovery.as_mut()?, &mut self.journal))
    }

    fn journal_full(&mut self, cx: &mut Context<Self>) {
        self.show_journal_off(cx);
    }
}

/// The recovery journal of every file's choices (spec §6.2).
impl TreeWindow {
    /// Journal what file `ix`'s page ran since the last call.
    fn record(&mut self, ix: usize, page: &Entity<MergeWindow>, cx: &mut Context<Self>) {
        let commands = page.update(cx, |page, _| page.take_commands());
        self.record_steps(ix, commands, cx);
    }

    fn record_steps(
        &mut self,
        ix: usize,
        commands: impl IntoIterator<Item = Command>,
        cx: &mut Context<Self>,
    ) {
        let Some(recovery) = &mut self.recovery else {
            return;
        };
        let mut commands = commands.into_iter().peekable();
        if commands.peek().is_none() {
            return;
        }
        commands.for_each(|command| recovery.record(Step { entry: ix, command }));
        self.schedule_journal(cx);
    }

    fn off(&self) -> Option<Off> {
        self.recovery.as_ref().and_then(Recovery::off)
    }

    /// Say on the shown page why no journal is kept.
    fn show_journal_off(&mut self, cx: &mut Context<Self>) {
        let off = self.off();
        self.page.update(cx, |page, cx| page.set_journal_off(off, cx));
    }

    /// Off the UI thread, delete old journals, hash the trees and read the journal they name;
    /// then offer its restore.
    fn find_journal(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(locator) = self.recovery.as_ref().map(Recovery::locator) else {
            return;
        };
        let tree = Arc::clone(&self.tree);
        cx.spawn_in(window, async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    prune(locator.dir(), SystemTime::now());
                    let hashes = tree.hashes()?;
                    Ok::<_, SessionError>(locator.find_hashed(hashes, &edit_tree::start()))
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| match found {
                Ok(found) => this.hashed(found, window, cx),
                // The selection does not need a journal.
                Err(error) => tracing::warn!(%error, "cannot hash the trees; keeping no journal"),
            }));
        })
        .detach();
    }

    /// Do the offer or the restore that came during a save, unless the save ended the run.
    fn journal_after_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if let Some(found) = self.found_due.take() {
            self.hashed(found, window, cx);
        }
        if let Some((journal, hashes)) = self.restore_due.take() {
            self.restore(journal, hashes, window, cx);
        }
    }

    fn hashed(&mut self, found: FoundJournal<Step>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recovery) = &mut self.recovery else {
            // A save carries the journal and gives it back.
            self.found_due = self.saving.is_some().then_some(found);
            return;
        };
        let FoundJournal { hashes, saved } = found;
        // A save that hashed the trees itself has written the journal, unless it found one to
        // offer.
        if !recovery.hashed(hashes.clone(), edit_tree::start()) && !recovery.awaits_offer() {
            return;
        }
        let offered = recovery.offer(saved);
        self.show_journal_off(cx);
        match offered {
            Some(journal) => Self::offer_restore(journal, hashes, window, cx),
            None => self.write_journal(cx),
        }
    }

    fn offer_restore(
        journal: JournalFile<Step>,
        hashes: InputHashes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Info,
            &prompt::restore_session(),
            Some(&prompt::restore_detail()),
            &[prompt::restore(), prompt::start_over()].map(prompt::button),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let restore = answer.await == Ok(GO_AHEAD);
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                if restore {
                    this.restore(journal, hashes, window, cx);
                } else {
                    this.discard_journal(cx);
                }
            }));
        })
        .detach();
    }

    /// Replay `journal` off the UI thread, then show what it left of each file.
    fn restore(
        &mut self,
        journal: JournalFile<Step>,
        hashes: InputHashes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tree, settings) = (Arc::clone(&self.tree), self.settings.clone());
        cx.spawn_in(window, async move |this, cx| {
            let (journal, hashes, replayed) = cx
                .background_spawn(async move {
                    let replayed = replay(&tree, &journal, &hashes, &settings);
                    (journal, hashes, replayed)
                })
                .await;
            ignore_closed_view(this.update_in(cx, |this, window, cx| match replayed {
                _ if this.ended => tracing::info!("the restore came too late and is dropped"),
                _ if this.busy() => this.restore_due = Some((journal, hashes)),
                Ok(files) => this.replayed(journal, files, window, cx),
                Err(error) => {
                    tracing::warn!(%error, "cannot restore the journal");
                    alert(&prompt::cannot_restore(), &describe(&error), window, cx);
                    // It would fail the same way on the next open.
                    this.discard_journal(cx);
                }
            }));
        })
        .detach();
    }

    /// Take the files as `journal` left them, in place of every choice made since the window
    /// opened.
    fn replayed(
        &mut self,
        journal: JournalFile<Step>,
        files: Vec<(usize, Restored)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.journal.cancel();
        if let Some(recovery) = &mut self.recovery {
            recovery.restored(journal);
        }
        self.proposed = None;
        self.take_files(files, window, cx);
    }

    /// Take the `proposed` files of `--commands`. The journal takes their commands as it takes
    /// those of the user.
    fn propose(
        &mut self,
        proposed: Vec<(usize, (Restored, Vec<Command>))>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.proposed = Some(proposed.iter().map(|(_, (_, commands))| commands.len() as u64).sum());
        let mut files = Vec::with_capacity(proposed.len());
        for (ix, (restored, commands)) in proposed {
            self.record_steps(ix, commands, cx);
            files.push((ix, restored));
        }
        self.take_files(files, window, cx);
    }

    /// Show each file as `files` has it, and every other file with its change kept.
    fn take_files(
        &mut self,
        files: Vec<(usize, Restored)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.loading = None;
        // It stays in the panes until the restored one is ready, and its changes would be lost.
        self.page.update(cx, |page, cx| page.set_held(true, cx));
        self.opened.iter_mut().for_each(|opened| *opened = Opened::default());
        let mut kept = vec![Kept::All; self.opened.len()];
        for (ix, restored) in files {
            match restored {
                Restored::Taken(taken) => {
                    self.opened[ix].taken = taken;
                    kept[ix] = self.opened[ix].kept();
                }
                Restored::Edited(content) => {
                    let (tree, files) = (&self.tree, &self.files);
                    let page = build_page(
                        tree,
                        ix,
                        *content,
                        &self.settings,
                        files,
                        &self.fit,
                        &self.finish,
                        window,
                        cx,
                    );
                    kept[ix] = page.read(cx).kept_whole();
                    self.opened[ix].page = Some(page);
                }
            }
        }
        self.files.update(cx, |files, cx| {
            for (ix, kept) in kept.into_iter().enumerate() {
                files.set_kept(ix, kept, cx);
            }
        });
        self.show(self.shown, Arrive::First, window, cx);
    }
}

/// Each file `journal` has a step for, after its steps.
fn replay(
    tree: &Tree,
    journal: &JournalFile<Step>,
    hashes: &InputHashes,
    settings: &WindowSettings,
) -> Result<Vec<(usize, Restored)>, PageError> {
    let files = tree.commands(journal, hashes)?.into_iter();
    files.map(|(ix, commands)| Ok((ix, restored(tree, ix, commands, settings)?))).collect()
}

/// Write the journal on this thread, hashing the trees if they are still hashing.
fn flush(recovery: &mut Recovery<Step>, tree: &Tree) {
    if recovery.path().is_some() {
        return recovery.flush_hashed();
    }
    match tree.hashes() {
        Ok(hashes) => recovery.flush(|| hashes, edit_tree::start()),
        Err(error) => tracing::warn!(%error, "cannot hash the trees for the journal"),
    }
}

/// The side a press on a file's mark takes: the change is dropped once it is kept whole.
fn other(kept: Kept) -> usize {
    if kept == Kept::All { LEFT } else { RIGHT }
}

/// `error` in the run's language. Pane counts and refused commands mark a bug, and stay
/// English.
fn describe(error: &PageError) -> String {
    match error {
        PageError::Session(error) => crate::error_text::describe(error),
        PageError::Restore(error) => crate::error_text::describe(error),
        PageError::Command(_) | PageError::Panes(_) => error.to_string(),
    }
}

#[expect(clippy::too_many_arguments, reason = "the window's fields, before the window stands")]
fn build_page(
    tree: &Tree,
    ix: usize,
    content: PageContent,
    settings: &WindowSettings,
    files: &Entity<FileList>,
    fit: &Fit,
    finish: &Finish,
    window: &mut Window,
    cx: &mut Context<TreeWindow>,
) -> Entity<MergeWindow> {
    let entry = &tree.entries()[ix];
    let settings = page_settings(tree, ix, content.document(), settings);
    let frame = PageFrame {
        sidebar: files.clone().into(),
        fit: fit.clone(),
        finish: finish.clone(),
        versions: entry.whole().then(|| entry.versions().clone()),
    };
    cx.new(|cx| MergeWindow::page(content, &settings, frame, window, cx))
}

/// Make OUTPUT the selection: what each page holds, `dropped` as before the change, and the
/// rest as after it.
fn write(
    tree: &Tree,
    pages: &[(usize, PendingOutput)],
    dropped: &[usize],
) -> Result<(), TreeError> {
    let edited = pages.iter().map(|(ix, pending)| {
        let encoded = pending.encode().map_err(|source| SessionError::Encode {
            path: tree.entries()[*ix].path().to_owned(),
            source,
        })?;
        Ok((*ix, Chosen::Edited(encoded)))
    });
    let dropped = dropped.iter().map(|&ix| Ok((ix, Chosen::Side(LEFT))));
    let chosen: BTreeMap<usize, Chosen> =
        edited.chain(dropped).collect::<Result<_, SessionError>>()?;
    tree.write(&chosen)
}

impl Render for TreeWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::next_file))
            .on_action(cx.listener(Self::previous_file))
            .on_action(cx.listener(Self::go_to_file_list))
            .on_action(cx.listener(Self::save_in_place))
            .on_action(cx.listener(Self::save_and_exit))
            .on_action(cx.listener(Self::cancel))
            .child(self.page.clone())
    }
}
