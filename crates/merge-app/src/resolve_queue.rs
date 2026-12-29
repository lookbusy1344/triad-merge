//! `resolve` without a path: each conflicted file opens in turn (spec §7.4).
//!
//! Each save moves on to the next conflicted file not yet opened, listed afresh after the
//! save. Cancel or an error ends the run with its code; the last save ends it with 0 when
//! every file resolved, else 1.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::{AnyWindowHandle, App};
use merge_core::document::{MergeDocument, MergeOptions};
use merge_session::repository::{Discovery, Handoff, RunRepository};
use merge_session::resolve::Snapshot;
use merge_session::resolve::{Destination, Opened};

use crate::window::{OpenError, OriginLookup, WindowSettings};
use crate::{ExitCode, Finish, closing, strings, tool_window};

/// The run's state between windows.
pub struct Queue {
    finder: Finder,
    settings: WindowSettings,
    finish: Finish,
    /// Whether a file was saved with conflict markers.
    unresolved: bool,
    /// The merge window of the last file. After its save it stays open and takes no command
    /// until the next file's window opens: GPUI quits a Linux or Windows application at the
    /// close of its last window.
    window: Option<AnyWindowHandle>,
    /// The run ended, so no other file opens.
    ended: bool,
}

/// Why a file in the queue did not open.
#[derive(Debug, thiserror::Error)]
pub enum QueueError {
    #[error(transparent)]
    Session(#[from] merge_session::SessionError),
    #[error(transparent)]
    Resolve(#[from] merge_session::resolve::ResolveError),
    #[error(transparent)]
    Labels(#[from] merge_core::document::LabelCountError),
    #[error(transparent)]
    Open(#[from] OpenError),
}

impl Queue {
    /// A queue of the conflicted files of the repository at `cwd`, found through
    /// `discovery`, opened with `options` and `settings`, ending with `finish`.
    #[must_use]
    pub fn new(
        cwd: PathBuf,
        discovery: Discovery,
        options: MergeOptions,
        settings: WindowSettings,
        finish: Finish,
    ) -> Self {
        Self {
            finder: Finder { cwd, discovery, options, opened: Vec::new() },
            settings,
            finish,
            unresolved: false,
            window: None,
            ended: false,
        }
    }

    /// The code the run ends with after its last save.
    fn code(&self) -> ExitCode {
        if self.unresolved { ExitCode::Conflicts } else { ExitCode::Resolved }
    }
}

/// What finding and loading the next file needs, off the UI thread.
#[derive(Clone)]
struct Finder {
    cwd: PathBuf,
    discovery: Discovery,
    options: MergeOptions,
    /// The working-tree files opened or refused so far.
    opened: Vec<PathBuf>,
}

/// The next file, loaded, with the repository its window reads origins from.
struct Next {
    file: PathBuf,
    opened: Opened,
    repo: RunRepository,
}

/// What a search for the next file found.
struct Found {
    /// The files `resolve` refused on the way, each with why, in the order met.
    refused: Vec<(PathBuf, QueueError)>,
    /// The file to open; none when every conflicted file has been opened or refused.
    next: Result<Option<Next>, QueueError>,
}

impl Finder {
    /// The repository holding the run's working directory.
    fn repository(&self) -> RunRepository {
        self.discovery.find([self.cwd.as_path()])
    }

    /// The next conflicted file not yet opened, in path order, listed in `repo`.
    fn next(&self, repo: &mut RunRepository) -> Result<Option<PathBuf>, QueueError> {
        let listed = merge_session::resolve::conflicted(repo)?;
        Ok(listed
            .paths
            .iter()
            .map(|path| listed.root.join(path).into_std_path_buf())
            .find(|file| !self.opened.contains(file)))
    }

    /// List and load the next conflicted file, skipping each one `resolve` refuses. One
    /// repository per file: it lists the conflicts, loads the file and finds its origins.
    /// Each file is listed afresh, after the save before it, and loads at the list's snapshot
    /// ([`Snapshot::Taken`]). Blocks on the repository.
    fn find(mut self) -> Found {
        let mut refused = Vec::new();
        loop {
            let mut repo = self.repository();
            let file = match self.next(&mut repo) {
                Ok(Some(file)) => file,
                Ok(None) => return Found { refused, next: Ok(None) },
                Err(error) => return Found { refused, next: Err(error) },
            };
            self.opened.push(file.clone());
            let loaded = merge_session::resolve::load(&mut repo, &self.cwd, &file, Snapshot::Taken)
                .map_err(QueueError::from)
                .and_then(|loaded| Ok(loaded.open(self.options.clone())?));
            match loaded {
                Ok(opened) => {
                    return Found { refused, next: Ok(Some(Next { file, opened, repo })) };
                }
                Err(QueueError::Resolve(error)) if error.is_refusal() => {
                    refused.push((file, QueueError::Resolve(error)));
                }
                Err(error) => return Found { refused, next: Err(error) },
            }
        }
    }
}

/// Open the first file. The end of its window opens the next.
pub fn start(queue: Queue, cx: &mut App) {
    advance(&Rc::new(RefCell::new(queue)), cx);
}

/// The [`Finish`] of each window of `queue`, whose problems go to the opener of the run.
fn finish(queue: &Rc<RefCell<Queue>>) -> Finish {
    let run = queue.borrow().finish.clone();
    let queue = Rc::clone(queue);
    run.for_child(move |code, cx| {
        let queue = Rc::clone(&queue);
        // The finishing window is still borrowed; close it once that ends.
        cx.defer(move |cx| saved(&queue, code, cx));
    })
}

/// The window of `opened`, run from `cwd`: titled by its path, saving to its working-tree
/// file, or for a conflict in a jj commit into the commit, journalled under the path's
/// name, and with its terms' origins, read from `repo`. The terms follow the commits a merge
/// the VCS stopped on names (spec §7.3), so the merge's lookup finds them.
#[must_use]
pub fn window_settings(
    opened: Opened,
    cwd: &Path,
    repo: RunRepository,
    base: WindowSettings,
) -> (MergeDocument, WindowSettings) {
    let (file, journal_name) = match &opened.destination {
        Destination::File { path, .. } => (path.clone(), base.journal_name),
        Destination::Selection(target) => (target.output().to_owned(), base.journal_name),
        Destination::Commit(commit) => (commit.worktree_file(), Some(commit.worktree_file())),
    };
    let shown = strings::shown_path(opened.path.as_str()).into_owned();
    let title = opened.path.into_string();
    let settings = WindowSettings {
        repo: opened.repo,
        origins: Some(OriginLookup {
            output: file,
            title: Some(title),
            cwd: cwd.to_owned(),
            sides: None,
            repo: Handoff::new(repo),
        }),
        title: Some(shown),
        destination: Some(opened.destination),
        parents: opened.parents,
        journal_name,
        ..base
    };
    (opened.doc, settings)
}

/// A window finished with `code`: open the next file or end the run, which closes the window.
fn saved(queue: &Rc<RefCell<Queue>>, code: ExitCode, cx: &mut App) {
    match code {
        ExitCode::Cancelled | ExitCode::Error => return end(queue, code, cx),
        ExitCode::Conflicts => queue.borrow_mut().unresolved = true,
        ExitCode::Resolved => {}
    }
    advance(queue, cx);
}

/// Find and load the next conflicted file off the UI thread, then open its window; end the
/// run when none is left.
fn advance(queue: &Rc<RefCell<Queue>>, cx: &mut App) {
    let finder = queue.borrow().finder.clone();
    let Some(found) = queue.borrow().finish.read_repository(cx, move || finder.find()) else {
        return;
    };
    let queue = Rc::clone(queue);
    cx.spawn(async move |cx| {
        let found = found.await;
        cx.update(|cx| arrived(&queue, found, cx));
    })
    .detach();
}

/// Report the files refused on the way, then open the one found, or end the run.
fn arrived(queue: &Rc<RefCell<Queue>>, found: Found, cx: &mut App) {
    if queue.borrow().ended {
        return;
    }
    let outer = queue.borrow().finish.clone();
    let report = move |error: &QueueError| outer.problem(&error.to_string());
    for (file, error) in &found.refused {
        report(error);
        let mut state = queue.borrow_mut();
        state.finder.opened.push(file.clone());
        state.unresolved = true;
    }
    let next = match found.next {
        Ok(Some(next)) => next,
        Ok(None) => {
            let code = queue.borrow().code();
            return end(queue, code, cx);
        }
        Err(error) => {
            report(&error);
            return end(queue, ExitCode::Error, cx);
        }
    };
    let state = queue.borrow();
    let (doc, settings) =
        window_settings(next.opened, &state.finder.cwd, next.repo, state.settings.clone());
    drop(state);
    queue.borrow_mut().finder.opened.push(next.file);
    let opening = crate::window::open(doc, settings, finish(queue), cx);
    let queue = Rc::clone(queue);
    cx.spawn(async move |cx| {
        let opened = opening.await;
        cx.update(|cx| match opened {
            Ok((window, _)) if queue.borrow().ended => tool_window::remove(window, cx),
            Ok((window, _)) => {
                let watched = Rc::clone(&queue);
                closing::on_removed(window, cx, move |cx| {
                    let removed = watched.borrow().window == Some(window);
                    if removed {
                        end(&watched, ExitCode::Cancelled, cx);
                    }
                });
                let finished = queue.borrow_mut().window.replace(window);
                if let Some(finished) = finished {
                    tool_window::remove(finished, cx);
                }
            }
            Err(error) => {
                report(&QueueError::from(error));
                end(&queue, ExitCode::Error, cx);
            }
        });
    })
    .detach();
}

/// Close the last window and end the run with `code`, one time. The callback runs with the queue
/// unborrowed, so it may use it.
fn end(queue: &Rc<RefCell<Queue>>, code: ExitCode, cx: &mut App) {
    if std::mem::replace(&mut queue.borrow_mut().ended, true) {
        return;
    }
    let finished = queue.borrow_mut().window.take();
    if let Some(window) = finished {
        tool_window::remove(window, cx);
    }
    let finish = queue.borrow().finish.clone();
    finish.call(code, cx);
}

#[cfg(test)]
mod tests {
    use std::rc::Weak;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn the_exit_callback_may_borrow_the_queue(cx: &mut TestAppContext) {
        let this: Rc<RefCell<Weak<RefCell<Queue>>>> = Rc::default();
        let exits: Rc<RefCell<Vec<ExitCode>>> = Rc::default();
        let (slot, record) = (Rc::clone(&this), Rc::clone(&exits));
        let queue = Rc::new(RefCell::new(Queue::new(
            PathBuf::new(),
            Discovery::default(),
            MergeOptions::default(),
            WindowSettings::default(),
            Finish::new(move |code, _| {
                let queue = slot.borrow().upgrade().expect("the test holds the queue");
                queue.borrow_mut().unresolved = true;
                record.borrow_mut().push(code);
            }),
        )));
        *this.borrow_mut() = Rc::downgrade(&queue);

        cx.update(|cx| end(&queue, ExitCode::Cancelled, cx));

        assert_eq!(*exits.borrow(), vec![ExitCode::Cancelled]);
        assert!(queue.borrow().unresolved, "the callback's write lands");
    }
}
