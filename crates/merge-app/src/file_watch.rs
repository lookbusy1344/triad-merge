//! Watches files for changes another program makes (spec §6.1, §6.3). The diff window watches
//! both its files; the merge window watches OUTPUT.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_channel::Receiver;
use gpui_kit::{AppContext as _, Context, Task, Window};

/// How long the watcher waits after a change on disk for the events that follow it.
pub(crate) const DISK_SETTLE: Duration = Duration::from_millis(100);
/// Bound link traversal, including a cycle whose spelling changes at each step.
const MAX_LINKS: usize = 40;

/// The task that starts the watcher on the files' directories and passes its events on.
/// The watcher lives as long as the task.
pub(crate) struct Watch {
    _events: Task<()>,
}

/// Watch the files `paths` names, through their directories: editors save by writing a new
/// file and renaming it over the old one, which a watch on the file itself would lose. Once
/// changes settle for [`DISK_SETTLE`], `changed` hears of each changed file once, by its
/// index in `paths`, in index order. Starting a platform watch can take seconds (`FSEvents`
/// on macOS), so it starts off the UI thread.
pub(crate) fn watch<V: 'static>(
    paths: &[Option<&Path>],
    cwd: &Path,
    changed: fn(&mut V, usize, &mut Window, &mut Context<V>),
    window: &mut Window,
    cx: &mut Context<V>,
) -> Watch {
    let (sender, receiver) = async_channel::unbounded::<usize>();
    let count = paths.len();
    let paths: Vec<_> = paths.iter().map(|path| path.map(Path::to_path_buf)).collect();
    let cwd = cwd.to_owned();
    let (event_sender, event_receiver) =
        async_channel::unbounded::<notify::Result<notify::Event>>();
    let worker = cx.background_spawn(async move {
        let mut targets = Targets::new(&paths, &cwd);
        let handler = move |event| {
            // Dropping the worker closes the receiver.
            let _ = event_sender.try_send(event);
        };
        let Some(mut watcher) = notify::recommended_watcher(handler)
            .inspect_err(|error| tracing::warn!(%error, "cannot watch the files"))
            .ok()
        else {
            return;
        };
        let mut subscribed = BTreeSet::new();
        update_watches(&mut watcher, &targets, &mut subscribed);
        while let Ok(event) = event_receiver.recv().await {
            match event {
                Ok(event) if !event.kind.is_access() => {
                    let changed = targets.changed(&event.paths);
                    // A replaced link may lead into another directory. Subscribe there
                    // before the pane reads the new target.
                    update_watches(&mut watcher, &targets, &mut subscribed);
                    for at in changed {
                        // The window may have closed; then nobody listens.
                        let _ = sender.try_send(at);
                    }
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "the file watcher failed"),
            }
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
    Watch { _events: events }
}

/// The file names and aliases whose events reload each pane.
struct Targets {
    names: Vec<Option<PathBuf>>,
    aliases: Vec<Vec<PathBuf>>,
}

impl Targets {
    fn new(paths: &[Option<PathBuf>], cwd: &Path) -> Self {
        let names: Vec<_> = paths
            .iter()
            .map(|path| path.as_deref().and_then(|path| watch_target(path, cwd)))
            .collect();
        let aliases =
            names.iter().map(|name| name.as_deref().map_or_else(Vec::new, aliases)).collect();
        Self { names, aliases }
    }

    fn changed(&mut self, paths: &[PathBuf]) -> Vec<usize> {
        let changed: Vec<_> = self
            .aliases
            .iter()
            .enumerate()
            .filter_map(|(at, aliases)| {
                aliases.iter().any(|alias| paths.contains(alias)).then_some(at)
            })
            .collect();
        for &at in &changed {
            self.aliases[at] = self.names[at].as_deref().map_or_else(Vec::new, aliases);
        }
        changed
    }

    fn directories(&self) -> BTreeSet<PathBuf> {
        self.aliases
            .iter()
            .flatten()
            .filter_map(|path| path.parent().map(Path::to_path_buf))
            .collect()
    }
}

fn aliases(path: &Path) -> Vec<PathBuf> {
    let mut paths = vec![path.to_owned()];
    let mut at = path.to_owned();
    for _ in 0..MAX_LINKS {
        match std::fs::symlink_metadata(&at) {
            Ok(metadata) if metadata.is_symlink() => {}
            Ok(_) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => {
                tracing::warn!(%error, path = %at.display(), "cannot inspect a watched file");
                break;
            }
        }
        let target = match std::fs::read_link(&at) {
            Ok(target) => target,
            Err(error) => {
                tracing::warn!(%error, path = %at.display(), "cannot read a watched link");
                break;
            }
        };
        let target = at.parent().unwrap_or(Path::new("")).join(target);
        let Some(target) = watch_target(&target, Path::new("")) else {
            break;
        };
        if paths.contains(&target) {
            break;
        }
        at = target;
        paths.push(at.clone());
    }
    paths
}

fn update_watches(
    watcher: &mut impl notify::Watcher,
    targets: &Targets,
    subscribed: &mut BTreeSet<PathBuf>,
) {
    let wanted = targets.directories();
    for dir in &wanted {
        if subscribed.contains(dir) {
            continue;
        }
        match watcher.watch(dir, notify::RecursiveMode::NonRecursive) {
            Ok(()) => {
                subscribed.insert(dir.clone());
            }
            Err(error) => tracing::warn!(%error, dir = %dir.display(), "cannot watch a directory"),
        }
    }
    subscribed.retain(|dir| {
        if wanted.contains(dir) {
            return true;
        }
        match watcher.unwatch(dir) {
            Ok(()) => false,
            Err(error) => {
                tracing::warn!(%error, dir = %dir.display(), "cannot stop watching a directory");
                true
            }
        }
    });
}

/// Where `path`, as given on the command line, sits for the watcher: its directory made
/// absolute and free of symlinks, as the platform's events name it. The file itself may not
/// exist: a rename may be replacing it. `None` without a file name or an existing directory.
fn watch_target(path: &Path, cwd: &Path) -> Option<PathBuf> {
    let absolute = cwd.join(path);
    let name = absolute.file_name()?;
    let dir = absolute
        .parent()?
        .canonicalize()
        .inspect_err(|error| tracing::warn!(%error, path = %path.display(), "cannot watch a file"))
        .ok()?;
    Some(dir.join(name))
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

    fn canonical(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().canonicalize().expect("the directory exists")
    }

    #[test]
    fn a_bare_name_sits_in_the_working_directory() {
        let cwd = tempfile::tempdir().expect("tempdir");
        assert_eq!(watch_target(Path::new("x"), cwd.path()), Some(canonical(&cwd).join("x")));
    }

    #[test]
    fn a_relative_directory_resolves_against_the_working_directory() {
        let cwd = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(cwd.path().join("sub")).expect("mkdir");
        assert_eq!(
            watch_target(Path::new("./sub/../sub/x"), cwd.path()),
            Some(canonical(&cwd).join("sub").join("x"))
        );
    }

    #[test]
    fn an_absolute_path_ignores_the_working_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cwd = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            watch_target(&dir.path().join("x"), cwd.path()),
            Some(canonical(&dir).join("x"))
        );
    }

    #[test]
    fn the_file_need_not_exist_for_a_rename_can_replace_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!dir.path().join("gone").exists());
        assert_eq!(
            watch_target(&dir.path().join("gone"), dir.path()),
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
            watch_target(&dir.path().join("link").join("x"), dir.path()),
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
        assert_eq!(watch_target(Path::new("no/such/x"), cwd.path()), None);
    }

    #[test]
    fn a_path_without_a_file_name_has_no_target() {
        let cwd = tempfile::tempdir().expect("tempdir");
        assert_eq!(watch_target(Path::new(".."), cwd.path()), None);
    }
}
