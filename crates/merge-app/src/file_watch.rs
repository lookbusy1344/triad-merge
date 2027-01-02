//! Watches files for changes another program makes (spec §6.1, §6.3). The diff window watches
//! both its files; the merge window watches OUTPUT.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_channel::Receiver;
use gpui_kit::{AppContext as _, Context, SharedString, Task, Window};

use crate::strings;

/// How long the watcher waits after a change on disk for the events that follow it.
pub(crate) const DISK_SETTLE: Duration = Duration::from_millis(100);
/// Bound link traversal, including a cycle whose spelling changes at each step.
const MAX_LINKS: usize = 40;

/// The task that starts the watcher on the files' directories and passes its events on.
/// The watcher lives as long as the task.
pub(crate) struct Watch {
    _events: Task<()>,
    _failures: Task<()>,
}

/// Watch the files `paths` names, through their directories: editors save by writing a new
/// file and renaming it over the old one, which a watch on the file itself would lose. Once
/// changes settle for [`DISK_SETTLE`], `changed` hears of each changed file once, by its
/// index in `paths`, in index order. It also hears of each regular file once as the watch
/// starts, because a file can change after the window read it. Starting a platform watch can
/// take seconds (`FSEvents` on macOS), so it starts off the UI thread. `health` hears why
/// changes can go unseen, and `None` once the watch sees them all again.
pub(crate) fn watch<V: 'static>(
    paths: &[Option<&Path>],
    cwd: &Path,
    changed: fn(&mut V, usize, &mut Window, &mut Context<V>),
    health: fn(&mut V, Option<SharedString>, &mut Context<V>),
    window: &mut Window,
    cx: &mut Context<V>,
) -> Watch {
    let (sender, receiver) = async_channel::unbounded::<usize>();
    let (health_sender, health_receiver) = async_channel::unbounded::<Option<String>>();
    let count = paths.len();
    let paths: Vec<_> = paths.iter().map(|path| path.map(Path::to_path_buf)).collect();
    let cwd = cwd.to_owned();
    let (event_sender, event_receiver) =
        async_channel::unbounded::<notify::Result<notify::Event>>();
    let worker = cx.background_spawn(async move {
        let targets = Targets::new(&paths, &cwd);
        let handler = move |event| {
            // Dropping the worker closes the receiver.
            let _ = event_sender.try_send(event);
        };
        // The window may have closed; then nobody listens.
        let tell = |at| {
            let _ = sender.try_send(at);
        };
        let mut shown = None;
        let mut report = move |unseen: Vec<String>| {
            let now = (!unseen.is_empty()).then(|| unseen.join("\n"));
            if now != shown {
                tracing::warn!(unseen = now.as_deref(), "the watch of the files changed state");
                let _ = health_sender.try_send(now.clone());
                shown = now;
            }
        };
        match notify::recommended_watcher(handler) {
            Ok(watcher) => follow(watcher, targets, event_receiver, tell, report).await,
            Err(error) => report(vec![error.to_string()]),
        }
    });
    let events = cx.spawn_in(window, async move |this, cx| {
        // The worker owns the platform watcher; closing the window cancels both.
        let _worker = worker;
        while let Ok(first) = receiver.recv().await {
            // A save gives several events; read each file once they settle.
            cx.background_executor().timer(DISK_SETTLE).await;
            let gone = this
                .update_in(cx, |this, window, cx| {
                    for at in changed_files(first, &receiver, count) {
                        changed(this, at, window, cx);
                    }
                })
                .is_err();
            if gone {
                break;
            }
        }
    });
    let failures = cx.spawn(async move |this, cx| {
        while let Ok(unseen) = health_receiver.recv().await {
            let reason = unseen.map(|unseen| strings::watch_failed(&unseen));
            if this.update(cx, |this, cx| health(this, reason, cx)).is_err() {
                break;
            }
        }
    });
    Watch { _events: events, _failures: failures }
}

/// Subscribe `watcher` to the directories of `targets` and pass its `events` on, until they end.
/// `tell` hears the index of each file to read, and `report` why changes can go unseen.
async fn follow(
    mut watcher: impl notify::Watcher,
    mut targets: Targets,
    events: Receiver<notify::Result<notify::Event>>,
    tell: impl Fn(usize),
    mut report: impl FnMut(Vec<String>),
) {
    let mut subscribed = BTreeSet::new();
    report(unseen(&targets, &update_watches(&mut watcher, &targets, &mut subscribed)));
    // No event tells of a change before the subscription.
    targets.read_again().for_each(&tell);
    while let Ok(event) = events.recv().await {
        match event {
            Ok(event) if !event.kind.is_access() => {
                let changed = targets.changed(&event.paths);
                // A replaced link may lead into another directory. Subscribe there
                // before the pane reads the new target.
                let refused = update_watches(&mut watcher, &targets, &mut subscribed);
                report(unseen(&targets, &refused));
                changed.into_iter().for_each(&tell);
            }
            Ok(_) => {}
            // The next event shows that the watcher operates again.
            Err(error) => report(vec![error.to_string()]),
        }
    }
}

/// The file names and aliases whose events reload each pane.
struct Targets {
    /// The files as the window names them, also those that the watch cannot resolve.
    given: Vec<Option<PathBuf>>,
    names: Vec<Option<PathBuf>>,
    aliases: Vec<Aliases>,
    /// Why the watch does not see a file, from its path alone.
    unresolved: Vec<String>,
}

/// A file, then each file that its links lead to.
#[derive(Default)]
struct Aliases {
    paths: Vec<PathBuf>,
    /// Why the rest of the links is not known.
    problem: Option<String>,
}

impl Targets {
    fn new(paths: &[Option<PathBuf>], cwd: &Path) -> Self {
        let mut unresolved = Vec::new();
        let names: Vec<_> = paths
            .iter()
            .map(|path| {
                let path = path.as_deref()?;
                watch_target(path, cwd).unwrap_or_else(|error| {
                    unresolved.extend(problem(path, &error));
                    None
                })
            })
            .collect();
        let aliases = names.iter().map(|name| name.as_deref().map_or_default(aliases)).collect();
        let given = paths.iter().map(|path| path.as_deref().map(|path| cwd.join(path))).collect();
        Self { given, names, aliases, unresolved }
    }

    fn changed(&mut self, paths: &[PathBuf]) -> Vec<usize> {
        let changed: Vec<_> = self
            .aliases
            .iter()
            .enumerate()
            .filter_map(|(at, aliases)| {
                aliases.paths.iter().any(|alias| paths.contains(alias)).then_some(at)
            })
            .collect();
        for &at in &changed {
            self.aliases[at] = self.names[at].as_deref().map_or_default(aliases);
        }
        changed
    }

    /// The files that can differ from what the window read before the watch started. A pipe or a
    /// device gives its bytes only one time, so it is none of them.
    fn read_again(&self) -> impl Iterator<Item = usize> {
        self.given.iter().enumerate().filter_map(|(at, path)| {
            let metadata = std::fs::metadata(path.as_deref()?);
            metadata.map_or(true, |metadata| metadata.is_file()).then_some(at)
        })
    }

    fn directories(&self) -> BTreeSet<PathBuf> {
        self.aliases
            .iter()
            .flat_map(|aliases| &aliases.paths)
            .filter_map(|path| path.parent().map(Path::to_path_buf))
            .collect()
    }
}

/// Why the watch does not see all changes: `refused`, and the paths of `targets` that do not
/// resolve. Each reason is there one time.
fn unseen(targets: &Targets, refused: &[notify::Error]) -> Vec<String> {
    let links = targets.aliases.iter().filter_map(|aliases| aliases.problem.as_ref());
    let mut unseen: Vec<String> = Vec::new();
    for reason in refused
        .iter()
        .map(ToString::to_string)
        .chain(targets.unresolved.iter().chain(links).cloned())
    {
        if !unseen.contains(&reason) {
            unseen.push(reason);
        }
    }
    unseen
}

/// The problem that `error` is for the watch of `path`; none for a missing directory, which a
/// deleted file can have.
fn problem(path: &Path, error: &std::io::Error) -> Option<String> {
    tracing::warn!(%error, path = %path.display(), "cannot resolve a watched file");
    (error.kind() != std::io::ErrorKind::NotFound).then(|| format!("{}: {error}", path.display()))
}

fn aliases(path: &Path) -> Aliases {
    let mut unknown = None;
    let mut paths = vec![path.to_owned()];
    let mut at = path.to_owned();
    for _ in 0..MAX_LINKS {
        match std::fs::symlink_metadata(&at) {
            Ok(metadata) if metadata.is_symlink() => {}
            Ok(_) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => {
                unknown = problem(&at, &error);
                break;
            }
        }
        let target = match std::fs::read_link(&at) {
            Ok(target) => target,
            Err(error) => {
                unknown = problem(&at, &error);
                break;
            }
        };
        let target = at.parent().unwrap_or(Path::new("")).join(target);
        let target = match watch_target(&target, Path::new("")) {
            Ok(Some(target)) => target,
            Ok(None) => break,
            Err(error) => {
                unknown = problem(&target, &error);
                break;
            }
        };
        if paths.contains(&target) {
            break;
        }
        at = target;
        paths.push(at.clone());
    }
    Aliases { paths, problem: unknown }
}

/// Watch the directories of `targets`, and give the error of each one that the platform refused.
fn update_watches(
    watcher: &mut impl notify::Watcher,
    targets: &Targets,
    subscribed: &mut BTreeSet<PathBuf>,
) -> Vec<notify::Error> {
    let mut refused = Vec::new();
    let wanted = targets.directories();
    for dir in &wanted {
        if subscribed.contains(dir) {
            continue;
        }
        match watcher.watch(dir, notify::RecursiveMode::NonRecursive) {
            Ok(()) => {
                subscribed.insert(dir.clone());
            }
            Err(error) => refused.push(error.add_path(dir.clone())),
        }
    }
    subscribed.retain(|dir| {
        if wanted.contains(dir) {
            return true;
        }
        match watcher.unwatch(dir) {
            Ok(()) => false,
            Err(error) => {
                // Changes there reach no pane, so nothing goes unseen.
                tracing::warn!(%error, dir = %dir.display(), "cannot stop watching a directory");
                true
            }
        }
    });
    refused
}

/// Where `path`, as given on the command line, sits for the watcher: its directory made
/// absolute and free of symlinks, as the platform's events name it. The file itself may not
/// exist: a rename may be replacing it. `None` without a file name.
fn watch_target(path: &Path, cwd: &Path) -> std::io::Result<Option<PathBuf>> {
    let absolute = cwd.join(path);
    let (Some(name), Some(dir)) = (absolute.file_name(), absolute.parent()) else {
        return Ok(None);
    };
    Ok(Some(dir.canonicalize()?.join(name)))
}

/// The file of `first` and of every event waiting in `receiver`, each once, in index order,
/// of `count` files.
fn changed_files(
    first: usize,
    receiver: &Receiver<usize>,
    count: usize,
) -> impl Iterator<Item = usize> + use<> {
    let mut changed = vec![false; count];
    let mut mark = |at: usize| {
        if let Some(slot) = changed.get_mut(at) {
            *slot = true;
        }
    };
    mark(first);
    while let Ok(at) = receiver.try_recv() {
        mark(at);
    }
    changed.into_iter().enumerate().filter_map(|(at, changed)| changed.then_some(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: usize = 2;

    fn changed(events: &[usize]) -> Vec<usize> {
        let (sender, receiver) = async_channel::unbounded();
        let (&first, rest) = events.split_first().expect("an event");
        for &at in rest {
            sender.try_send(at).expect("open channel");
        }
        let files: Vec<usize> = changed_files(first, &receiver, FILES).collect();
        assert!(receiver.is_empty(), "every waiting event is taken");
        files
    }

    #[test]
    fn repeated_events_for_one_file_read_it_once() {
        assert_eq!(changed(&[0, 0, 0]), [0]);
    }

    #[test]
    fn events_for_both_files_read_each_once_in_order() {
        assert_eq!(changed(&[1, 0, 1]), [0, 1]);
    }

    #[test]
    fn one_event_reads_its_file_alone() {
        assert_eq!(changed(&[1]), [1]);
    }

    /// A platform watcher that notes each subscription.
    struct Platform(async_channel::Sender<Step>);

    #[derive(Debug, PartialEq, Eq)]
    enum Step {
        Subscribed(PathBuf),
        Told(usize),
    }

    impl notify::Watcher for Platform {
        fn new<F: notify::EventHandler>(_: F, _: notify::Config) -> notify::Result<Self> {
            panic!("the test makes the watcher")
        }

        fn watch(&mut self, path: &Path, _: notify::RecursiveMode) -> notify::Result<()> {
            self.0.try_send(Step::Subscribed(path.to_owned())).expect("open channel");
            Ok(())
        }

        fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
            Ok(())
        }

        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// The steps of a watch of `paths` that hears no event.
    fn start(cx: &gpui_kit::TestAppContext, paths: &[Option<PathBuf>]) -> Vec<Step> {
        let (sender, steps) = async_channel::unbounded();
        let (_, no_events) = async_channel::bounded(1);
        let tell = {
            let sender = sender.clone();
            move |at| sender.try_send(Step::Told(at)).expect("open channel")
        };
        let report = |unseen| assert_eq!(unseen, Vec::<String>::new());
        let targets = Targets::new(paths, Path::new(""));
        let follow = follow(Platform(sender), targets, no_events, tell, report);
        cx.foreground_executor().block_test(follow);
        std::iter::from_fn(|| steps.try_recv().ok()).collect()
    }

    /// A file can change after the window read it and before the subscription.
    #[gpui_kit::test]
    fn the_watch_tells_of_each_file_once_after_it_subscribes(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("file");
        std::fs::write(&file, "a").expect("the file writes");
        let deleted = dir.path().join("deleted");
        assert_eq!(
            start(cx, &[Some(file), None, Some(deleted)]),
            [Step::Subscribed(canonical(&dir)), Step::Told(0), Step::Told(2)]
        );
    }

    /// The pane then shows why it keeps its text.
    #[gpui_kit::test]
    fn the_start_of_the_watch_tells_of_a_file_whose_directory_is_gone(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(start(cx, &[Some(dir.path().join("gone").join("file"))]), [Step::Told(0)]);
    }

    /// `/dev/null` stands for a pipe, which gives its bytes only one time.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn the_start_of_the_watch_tells_of_no_device(cx: &mut gpui_kit::TestAppContext) {
        let paths = [Some(PathBuf::from("/dev/null"))];
        assert_eq!(start(cx, &paths), [Step::Subscribed(PathBuf::from("/dev"))]);
    }

    fn canonical(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().canonicalize().expect("the directory exists")
    }

    #[test]
    fn a_bare_name_sits_in_the_working_directory() {
        let cwd = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            watch_target(Path::new("x"), cwd.path()).expect("the directory exists"),
            Some(canonical(&cwd).join("x"))
        );
    }

    #[test]
    fn a_relative_directory_resolves_against_the_working_directory() {
        let cwd = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(cwd.path().join("sub")).expect("mkdir");
        assert_eq!(
            watch_target(Path::new("./sub/../sub/x"), cwd.path()).expect("the directory exists"),
            Some(canonical(&cwd).join("sub").join("x"))
        );
    }

    #[test]
    fn an_absolute_path_ignores_the_working_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cwd = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            watch_target(&dir.path().join("x"), cwd.path()).expect("the directory exists"),
            Some(canonical(&dir).join("x"))
        );
    }

    #[test]
    fn the_file_need_not_exist_for_a_rename_can_replace_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!dir.path().join("gone").exists());
        assert_eq!(
            watch_target(&dir.path().join("gone"), dir.path()).expect("the directory exists"),
            Some(canonical(&dir).join("gone"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_directory_resolves_to_its_target() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("real")).expect("mkdir");
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("link"))
            .expect("symlink");
        assert_eq!(
            watch_target(&dir.path().join("link").join("x"), dir.path())
                .expect("the directory exists"),
            Some(canonical(&dir).join("real").join("x"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_event_on_a_symlink_target_reloads_each_side_that_names_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonical(&dir);
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        let target = real.join("file");
        std::fs::write(&target, "old").unwrap();
        let left = root.join("left");
        let right = root.join("right");
        std::os::unix::fs::symlink("real/file", &left).unwrap();
        std::os::unix::fs::symlink(&target, &right).unwrap();
        let mut targets = Targets::new(&[Some(left.clone()), Some(right)], &root);
        assert_eq!(targets.directories(), BTreeSet::from([root.clone(), real]));
        std::fs::write(&target, "new").unwrap();
        assert_eq!(targets.changed(&[target]), [0, 1]);
        assert_eq!(targets.changed(&[left]), [0]);
    }

    #[cfg(unix)]
    #[test]
    fn retargeting_a_link_moves_the_watch_to_its_new_target() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonical(&dir);
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let old = first.join("file");
        let new = second.join("file");
        std::fs::write(&old, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        let link = root.join("link");
        std::os::unix::fs::symlink(&old, &link).unwrap();
        let mut targets = Targets::new(&[Some(link.clone())], &root);
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&new, &link).unwrap();
        assert_eq!(targets.changed(&[link]), [0]);
        assert_eq!(targets.changed(&[old]), Vec::<usize>::new());
        assert_eq!(targets.changed(&[new]), [0]);
        assert_eq!(targets.directories(), BTreeSet::from([root, second]));
    }

    /// The OS subscription boundary: records watched directories and can refuse one add.
    #[derive(Default)]
    struct PlatformWatch {
        directories: BTreeSet<PathBuf>,
        refuse: Option<PathBuf>,
        refuse_removal: Option<PathBuf>,
    }

    impl notify::Watcher for PlatformWatch {
        fn new<F: notify::EventHandler>(_: F, _: notify::Config) -> notify::Result<Self> {
            Ok(Self::default())
        }

        fn watch(&mut self, path: &Path, _: notify::RecursiveMode) -> notify::Result<()> {
            if self.refuse.as_deref() == Some(path) {
                self.refuse = None;
                return Err(notify::Error::generic("subscription refused"));
            }
            self.directories.insert(path.to_owned());
            Ok(())
        }

        fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
            if self.refuse_removal.as_deref() == Some(path) {
                self.refuse_removal = None;
                return Err(notify::Error::generic("removal refused"));
            }
            self.directories.remove(path);
            Ok(())
        }

        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::PollWatcher
        }
    }

    #[test]
    fn a_failed_unsubscribe_is_retried_without_losing_the_new_watch() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonical(&dir);
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let initial = Targets::new(&[Some(first.join("file"))], &root);
        let replacement = Targets::new(&[Some(second.join("file"))], &root);
        let mut watcher = PlatformWatch::default();
        let mut subscribed = BTreeSet::new();
        update_watches(&mut watcher, &initial, &mut subscribed);
        watcher.refuse_removal = Some(first.clone());
        update_watches(&mut watcher, &replacement, &mut subscribed);
        assert_eq!(watcher.directories, BTreeSet::from([first, second.clone()]));
        update_watches(&mut watcher, &replacement, &mut subscribed);
        assert_eq!(watcher.directories, BTreeSet::from([second]));
    }

    #[cfg(unix)]
    #[test]
    fn retargeting_updates_os_subscriptions_and_retries_a_failed_add() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonical(&dir);
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let old = first.join("file");
        let new = second.join("file");
        let link = root.join("link");
        std::os::unix::fs::symlink(&old, &link).unwrap();
        let mut targets = Targets::new(&[Some(link.clone())], &root);
        let mut watcher = PlatformWatch::default();
        let mut subscribed = BTreeSet::new();
        update_watches(&mut watcher, &targets, &mut subscribed);
        assert_eq!(watcher.directories, BTreeSet::from([root.clone(), first]));
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&new, &link).unwrap();
        assert_eq!(targets.changed(&[link]), [0]);
        watcher.refuse = Some(second.clone());
        update_watches(&mut watcher, &targets, &mut subscribed);
        assert_eq!(watcher.directories, BTreeSet::from([root.clone()]));
        update_watches(&mut watcher, &targets, &mut subscribed);
        assert_eq!(watcher.directories, BTreeSet::from([root, second]));
        assert_eq!(targets.changed(&[new]), [0]);
    }

    #[cfg(unix)]
    #[test]
    fn a_chain_watches_the_dangling_target_and_each_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonical(&dir);
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        let target = real.join("file");
        let middle = real.join("middle");
        let link = root.join("link");
        std::os::unix::fs::symlink("file", &middle).unwrap();
        std::os::unix::fs::symlink("real/middle", &link).unwrap();
        let mut targets = Targets::new(&[Some(link.clone())], &root);
        assert_eq!(targets.directories(), BTreeSet::from([root, real]));
        std::fs::write(&target, "appeared").unwrap();
        assert_eq!(targets.changed(std::slice::from_ref(&target)), [0]);
        std::fs::remove_file(&target).unwrap();
        assert_eq!(targets.changed(&[target]), [0]);
        assert_eq!(targets.changed(&[middle]), [0]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_cycle_still_reports_changes_to_either_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonical(&dir);
        let one = root.join("one");
        let two = root.join("two");
        std::os::unix::fs::symlink("two", &one).unwrap();
        std::os::unix::fs::symlink("one", &two).unwrap();
        let mut targets = Targets::new(&[Some(one.clone())], &root);
        assert_eq!(targets.changed(&[two]), [0]);
        assert_eq!(targets.changed(&[one]), [0]);
    }

    #[test]
    fn a_missing_directory_has_no_target() {
        let cwd = tempfile::tempdir().expect("tempdir");
        let error = watch_target(Path::new("no/such/x"), cwd.path()).expect_err("no target");
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn a_path_without_a_file_name_has_no_target() {
        let cwd = tempfile::tempdir().expect("tempdir");
        assert_eq!(watch_target(Path::new(".."), cwd.path()).expect("the directory exists"), None);
    }

    #[test]
    fn a_refused_directory_is_a_problem_until_the_platform_takes_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonical(&dir);
        let targets = Targets::new(&[Some(root.join("file"))], &root);
        let mut watcher = PlatformWatch { refuse: Some(root.clone()), ..Default::default() };
        let mut subscribed = BTreeSet::new();
        let refused = update_watches(&mut watcher, &targets, &mut subscribed);
        let [reason] = &unseen(&targets, &refused)[..] else { panic!("one reason") };
        assert!(reason.contains("subscription refused"), "{reason}");
        assert!(reason.contains(&*root.file_name().expect("a name").to_string_lossy()), "{reason}");
        let refused = update_watches(&mut watcher, &targets, &mut subscribed);
        assert_eq!(unseen(&targets, &refused), [""; 0]);
    }

    #[test]
    fn a_file_in_a_missing_directory_is_no_problem() {
        let dir = tempfile::tempdir().expect("tempdir");
        let targets = Targets::new(&[Some(dir.path().join("gone").join("file"))], dir.path());
        assert_eq!(targets.directories(), BTreeSet::new());
        assert_eq!(unseen(&targets, &[]), [""; 0]);
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_that_does_not_resolve_is_one_problem_for_both_sides() {
        let dir = tempfile::tempdir().expect("tempdir");
        let link = dir.path().join("loop");
        std::os::unix::fs::symlink(&link, &link).expect("symlink");
        let path = link.join("file");
        let targets = Targets::new(&[Some(path.clone()), Some(path.clone())], dir.path());
        let [reason] = &unseen(&targets, &[])[..] else { panic!("one reason") };
        assert!(reason.starts_with(&format!("{}: ", path.display())), "{reason}");
    }
}
