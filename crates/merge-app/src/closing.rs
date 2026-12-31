//! The close of a window: by its close button, by the application that holds it
//! ([`request_close`]), or by a removal that asks nothing.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::task::Poll;

use async_channel::{Receiver, Sender};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Global, Task, Window, WindowId};

use crate::error_text::describe;
use crate::{ExitCode, Finish, ProblemFn, tool_window};

/// Tells whether the window may close now.
type CloseFn = dyn Fn(&mut Window, &mut App) -> bool;

/// What the close button of each open window does. GPUI gives the application no way to press
/// that button.
#[derive(Default)]
struct CloseRequests(HashMap<WindowId, Rc<CloseFn>>);

impl Global for CloseRequests {}

/// Let `close` decide whether `window` closes, for its close button and for
/// [`request_close`]. It replaces the last one of the window.
pub(crate) fn on_close(
    window: &Window,
    cx: &mut App,
    close: impl Fn(&mut Window, &mut App) -> bool + 'static,
) {
    let close: Rc<CloseFn> = Rc::new(close);
    let open: Vec<WindowId> = cx.windows().iter().map(AnyWindowHandle::window_id).collect();
    let requests = &mut cx.default_global::<CloseRequests>().0;
    requests.retain(|id, _| open.contains(id));
    requests.insert(window.window_handle().window_id(), Rc::clone(&close));
    window.on_window_should_close(cx, move |window, cx| close(window, cx));
}

/// Do what the close button of `window` does: the window can ask about unsaved work, or bring
/// forward a window that it opened, and stay open. False, and nothing occurs, when `window` is
/// not a window of triad, is closed, or is in an update now.
pub fn request_close(window: AnyWindowHandle, cx: &mut App) -> bool {
    let close = cx
        .try_global::<CloseRequests>()
        .and_then(|requests| requests.0.get(&window.window_id()).cloned());
    let Some(close) = close else { return false };
    window
        .update(cx, |_, window, cx| {
            if close(window, cx) {
                window.remove_window();
            }
        })
        .is_ok()
}

/// Run `removed` once `window` closes for any reason, after the update that closed it.
pub(crate) fn on_removed(
    window: AnyWindowHandle,
    cx: &mut App,
    removed: impl FnOnce(&mut App) + 'static,
) {
    let watch = Rc::new(RefCell::new(None));
    let (own, mut removed) = (Rc::clone(&watch), Some(removed));
    let subscription = cx.on_window_closed(move |cx, closed| {
        if closed != window.window_id() {
            return;
        }
        if let Some(removed) = removed.take() {
            let own = Rc::clone(&own);
            cx.defer(move |cx| {
                drop(own.take());
                removed(cx);
            });
        }
    });
    *watch.borrow_mut() = Some(subscription);
}

/// The part of a [`Finish`] that its clones share: its window, and the windows that open from
/// that window. A window is here from the request to open it, so a removal at any time finds it.
#[derive(Default)]
pub(crate) struct Life {
    parent: Option<Rc<Life>>,
    /// Takes the problems of the window.
    problem: Option<Rc<ProblemFn>>,
    window: Cell<Option<AnyWindowHandle>>,
    pending: Pending,
    /// The writes of this window.
    writes: Writes,
    /// The writes of the windows below this one, which can go before their writes end.
    writes_below: Writes,
    /// Each closes when the window goes.
    gone: RefCell<Vec<Sender<()>>>,
    children: RefCell<Vec<Weak<Life>>>,
    /// The window gave an end code.
    ended: Cell<bool>,
    /// The window is gone, so no window can open from it and no other end can follow.
    over: Cell<bool>,
    /// The problems that an open alert or card shows to the user.
    shown: RefCell<Vec<String>>,
    early: Cell<Early>,
}

/// Writes that run or wait to run. Each channel closes at the end of its write.
#[derive(Default)]
struct Writes(RefCell<Vec<Receiver<()>>>);

impl Writes {
    fn add(&self, ended: Receiver<()>) {
        let mut writes = self.0.borrow_mut();
        writes.retain(|write| !write.is_closed());
        writes.push(ended);
    }

    fn running(&self) -> Option<Receiver<()>> {
        self.0.borrow().iter().find(|write| !write.is_closed()).cloned()
    }
}

/// The windows on their way and the writes of a request, which all its [`Life`]s share. The end
/// of the request waits until each channel closes. A channel gives the problems that no window
/// shows.
#[derive(Clone, Default)]
struct Pending(Rc<RefCell<Vec<Receiver<String>>>>);

impl Pending {
    fn add(&self) -> Sender<String> {
        let (pending, done) = async_channel::unbounded();
        let mut all = self.0.borrow_mut();
        all.retain(|done| !is_done(done));
        all.push(done);
        pending
    }

    fn next(&self) -> Option<Receiver<String>> {
        let mut all = self.0.borrow_mut();
        all.retain(|done| !is_done(done));
        all.pop()
    }
}

fn is_done(pending: &Receiver<String>) -> bool {
    pending.is_closed() && pending.is_empty()
}

/// A job that can write to files or to the repository. The end of the request waits for it.
pub(crate) struct Writing {
    problems: Sender<String>,
    /// Closes the channel in each [`Writes`] at its drop.
    _running: Sender<()>,
}

impl Writing {
    /// Run `job`. `problems` gives why it failed, for the opener if the window closes before it
    /// takes the result.
    pub(crate) fn run<T>(
        self,
        job: impl FnOnce() -> T,
        problems: impl FnOnce(&T) -> Vec<String>,
    ) -> Written<T> {
        let result = job();
        let problems = problems(&result);
        Written { result: Some(result), problems, writing: self }
    }

    /// End without a write, for the reason `problem`.
    pub(crate) fn refuse(self, problem: String) {
        drop(self.run(|| (), |()| vec![problem]));
    }
}

/// The result of a [`Writing`]. The end of the request waits for its drop.
pub(crate) struct Written<T> {
    result: Option<T>,
    problems: Vec<String>,
    writing: Writing,
}

impl<T> Written<T> {
    /// Let the open window of the job take the result, and show its problems.
    pub(crate) fn show<R>(mut self, take: impl FnOnce(T) -> R) -> Option<R> {
        self.problems.clear();
        self.result.take().map(take)
    }
}

impl<T> Drop for Written<T> {
    fn drop(&mut self) {
        for problem in self.problems.drain(..) {
            if let Err(error) = self.writing.problems.try_send(problem) {
                tracing::error!("{}", error.into_inner());
            }
        }
    }
}

/// The task of a view that writes. The view can go before the task ends, so a drop of this
/// value does not stop the task.
pub(crate) struct WriteTask(Receiver<()>);

impl WriteTask {
    pub(crate) fn new(task: Task<()>, cx: &App) -> Self {
        let (running, done) = async_channel::bounded(1);
        cx.spawn(async move |_| {
            task.await;
            drop(running);
        })
        .detach();
        Self(done)
    }

    /// Wait until the task ends.
    pub(crate) async fn done(self) {
        // No message comes: the end of the task closes the channel.
        let _ = self.0.recv().await;
    }
}

/// The problem of a failed `result`, for [`Writing::run`].
pub(crate) fn problem_of<T, E: std::error::Error + 'static>(result: &Result<T, E>) -> Vec<String> {
    result.as_ref().err().map(|error| describe(error)).into_iter().collect()
}

/// What becomes of an end that comes before the parent knows the window.
#[derive(Clone, Copy, Default)]
enum Early {
    /// The end goes to the parent immediately.
    #[default]
    Deliver,
    /// The parent waits for the window, so the end waits too.
    Wait(Option<ExitCode>),
}

impl Life {
    pub(crate) fn with_problems(problem: Rc<ProblemFn>) -> Rc<Self> {
        Rc::new(Self { problem: Some(problem), ..Self::default() })
    }

    fn child(parent: &Rc<Self>) -> Rc<Self> {
        Rc::new(Self {
            parent: Some(Rc::clone(parent)),
            problem: parent.problem.clone(),
            pending: parent.pending.clone(),
            ..Self::default()
        })
    }

    /// Give a problem to the opener of the run.
    pub(crate) fn problem(&self, text: &str) {
        if let Some(problem) = &self.problem {
            problem(text);
        } else {
            tracing::error!("{text}");
        }
    }

    fn tell_shown(&self) {
        for text in self.shown.take() {
            self.problem(&text);
        }
    }

    /// Whether this window, or one that it opened from, is gone.
    fn is_over(&self) -> bool {
        self.over.get() || self.parent.as_ref().is_some_and(|parent| parent.is_over())
    }

    /// No window can open from this one, and no other end can follow.
    fn set_over(&self) {
        self.over.set(true);
        self.gone.take();
    }

    fn begin_write(&self) -> Writing {
        let (running, ended) = async_channel::bounded(1);
        let above = std::iter::successors(self.parent.as_ref(), |life| life.parent.as_ref());
        above.for_each(|life| life.writes_below.add(ended.clone()));
        self.writes.add(ended);
        Writing { problems: self.pending.add(), _running: running }
    }

    /// A write that the end of this window waits for, because the window that opened it then
    /// reads the files again. An open window ends its own writes before it gives an end.
    fn running_write(&self) -> Option<Receiver<()>> {
        let own = self.over.get().then(|| self.writes.running()).flatten();
        own.or_else(|| self.writes_below.running())
    }

    /// Close the windows that opened from this one, the last ones first. They give no end,
    /// because the window that takes it goes too. A window on its way closes as soon as it
    /// opens.
    fn close_children(&self, cx: &mut App) {
        for child in self.children.take().iter().filter_map(Weak::upgrade) {
            child.close(cx);
        }
    }

    fn close(&self, cx: &mut App) {
        self.set_over();
        self.close_children(cx);
        self.tell_shown();
        if let Some(window) = self.window.take() {
            tool_window::remove(window, cx);
        }
    }
}

impl Finish {
    /// The end of a window that this one's window opens: `ended` takes its code, and its
    /// problems go where this one's go. `ended` runs after the writes of the windows that are
    /// gone, and not at all if this one's window goes before them.
    pub(crate) fn for_child(&self, ended: impl Fn(ExitCode, &mut App) + 'static) -> Self {
        let life = Life::child(&self.life);
        let (own, parent, ended) = (Rc::clone(&life), Rc::clone(&self.life), Rc::new(ended));
        let end = move |code, cx: &mut App| {
            let Some(first) = own.running_write() else {
                return ended(code, cx);
            };
            let (own, parent, ended) = (Rc::clone(&own), Rc::clone(&parent), Rc::clone(&ended));
            cx.spawn(async move |cx| {
                let mut next = Some(first);
                while let Some(write) = next {
                    // No message comes: the end of the write closes the channel.
                    let _ = write.recv().await;
                    next = own.running_write();
                }
                cx.update(|cx| {
                    if !parent.is_over() {
                        ended(code, cx);
                    }
                });
            })
            .detach();
        };
        Self { end: Rc::new(end), life }
    }

    /// [`Self::for_child`] for a parent that keeps the window. An end waits until
    /// [`Self::received`], so the parent always knows the window that ends.
    pub(crate) fn for_kept_child(&self, ended: impl Fn(ExitCode, &mut App) + 'static) -> Self {
        let finish = self.for_child(ended);
        finish.life.early.set(Early::Wait(None));
        finish
    }

    /// The parent has the window, or knows that none opened: let the end reach it.
    pub(crate) fn received(&self, cx: &mut App) {
        if let Early::Wait(Some(code)) = self.life.early.take() {
            (self.end)(code, cx);
        }
    }

    /// This end for a window that must close first, with the windows that opened from it.
    pub(crate) fn closing(self) -> Self {
        let life = Life::child(&self.life);
        let own = Rc::clone(&life);
        let end = move |code, cx: &mut App| {
            let (own, outer) = (Rc::clone(&own), self.clone());
            // The finishing window is still borrowed; close it once that ends.
            cx.defer(move |cx| {
                own.close(cx);
                outer.call_after_pending(code, cx);
            });
        };
        Self { end: Rc::new(end), life }
    }

    /// Whether the window that asks for another one is gone.
    pub(crate) fn is_over(&self) -> bool {
        self.life.is_over()
    }

    /// A window of this end is on its way. The caller drops the sender when the open is done.
    pub(crate) fn begin_open(&self) -> Sender<String> {
        if let Some(parent) = &self.life.parent {
            let mut children = parent.children.borrow_mut();
            children.retain(|child| child.strong_count() > 0);
            children.push(Rc::downgrade(&self.life));
        }
        self.life.pending.add()
    }

    /// A job of this window starts or waits to start, and can write.
    pub(crate) fn begin_write(&self) -> Writing {
        self.life.begin_write()
    }

    /// Wait for `answer`, which the user gives in the window. None when the window goes first.
    /// An answer from before the removal counts.
    pub(crate) async fn answered<T>(&self, answer: impl Future<Output = T>) -> Option<T> {
        let (gone, removal) = async_channel::bounded::<()>(1);
        if !self.is_over() {
            self.life.gone.borrow_mut().push(gone);
        }
        let (mut answer, mut removal) = (pin!(answer), pin!(removal.recv()));
        poll_fn(|cx| match answer.as_mut().poll(cx) {
            Poll::Ready(answer) => Poll::Ready(Some(answer)),
            Poll::Pending => removal.as_mut().poll(cx).map(|_| None),
        })
        .await
    }

    /// Run `job`, which writes, off the UI thread. `problems` is as for [`Writing::run`].
    /// None, and the job does not run, after the window is gone: its view can live on and ask
    /// for a job.
    pub(crate) fn write_repository<T: Send + 'static>(
        &self,
        cx: &App,
        job: impl FnOnce() -> T + Send + 'static,
        problems: impl FnOnce(&T) -> Vec<String> + Send + 'static,
    ) -> Option<Task<Written<T>>> {
        if self.is_over() {
            return None;
        }
        let writing = self.begin_write();
        Some(cx.background_spawn(async move { writing.run(job, problems) }))
    }

    /// Run `job` off the UI thread, as [`Self::write_repository`] does. It reads a repository,
    /// and jj can record the working copy first, so the end of the request waits for it.
    pub(crate) fn read_repository<T: Send + 'static>(
        &self,
        cx: &App,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Option<Task<T>> {
        if self.is_over() {
            return None;
        }
        let writing = self.begin_write();
        Some(cx.background_spawn(async move {
            let _writing = writing;
            job()
        }))
    }

    /// Close the windows of this end and give no code, unless the caller sends a message on
    /// the channel before it drops the sender.
    pub fn close_unless_claimed(&self, cx: &mut App) -> Sender<()> {
        let (claim, claimed) = async_channel::bounded(1);
        let life = Rc::clone(&self.life);
        cx.spawn(async move |cx| {
            if claimed.recv().await.is_err() {
                cx.update(|cx| life.close(cx));
            }
        })
        .detach();
        claim
    }

    /// [`Self::call`] when no window is on its way and no write runs.
    fn call_after_pending(self, code: ExitCode, cx: &mut App) {
        let Some(first) = self.life.pending.next() else {
            return self.call(code, cx);
        };
        cx.spawn(async move |cx| {
            let mut next = Some(first);
            while let Some(pending) = next {
                while let Ok(problem) = pending.recv().await {
                    self.problem(&problem);
                }
                next = self.life.pending.next();
            }
            cx.update(|cx| self.call(code, cx));
        })
        .detach();
    }

    /// Take `window`, at its creation, as the window of this end. Its removal before the end
    /// closes the windows that opened from it, and is a cancel. It closes immediately when the
    /// window that asked for it is gone.
    pub(crate) fn own(&self, window: AnyWindowHandle, cx: &mut App) {
        if self.is_over() {
            // The window is complete after the update that creates it.
            return cx.defer(move |cx| tool_window::remove(window, cx));
        }
        self.life.window.set(Some(window));
        let finish = self.clone();
        on_removed(window, cx, move |cx| finish.removed(cx));
    }

    fn removed(&self, cx: &mut App) {
        let life = &self.life;
        if life.window.take().is_none() {
            return;
        }
        life.set_over();
        life.close_children(cx);
        life.tell_shown();
        if !life.ended.get() {
            self.deliver(ExitCode::Cancelled, cx);
        }
    }

    /// End the window with `code`. An end after the removal of the window has no effect.
    pub(crate) fn call(&self, code: ExitCode, cx: &mut App) {
        if !self.life.over.get() {
            self.life.ended.set(true);
            self.life.tell_shown();
            self.deliver(code, cx);
        }
    }

    fn deliver(&self, code: ExitCode, cx: &mut App) {
        match self.life.early.get() {
            Early::Deliver => (self.end)(code, cx),
            Early::Wait(_) => self.life.early.set(Early::Wait(Some(code))),
        }
    }

    /// Let the window close before the end, which another window now gives.
    pub(crate) fn leave_window(&self) {
        self.life.window.set(None);
    }

    /// An alert shows `text`. If the window closes before the answer, the opener gets it.
    pub(crate) fn problem_shown(&self, text: &str) {
        self.life.shown.borrow_mut().push(text.to_owned());
    }

    /// The user answered the alert of [`Self::problem_shown`]. True when the opener does not
    /// have the problem.
    pub(crate) fn problem_answered(&self, text: &str) -> bool {
        let mut shown = self.life.shown.borrow_mut();
        let found = shown.iter().position(|held| held == text);
        found.map(|index| shown.remove(index)).is_some()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn a_job_that_a_closed_window_asks_for_is_refused(cx: &mut TestAppContext) {
        let refused = || -> Result<(), std::io::Error> { panic!("the job runs") };
        cx.update(|cx| {
            let window = Finish::new(|_, _| {});
            let child = window.for_child(|_, _| {});
            assert!(window.read_repository(cx, || ()).is_some());
            assert!(
                window.write_repository(cx, || Ok::<_, std::io::Error>(()), problem_of).is_some()
            );
            window.life.close(cx);
            for finish in [window, child] {
                assert!(finish.read_repository(cx, refused).is_none());
                assert!(finish.write_repository(cx, refused, problem_of).is_none());
            }
        });
        cx.run_until_parked();
    }
}
