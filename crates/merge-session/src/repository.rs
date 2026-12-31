//! The repository a run works in: found once, opened when a step first reads it, and kept
//! for the steps after (spec §6.1). Semantics, marker style, `resolve` and the line origins
//! of one run read the same open repository.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use camino::Utf8PathBuf;
use merge_content::ByteLimit;
use vcs::{RepoKind, Repository, VcsError, WriteQueue};
use vcs_jj::Access;
use vcs_jj::config::ConfigEnv;

use crate::backend;
use crate::env::Env;
use crate::native::{self, Repo};
use crate::{jj_config, resolve};

/// How a run finds and opens repositories: the user's jj config that jj's snapshots, writes
/// and revsets read, the most bytes a file read from a repository may hold, and the queue that
/// orders its writes, and whether they can change immutable jj commits. A front end
/// builds it once from the run's [`Env`] and settings and finds every repository of the run
/// through it.
#[derive(Clone, Default)]
pub struct Discovery {
    /// Shared by every copy; the process's config, read when used, when unset.
    jj_config: Option<Arc<ConfigEnv>>,
    limit: ByteLimit,
    write_queue: Option<Arc<dyn WriteQueue>>,
    ignores_immutable: bool,
}

impl Discovery {
    /// The discovery of a run in `env`: jj's config from `env`'s directories and
    /// `JJ_CONFIG` ([`jj_config::snapshot_config`]).
    #[must_use]
    pub fn from_env(env: &Env) -> Self {
        Self::new(jj_config::snapshot_config(env))
    }

    /// A discovery whose jj snapshots read `config`.
    #[must_use]
    pub fn new(config: ConfigEnv) -> Self {
        Self { jj_config: Some(Arc::new(config)), ..Self::default() }
    }

    /// This discovery, its repositories reading at most `limit` bytes of a file.
    #[must_use]
    pub fn with_limit(self, limit: ByteLimit) -> Self {
        Self { limit, ..self }
    }

    /// This discovery, each write to its repositories waiting for a turn in `queue`.
    #[must_use]
    pub fn with_write_queue(self, queue: Option<Arc<dyn WriteQueue>>) -> Self {
        Self { write_queue: queue, ..self }
    }

    /// This discovery. With `ignores`, a rewrite in a jj repository can change immutable commits.
    #[must_use]
    pub fn ignoring_immutable(self, ignores: bool) -> Self {
        Self { ignores_immutable: ignores, ..self }
    }

    /// Where the writes of this run wait for their turn.
    pub(crate) fn write_queue(&self) -> Option<Arc<dyn WriteQueue>> {
        self.write_queue.clone()
    }

    /// The most bytes a file read in this run may hold.
    #[must_use]
    pub fn limit(&self) -> ByteLimit {
        self.limit
    }

    /// The config jj reads in this run.
    pub(crate) fn jj_config(&self) -> ConfigEnv {
        self.jj_config.as_deref().map_or_else(ConfigEnv::from_process, ConfigEnv::clone)
    }

    /// How this run reads and writes a jj repository.
    pub(crate) fn jj_access(&self) -> Access {
        Access {
            config: Some(self.jj_config()),
            limit: self.limit,
            write_queue: self.write_queue(),
            ignores_immutable: self.ignores_immutable,
        }
    }

    /// As [`RunRepository::find`], reading this run's jj config. A backend that confirms by
    /// opening reads it too.
    #[must_use]
    pub fn find<'a>(&self, dirs: impl IntoIterator<Item = &'a Path>) -> RunRepository {
        RunRepository::found_by(self, dirs)
    }

    /// As [`RunRepository::of_merge`], reading this run's jj config.
    #[must_use]
    pub fn of_merge(&self, cwd: Option<&Path>, output: Option<&Path>) -> RunRepository {
        let dir = output_dir(cwd, output);
        self.find([cwd, dir.as_deref()].into_iter().flatten())
    }

    /// As [`RunRepository::of_diff_tool`], reading this run's jj config.
    #[must_use]
    pub fn of_diff_tool(&self, cwd: Option<&Path>, right: &Path) -> RunRepository {
        self.of_merge(cwd, Some(right))
    }

    /// As [`RunRepository::of_file`], reading this run's jj config.
    #[must_use]
    pub fn of_file(&self, path: &Path) -> RunRepository {
        let file = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.find(file.parent())
    }

    /// As [`RunRepository::of_resolve`], reading this run's jj config.
    #[must_use]
    pub fn of_resolve(&self, cwd: &Path, path: Option<&Path>) -> RunRepository {
        // A path that cannot be made absolute holds no repository; loading it reports why.
        let file = path.and_then(|path| resolve::absolute(&cwd.join(path)).ok());
        let dir = file.as_deref().map(|file| resolve::nearest_dir(file).as_std_path());
        self.find([Some(cwd), dir].into_iter().flatten())
    }
}

/// A run's repository: the one holding the first of the run's directories that lies in one
/// its backend can open.
///
/// Two runs that found the same repository can still differ in whether it is open and which
/// jj config their snapshots read, so a run has no equality:
///
/// ```compile_fail,E0369
/// # use merge_session::repository::RunRepository;
/// let _ = RunRepository::none() == RunRepository::none();
/// ```
pub struct RunRepository {
    /// The directories probed, in order: the first is named when there is no repository, and
    /// a [`Handoff`] finds the repository again from them.
    dirs: Vec<PathBuf>,
    found: Option<Repo>,
    open: Option<Box<dyn Repository>>,
    /// The jj config its snapshots read.
    discovery: Discovery,
}

/// A jj repository's working copy, which a save in a diff window snapshots (spec §6.1): its
/// root and the jj config its snapshots read.
#[derive(Debug, Clone)]
pub struct WorkingCopy {
    root: PathBuf,
    discovery: Discovery,
}

impl WorkingCopy {
    /// Snapshot the working copy, as a jj command does, in the repository opened afresh at
    /// its newest state.
    ///
    /// # Errors
    ///
    /// [`VcsError`] when the repository cannot be opened, or jj refuses the snapshot, as for
    /// a stale working copy.
    pub fn snapshot(&self) -> Result<(), VcsError> {
        self.discovery.find([self.root.as_path()]).require_mut()?.snapshot()
    }
}

impl RunRepository {
    /// The repository `dirs` lie in, as [`native::discover`] finds each: from the directory
    /// made canonical, so a directory that does not exist, or the empty path, lies in none.
    /// A backend that [confirms by opening](crate::backend::Backend::confirms_by_opening)
    /// opens here, and a root it cannot open names no repository: a `.git` git cannot open.
    /// Any other opens on the first read. What the run reads before opening, the kind and
    /// the root, is then what opens.
    ///
    /// Reads the process's jj config; [`Discovery::find`] reads a run's.
    #[must_use]
    pub fn find<'a>(dirs: impl IntoIterator<Item = &'a Path>) -> Self {
        Discovery::default().find(dirs)
    }

    /// [`RunRepository::find`] through `discovery`, which a confirming open reads too.
    fn found_by<'a>(discovery: &Discovery, dirs: impl IntoIterator<Item = &'a Path>) -> Self {
        let dirs: Vec<PathBuf> = dirs.into_iter().map(Path::to_path_buf).collect();
        let mut open = None;
        let found = dirs
            .iter()
            .filter_map(|dir| native::find_from(dir))
            .find(|repo| {
                if !backend::of(repo.kind).confirms_by_opening() {
                    return true;
                }
                match native::open(repo, discovery) {
                    Ok(repo) => {
                        open = Some(repo);
                        true
                    }
                    Err(VcsError::NotARepository(_)) => false,
                    // Still the run's repository: the step that opens it reports the error.
                    Err(error) => {
                        tracing::debug!(%error, root = %repo.root.display(), "the backend cannot open the repository yet");
                        true
                    }
                }
            });
        Self { dirs, found, open, discovery: discovery.clone() }
    }

    /// How the run finds its repositories: the next window of the run finds its own
    /// through it.
    #[must_use]
    pub fn discovery(&self) -> &Discovery {
        &self.discovery
    }

    /// The repository of a run in `cwd` writing `output`: the working directory's, else the
    /// output's (spec §6.1, §7.3). The merge semantics, the marker style and the line origins
    /// all take it. A relative `output` lies under `cwd`; without one, only `cwd` counts.
    #[must_use]
    pub fn of_merge(cwd: Option<&Path>, output: Option<&Path>) -> Self {
        Discovery::default().of_merge(cwd, output)
    }

    /// The repository of `diff LEFT RIGHT`: the working directory's, else the right side's.
    #[must_use]
    pub fn of_diff_tool(cwd: Option<&Path>, right: &Path) -> Self {
        Discovery::default().of_diff_tool(cwd, right)
    }

    /// The repository holding the existing file `path`: that of `diff PATH`.
    #[must_use]
    pub fn of_file(path: &Path) -> Self {
        Discovery::default().of_file(path)
    }

    /// The repository of `resolve [PATH]`: the working directory's, else, given a path
    /// relative to `cwd`, the one holding that file, which may not exist.
    #[must_use]
    pub fn of_resolve(cwd: &Path, path: Option<&Path>) -> Self {
        Discovery::default().of_resolve(cwd, path)
    }

    /// No repository: a run outside every one.
    #[must_use]
    pub fn none() -> Self {
        Self::find([])
    }

    /// The repository found, which [`RunRepository::open`] opens.
    #[must_use]
    pub fn found(&self) -> Option<&Repo> {
        self.found.as_ref()
    }

    /// The working copy a save in this run snapshots; none outside a repository whose
    /// backend [snapshots saves](crate::backend::Backend::snapshots_saves), such as git's,
    /// which takes the working tree in at `git add`.
    #[must_use]
    pub fn working_copy(&self) -> Option<WorkingCopy> {
        let repo = self.found.as_ref().filter(|repo| backend::of(repo.kind).snapshots_saves())?;
        Some(WorkingCopy { root: repo.root.clone(), discovery: self.discovery.clone() })
    }

    /// The kind of the repository found, without opening it.
    #[must_use]
    pub fn kind(&self) -> Option<RepoKind> {
        self.found().map(|repo| repo.kind)
    }

    /// The repository, opened on the first call and kept. `None` outside every one.
    ///
    /// # Errors
    ///
    /// Any error opening the repository.
    pub fn open(&mut self) -> Result<Option<&dyn Repository>, VcsError> {
        if self.open.is_none()
            && let Some(repo) = &self.found
        {
            self.open = Some(native::open(repo, &self.discovery)?);
        }
        Ok(self.open.as_deref())
    }

    /// [`RunRepository::open`], for a step that writes to the repository.
    ///
    /// # Errors
    ///
    /// As [`RunRepository::open`].
    pub fn open_mut(&mut self) -> Result<Option<&mut (dyn Repository + 'static)>, VcsError> {
        self.open()?;
        Ok(self.open.as_deref_mut())
    }

    /// [`RunRepository::open`], for a step that needs a repository.
    ///
    /// # Errors
    ///
    /// [`VcsError::NotARepository`] naming the first directory probed when none holds one,
    /// and the errors of [`RunRepository::open`].
    pub fn require(&mut self) -> Result<&dyn Repository, VcsError> {
        let missing = self.missing();
        self.open()?.ok_or_else(missing)
    }

    /// [`RunRepository::require`], for a step that writes to the repository.
    ///
    /// # Errors
    ///
    /// As [`RunRepository::require`].
    pub fn require_mut(&mut self) -> Result<&mut (dyn Repository + 'static), VcsError> {
        let missing = self.missing();
        self.open_mut()?.ok_or_else(missing)
    }

    /// The error for a run that found no repository: [`VcsError::NotARepository`] naming the
    /// first directory probed.
    fn missing(&self) -> impl FnOnce() -> VcsError + use<> {
        let first = self.dirs.first().cloned().unwrap_or_default();
        move || match Utf8PathBuf::from_path_buf(first) {
            Ok(first) => VcsError::NotARepository(first),
            Err(first) => VcsError::NotUtf8(first),
        }
    }

    /// The open repository, opened now if not yet, for the step that keeps it.
    ///
    /// # Errors
    ///
    /// As [`RunRepository::open`].
    pub fn into_open(mut self) -> Result<Option<Box<dyn Repository>>, VcsError> {
        self.open()?;
        Ok(self.open)
    }
}

/// The directory of `output`, under `cwd` when `output` is relative.
pub(crate) fn output_dir(cwd: Option<&Path>, output: Option<&Path>) -> Option<PathBuf> {
    let parent = output?.parent()?;
    Some(match cwd {
        Some(cwd) if parent.is_relative() => cwd.join(parent),
        _ => parent.to_owned(),
    })
}

/// The config holds the process's `JJ_*` variables; a log shows only whether it is set.
impl fmt::Debug for Discovery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Discovery")
            .field("jj_config", &self.jj_config.is_some())
            .field("limit", &self.limit)
            .field("write_queue", &self.write_queue)
            .field("ignores_immutable", &self.ignores_immutable)
            .finish()
    }
}

impl fmt::Debug for RunRepository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunRepository")
            .field("dirs", &self.dirs)
            .field("found", &self.found)
            .field("open", &self.open.is_some())
            .field("discovery", &self.discovery)
            .finish()
    }
}

/// A run's repository on its way from the command line to the window that reads line origins
/// from it, across threads. Its clones share one slot: the first take gets the repository the
/// command line found, open or not; a take after that finds it again from the same
/// directories, by the same rule, reading the same jj config.
#[derive(Clone)]
pub struct Handoff {
    dirs: Arc<[PathBuf]>,
    /// The run's discovery, which a repository found again reads as the run's did.
    discovery: Discovery,
    slot: Arc<Mutex<Option<RunRepository>>>,
}

impl Handoff {
    /// A slot holding `repo`.
    #[must_use]
    pub fn new(repo: RunRepository) -> Self {
        Self {
            dirs: Arc::from(repo.dirs.as_slice()),
            discovery: repo.discovery.clone(),
            slot: Arc::new(Mutex::new(Some(repo))),
        }
    }

    /// The repository, leaving the slot empty; found again from the run's directories when
    /// taken already.
    #[must_use]
    pub fn take(&self) -> RunRepository {
        // A panic while the lock was held could only interrupt an `Option` move, which
        // leaves the slot whole.
        let taken = self.slot.lock().unwrap_or_else(PoisonError::into_inner).take();
        taken.unwrap_or_else(|| self.discovery.find(self.dirs.iter().map(PathBuf::as_path)))
    }

    /// The run's discovery, which finds its later repositories.
    #[must_use]
    pub const fn discovery(&self) -> &Discovery {
        &self.discovery
    }

    /// The jj working copy of the run's repository, as [`RunRepository::working_copy`]
    /// gives it, without taking the repository.
    #[must_use]
    pub fn working_copy(&self) -> Option<WorkingCopy> {
        let held = self
            .slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(RunRepository::working_copy);
        held.unwrap_or_else(|| self.take().working_copy())
    }

    /// Whether a take has emptied the slot.
    #[must_use]
    pub fn is_taken(&self) -> bool {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner).is_none()
    }
}

impl fmt::Debug for Handoff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        f.debug_struct("Handoff")
            .field("dirs", &self.dirs)
            .field("discovery", &self.discovery)
            .field("slot", &*slot)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canonical(path: &camino::Utf8Path) -> PathBuf {
        dunce::canonicalize(path).unwrap()
    }

    fn root(repo: &dyn Repository) -> PathBuf {
        repo.root().as_std_path().to_owned()
    }

    #[test]
    fn opening_twice_reads_the_same_open_repository() {
        let fixture = vcs_git::testing::Fixture::new();
        let mut run = RunRepository::find([fixture.root().as_std_path()]);
        let address = |repo: &dyn Repository| std::ptr::from_ref(repo).cast::<u8>();
        let first = address(run.open().unwrap().expect("a repository"));
        let second = address(run.open().unwrap().expect("a repository"));
        assert_eq!(first, second, "opened once");
        let kept = run.into_open().unwrap().expect("a repository");
        assert_eq!(first, address(kept.as_ref()), "handed on, not reopened");
    }

    #[test]
    fn a_file_takes_its_own_repository() {
        let git = vcs_git::testing::Fixture::new();
        let file = git.write("src/a.txt", b"a\n");
        let mut run = RunRepository::of_file(file.as_std_path());
        assert_eq!(root(run.require().unwrap()), canonical(git.root()));
    }

    #[test]
    fn a_handoff_gives_its_open_repository_once_then_finds_it_by_the_same_rule() {
        let git = vcs_git::testing::Fixture::new();
        let outside = tempfile::tempdir().unwrap();
        // `resolve` of a file deleted in the working tree: the repository holding its nearest
        // existing directory, which the file's own directory, missing, does not name.
        let deleted = git.root().join("gone/deeper/a.txt");
        let mut run = RunRepository::of_resolve(outside.path(), Some(deleted.as_std_path()));
        let address = std::ptr::from_ref(run.require().unwrap()).cast::<u8>();
        let handoff = Handoff::new(run);
        let window = handoff.clone();
        let taken = std::thread::scope(|scope| scope.spawn(move || window.take()).join().unwrap());
        let kept = taken.into_open().unwrap().expect("a repository");
        assert_eq!(address, std::ptr::from_ref(kept.as_ref()).cast::<u8>(), "the open one");
        assert!(handoff.is_taken());
        let mut again = handoff.take();
        assert_eq!(again.kind(), Some(RepoKind::Git), "found again once taken");
        assert_eq!(root(again.require().unwrap()), canonical(git.root()));
        assert_ne!(
            address,
            std::ptr::from_ref(again.require().unwrap()).cast::<u8>(),
            "opened afresh"
        );
        assert!(!Handoff::new(RunRepository::none()).is_taken());
    }

    #[test]
    fn outside_every_repository_there_is_none() {
        let outside = tempfile::tempdir().unwrap();
        let missing = outside.path().join("missing");
        // The process runs inside a repository; the empty path still names no directory.
        let mut run = RunRepository::find([outside.path(), &missing, Path::new("")]);
        assert_eq!(run.kind(), None);
        assert!(run.open().unwrap().is_none());
        match run.require() {
            Err(VcsError::NotARepository(path)) => assert_eq!(path.as_std_path(), outside.path()),
            other => panic!("expected NotARepository, got {:?}", other.map(root)),
        }
        assert!(RunRepository::none().into_open().unwrap().is_none());
    }

    #[test]
    fn a_git_entry_git_cannot_open_gives_way_to_the_next_directory() {
        let broken = tempfile::tempdir().unwrap();
        std::fs::write(broken.path().join(".git"), "not a gitdir line\n").unwrap();
        let git = vcs_git::testing::Fixture::new();
        let mut run = RunRepository::find([broken.path(), git.root().as_std_path()]);
        assert_eq!(root(run.require().unwrap()), canonical(git.root()));
        let mut alone = RunRepository::find([broken.path()]);
        assert!(alone.open().unwrap().is_none());
    }

    mod jj_repo {
        use super::*;

        #[test]
        fn the_first_directory_in_a_repository_wins() {
            let git = vcs_git::testing::Fixture::new();
            let jj = vcs_jj::testing::Fixture::new();
            let outside = tempfile::tempdir().unwrap();
            let mut run = RunRepository::find([jj.root().as_std_path(), git.root().as_std_path()]);
            assert_eq!(run.kind(), Some(RepoKind::Jj));
            assert_eq!(root(run.require().unwrap()), canonical(jj.root()));
            let mut run = RunRepository::find([outside.path(), git.root().as_std_path()]);
            assert_eq!(run.kind(), Some(RepoKind::Git));
            assert_eq!(root(run.require().unwrap()), canonical(git.root()));
        }

        #[test]
        fn a_merge_takes_the_working_directorys_repository_else_the_outputs() {
            let git = vcs_git::testing::Fixture::new();
            let jj = vcs_jj::testing::Fixture::new();
            let output = jj.root().join("out.txt");
            let mut run =
                RunRepository::of_merge(Some(git.root().as_std_path()), Some(output.as_std_path()));
            assert_eq!(root(run.require().unwrap()), canonical(git.root()));
            let outside = tempfile::tempdir().unwrap();
            let mut run = RunRepository::of_merge(Some(outside.path()), Some(output.as_std_path()));
            assert_eq!(root(run.require().unwrap()), canonical(jj.root()));
            // A relative output lies under the working directory.
            let mut run = RunRepository::of_merge(
                Some(jj.root().as_std_path()),
                Some(Path::new("sub/out.txt")),
            );
            assert_eq!(root(run.require().unwrap()), canonical(jj.root()));
        }

        #[test]
        fn resolve_takes_the_working_directorys_repository_else_the_files() {
            let git = vcs_git::testing::Fixture::new();
            let jj = vcs_jj::testing::Fixture::new();
            let outside = tempfile::tempdir().unwrap();
            let mut run =
                RunRepository::of_resolve(jj.root().as_std_path(), Some(Path::new("a.txt")));
            assert_eq!(root(run.require().unwrap()), canonical(jj.root()));
            // A file deleted in the working tree lies in the directory that holds it.
            let deleted = git.root().join("gone/deeper/a.txt");
            let mut run = RunRepository::of_resolve(outside.path(), Some(deleted.as_std_path()));
            assert_eq!(run.kind(), Some(RepoKind::Git));
            assert_eq!(root(run.require().unwrap()), canonical(git.root()));
            // Without a path, only the working directory counts.
            let mut run = RunRepository::of_resolve(outside.path(), None);
            assert!(run.open().unwrap().is_none());
        }

        #[test]
        fn a_handoff_found_again_reads_the_runs_jj_config() {
            let jj = vcs_jj::testing::Fixture::new();
            let config =
                ConfigEnv { hostname: Some("handoff-host".to_owned()), ..ConfigEnv::default() };
            let run = Discovery::new(config).find([jj.root().as_std_path()]);
            let handoff = Handoff::new(run);
            let host = |run: &RunRepository| run.discovery().jj_config().hostname;
            assert_eq!(host(&handoff.take()).as_deref(), Some("handoff-host"), "the run itself");
            assert_eq!(host(&handoff.take()).as_deref(), Some("handoff-host"), "found again");
        }

        #[test]
        fn a_git_entry_git_cannot_open_is_not_found_before_any_step_opens() {
            let broken = tempfile::tempdir().unwrap();
            std::fs::write(broken.path().join(".git"), "not a gitdir line\n").unwrap();
            let jj = vcs_jj::testing::Fixture::new();
            let mut run = RunRepository::find([broken.path(), jj.root().as_std_path()]);
            // The kind and root the semantics and journal read agree with the one that opens.
            assert_eq!(run.kind(), Some(RepoKind::Jj));
            assert_eq!(run.found().map(|repo| repo.root.clone()), Some(canonical(jj.root())));
            assert_eq!(root(run.require().unwrap()), canonical(jj.root()));
            assert_eq!(run.kind(), Some(RepoKind::Jj), "unchanged by opening");
            assert_eq!(RunRepository::find([broken.path()]).kind(), None);
        }
    }
}
